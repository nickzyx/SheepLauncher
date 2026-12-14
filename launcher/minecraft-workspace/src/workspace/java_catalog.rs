use gpui::{AccessibleAction, Context, Div, Role, SharedString, Stateful, div, prelude::*, px};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::backend::Backend;

use super::{
    editor,
    preferences::{shell, translate},
    theme::color,
    view::disabled_control,
};

#[derive(Deserialize)]
struct Provider {
    id: String,
    name: String,
    key: String,
}

#[derive(Clone, Deserialize)]
struct Download {
    id: String,
    name: String,
    version: String,
    #[serde(rename = "type")]
    package_type: String,
}

#[derive(Deserialize)]
struct Downloads {
    downloads: Vec<Download>,
}

#[derive(Clone)]
pub(super) enum CatalogAction {
    Open,
    Provider(String),
    Major(u32),
    Refresh,
    Recommended,
    Install(String),
    Abort,
    Close,
}

pub(super) struct CatalogQuery {
    provider: Option<String>,
    major: Option<u32>,
    refresh: bool,
}

pub(super) struct Catalog {
    pub(super) major: Option<u32>,
    pub(super) loading: bool,
    recommended_only: bool,
    data: CatalogData,
    install_notice: Option<&'static str>,
}

#[derive(Default, Deserialize)]
pub(super) struct CatalogData {
    providers: Vec<Provider>,
    provider: Option<String>,
    #[serde(default)]
    majors: Vec<u32>,
    recommended: Option<Vec<u32>>,
    pub(super) pinnable: Option<Vec<u32>>,
    error: Option<String>,
    #[serde(skip)]
    downloads: Vec<Download>,
}

impl Default for Catalog {
    fn default() -> Self {
        Self {
            major: None,
            loading: false,
            recommended_only: true,
            data: CatalogData::default(),
            install_notice: None,
        }
    }
}

impl Catalog {
    pub(super) fn provider(&self) -> Option<String> {
        self.data.provider.clone()
    }

    pub(super) fn query(
        &mut self,
        provider: Option<String>,
        major: Option<u32>,
        refresh: bool,
    ) -> CatalogQuery {
        if provider != self.data.provider {
            self.data.provider = provider.clone();
            self.data.majors.clear();
            self.data.recommended = None;
            self.data.downloads.clear();
        } else if major != self.major {
            self.data.downloads.clear();
        }
        self.major = major;
        self.loading = true;
        self.data.error = None;
        self.install_notice = None;
        CatalogQuery {
            provider,
            major,
            refresh,
        }
    }

    pub(super) fn complete(&mut self, result: Result<CatalogData, String>) {
        self.loading = false;
        match result {
            Ok(data) => {
                self.data = data;
                self.clear_hidden_major();
            }
            Err(error) => self.data.error = Some(error),
        }
    }

    pub(super) fn toggle_recommended(&mut self) {
        self.recommended_only = !self.recommended_only;
        self.clear_hidden_major();
    }

    pub(super) fn set_install_notice(&mut self, notice: Option<&'static str>) {
        self.install_notice = notice;
    }

    fn clear_hidden_major(&mut self) {
        if self
            .major
            .is_some_and(|major| !self.visible_majors().contains(&major))
        {
            self.major = None;
            self.data.downloads.clear();
        }
    }

    fn visible_majors(&self) -> &[u32] {
        if self.recommended_only {
            self.data.recommended.as_deref().unwrap_or_default()
        } else {
            &self.data.majors
        }
    }

    pub(super) fn render<T: 'static>(
        &self,
        available: bool,
        activate: fn(&mut T, CatalogAction, &mut Context<T>),
        cx: &Context<T>,
    ) -> Stateful<Div> {
        let ready = available && !self.loading;
        let usable = ready && self.data.error.is_none();
        let majors = self.visible_majors();
        let no_majors = usable && majors.is_empty();
        let filter = shell::toggle(
            "java-catalog-recommended",
            translate("Recommended"),
            self.recommended_only,
        )
        .accessibility_id("java-catalog-recommended");
        div()
            .id("java-download-catalog")
            .accessibility_id("java-download-catalog")
            .role(Role::Group)
            .aria_label(translate("Download Java"))
            .flex()
            .flex_col()
            .gap_2()
            .child(div().flex().flex_wrap().gap_2().children(
                self.data.providers.iter().map(|Provider { id, name, key }| {
                    let current = Some(id) == self.data.provider.as_ref();
                    action_button(format!("java-catalog-provider/{key}"), name, ready && !current,
                                  CatalogAction::Provider(id.clone()), activate, cx)
                        .when(current, |button| button.aria_label(format!("{name}, {}", translate("selected"))))
                        .aria_selected(current)
                })
            ))
            .child(
                shell::setting_row()
                    .child(translate("Recommended"))
                    .child(bind_action(filter, ready, CatalogAction::Recommended, activate, cx))
            )
            .when(self.loading, |d| d.child(catalog_notice(
                "java-catalog-loading", translate("Loading Java releases…"), false
            )))
            .when_some(self.data.error.as_ref(), |d, error| d.child(catalog_notice(
                "java-catalog-error", error.clone().into(), true
            )))
            .when(no_majors, |d| d.child(catalog_notice(
                "java-catalog-empty-majors",
                translate(if self.recommended_only && self.data.recommended.is_none() {
                    "Recommended Java versions could not be loaded. Turn off Recommended to see all versions."
                } else if self.recommended_only {
                    "This provider has no recommended Java versions."
                } else {
                    "No Java versions are available from this provider."
                }),
                false,
            )))
            .child(div().flex().flex_wrap().gap_2().children(majors.iter().copied().map(|major| {
                let current = self.major == Some(major);
                action_button(format!("java-catalog-major/{major}"), &format!("Java {major}"),
                              usable && !current, CatalogAction::Major(major), activate, cx)
                    .when(current, |button| button.aria_label(format!("Java {major}, {}", translate("selected"))))
                    .aria_selected(current)
            })))
            .when(self.major.is_some(), |d| {
                d.when(usable && self.data.downloads.is_empty(), |d| d.child(catalog_notice(
                    "java-catalog-empty-builds", translate("No builds are available for this Mac."), false
                )))
                .children(self.data.downloads.iter().enumerate().map(|(index, download)| {
                    let details = format!("{} · {}", download.version, download.package_type);
                    shell::setting_row()
                        .child(div().min_w_0().flex_1().child(download.name.clone())
                            .child(div().text_size(px(12.)).text_color(color("controls.secondary")).child(details.clone())))
                        .child(action_button(
                            format!("java-catalog-install/{index}"), "Install", usable,
                            CatalogAction::Install(download.id.clone()), activate, cx,
                        ).aria_label(format!("{} {} · {}", translate("Install"), download.name, details)))
                }))
            })
            .when_some(self.install_notice, |d, message| {
                d.child(catalog_notice("java-catalog-operation-result", translate(message), false))
            })
            .child(div().flex().gap_2()
                .child(action_button("java-catalog-refresh", "Refresh", ready, CatalogAction::Refresh, activate, cx))
                .child(action_button("java-catalog-close", "Cancel", ready, CatalogAction::Close, activate, cx)))
    }
}

pub(super) struct InstallOperation {
    pub(super) id: String,
    canceling: bool,
}

impl InstallOperation {
    pub(super) fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed).to_string(),
            canceling: false,
        }
    }

    pub(super) fn begin_cancel(&mut self) -> Option<String> {
        if self.canceling {
            return None;
        }
        self.canceling = true;
        Some(self.id.clone())
    }

    pub(super) fn cancel_failed(&mut self, id: &str) -> bool {
        if self.id != id {
            return false;
        }
        self.canceling = false;
        true
    }

    pub(super) fn render<T: 'static>(
        &self,
        activate: fn(&mut T, CatalogAction, &mut Context<T>),
        cx: &Context<T>,
    ) -> Div {
        let label = if self.canceling {
            "Canceling Java download…"
        } else {
            "Downloading and installing Java…"
        };
        shell::setting_row()
            .child(catalog_notice(
                "java-catalog-transfer-status",
                translate(label),
                false,
            ))
            .child(action_button(
                "java-catalog-abort",
                "Cancel Download",
                !self.canceling,
                CatalogAction::Abort,
                activate,
                cx,
            ))
    }
}

pub(super) async fn load_catalog(
    backend: &Backend,
    query: CatalogQuery,
    instance_id: Option<&str>,
) -> Result<CatalogData, String> {
    let CatalogQuery {
        provider,
        major,
        refresh,
    } = query;
    let method = if instance_id.is_some() {
        "instances.java.catalog"
    } else {
        "settings.java.catalog"
    };
    let params = json!({"provider": provider, "refresh": refresh, "instanceId": instance_id});
    let mut catalog = decode::<CatalogData>(backend.request(method, params).await?)?;
    if let Some(major) = major.filter(|major| catalog.majors.contains(major)) {
        let data = backend
            .request(
                "settings.java.downloads",
                json!({"provider": catalog.provider, "major": major, "refresh": refresh}),
            )
            .await?;
        catalog.downloads = decode::<Downloads>(data)?.downloads;
    }
    Ok(catalog)
}

fn decode<T: serde::de::DeserializeOwned>(data: Value) -> Result<T, String> {
    serde_json::from_value(data).map_err(|error| error.to_string())
}

fn catalog_notice(id: &'static str, label: SharedString, error: bool) -> Stateful<Div> {
    div()
        .id(id)
        .accessibility_id(id)
        .aria_label(label.clone())
        .role(if error { Role::Alert } else { Role::Status })
        .a11y_synthetic_children(move |tree| {
            tree.parent_node().set_live(if error {
                accesskit::Live::Assertive
            } else {
                accesskit::Live::Polite
            })
        })
        .text_color(color(if error {
            "window.danger"
        } else {
            "controls.secondary"
        }))
        .text_size(px(12.))
        .child(label)
}

pub(super) fn action_button<T: 'static>(
    id: impl Into<SharedString>,
    label: &str,
    enabled: bool,
    action: CatalogAction,
    activate: fn(&mut T, CatalogAction, &mut Context<T>),
    cx: &Context<T>,
) -> Stateful<Div> {
    let id = id.into();
    let control = editor::button(id.clone(), label.to_owned(), enabled).accessibility_id(id);
    bind_action(control, enabled, action, activate, cx)
}

fn bind_action<T: 'static>(
    control: Stateful<Div>,
    enabled: bool,
    action: CatalogAction,
    activate: fn(&mut T, CatalogAction, &mut Context<T>),
    cx: &Context<T>,
) -> Stateful<Div> {
    if !enabled {
        return disabled_control(control.tab_stop(false));
    }
    let click = action.clone();
    let view = cx.weak_entity();
    control
        .on_click(cx.listener(move |this, _, _, cx| activate(this, click.clone(), cx)))
        .on_a11y_action(AccessibleAction::Click, move |_, _, cx| {
            let _ = view.update(cx, |this, cx| activate(this, action.clone(), cx));
        })
}
