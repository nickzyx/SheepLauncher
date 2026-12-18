use super::table;
use gpui::{
    AccessibleAction, Context, Div, Entity, Role, ScrollHandle, SharedString, Stateful, div,
    prelude::*, px,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::backend::Backend;

use super::{
    editor,
    input::TextInput,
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
    #[serde(default, rename = "released")]
    released: String,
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
    Select(String),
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

pub(super) struct CatalogView {
    release_search: Entity<TextInput>,
    providers_scroll: ScrollHandle,
    majors_scroll: ScrollHandle,
    selected: Option<String>,
}

impl CatalogView {
    pub(super) fn new<T: 'static>(cx: &mut Context<T>) -> Self {
        let release_search = cx.new(|cx| {
            TextInput::new("", "Search releases…", cx)
                .inline()
                .accessible_label("Search releases")
                .accessible_id("java-catalog-release-search")
        });
        cx.observe(&release_search, |_, _, cx| cx.notify()).detach();
        Self {
            release_search,
            providers_scroll: ScrollHandle::new(),
            majors_scroll: ScrollHandle::new(),
            selected: None,
        }
    }

    pub(super) fn select(&mut self, release: Option<String>) {
        self.selected = release;
    }

    pub(super) fn render<T: 'static>(
        &self,
        catalog: &Catalog,
        ready: bool,
        activate: fn(&mut T, CatalogAction, &mut Context<T>),
        cx: &Context<T>,
    ) -> Stateful<Div> {
        let ready = ready && !catalog.loading;
        let usable = ready && catalog.data.error.is_none();
        let release_query = self.release_search.read(cx).value().trim().to_lowercase();
        let releases: Vec<_> = catalog
            .data
            .downloads
            .iter()
            .enumerate()
            .filter(|(_, release)| {
                if catalog.data.error.is_some() {
                    return false;
                }
                [
                    &release.version,
                    &release.name,
                    &release.released,
                    &release.package_type,
                ]
                .iter()
                .any(|value| value.to_lowercase().contains(&release_query))
            })
            .collect();
        let selected = releases.iter().find_map(|(_, release)| {
            (Some(&release.id) == self.selected.as_ref()).then_some(release.id.clone())
        });
        let mut majors = catalog.visible_majors().to_vec();
        if let Some(major) = catalog.major
            && catalog.data.majors.contains(&major)
            && !majors.contains(&major)
        {
            majors.push(major);
        }
        majors.sort_unstable_by_key(|major| std::cmp::Reverse(*major));
        let recommended = shell::toggle(
            "java-catalog-recommended",
            translate("Recommended"),
            catalog.recommended_only,
        )
        .accessibility_id("java-catalog-recommended");

        div()
            .id("java-download-catalog")
            .accessibility_id("java-download-catalog")
            .role(Role::Group)
            .aria_label(translate("Download Java"))
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(translate("Provider"))
            .child(catalog_strip(
                "java-catalog-providers",
                "java-catalog-providers-scrollbar",
                "Providers",
                &self.providers_scroll,
                catalog
                    .data
                    .providers
                    .iter()
                    .map(|Provider { id, name, key }| {
                        catalog_choice(
                            format!("java-catalog-provider/{key}"),
                            name,
                            ready,
                            Some(id) == catalog.data.provider.as_ref(),
                            CatalogAction::Provider(id.clone()),
                            activate,
                            cx,
                        )
                        .when(catalog.loading, |button| button.opacity(1.))
                    }),
            ))
            .child(translate("Major Version"))
            .child(catalog_strip(
                "java-catalog-majors",
                "java-catalog-majors-scrollbar",
                "Major Versions",
                &self.majors_scroll,
                majors.into_iter().map(|major| {
                    catalog_choice(
                        format!("java-catalog-major/{major}"),
                        &format!("Java {major}"),
                        usable,
                        catalog.major == Some(major),
                        CatalogAction::Major(major),
                        activate,
                        cx,
                    )
                    .w(px(76.))
                    .justify_center()
                    .when(catalog.loading, |button| button.opacity(1.))
                }),
            ))
            .child(
                table::card()
                    .child(
                        table::toolbar()
                            .child(
                                shell::search_field(self.release_search.clone())
                                    .flex_1()
                                    .min_w(px(120.)),
                            )
                            .child(action_button(
                                "java-catalog-refresh",
                                "Refresh",
                                ready,
                                CatalogAction::Refresh,
                                activate,
                                cx,
                            ))
                            .child(
                                div()
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .gap_2()
                                    .child(bind_action(
                                        recommended,
                                        ready,
                                        CatalogAction::Recommended,
                                        activate,
                                        cx,
                                    ))
                                    .child(translate("Recommended")),
                            ),
                    )
                    .child(table::header(release_columns(
                        translate("Version"),
                        translate("Java Name"),
                        translate("Released"),
                        translate("Type"),
                    )))
                    .child(
                        div()
                            .id("java-catalog-releases")
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .overflow_y_scroll()
                            .when_some(catalog.install_notice, |list, message| {
                                list.child(catalog_notice(
                                    "java-catalog-operation-result",
                                    translate(message),
                                    false,
                                ))
                            })
                            .when(!catalog.loading && releases.is_empty(), |list| {
                                let notice = match catalog.data.error.as_ref() {
                                    Some(error) => catalog_notice(
                                        "java-catalog-error",
                                        error.clone().into(),
                                        true,
                                    ),
                                    None => catalog_notice(
                                        "java-catalog-empty-builds",
                                        translate("No Results"),
                                        false,
                                    ),
                                };
                                list.child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(notice),
                                )
                            })
                            .children(releases.into_iter().enumerate().map(
                                |(position, (index, release))| {
                                    let current = Some(&release.id) == selected.as_ref();
                                    let id: SharedString =
                                        format!("java-catalog-release/{index}").into();
                                    let label = format!(
                                        "{} · {} · {} · {}",
                                        release.version,
                                        release.name,
                                        release.released,
                                        release.package_type
                                    );
                                    let row = bind_action(
                                        div()
                                            .id(id.clone())
                                            .accessibility_id(id.clone())
                                            .role(Role::Button)
                                            .aria_label(label)
                                            .aria_selected(current)
                                            .flex_none()
                                            .focusable()
                                            .tab_stop(true)
                                            .cursor_pointer()
                                            .rounded(px(5.))
                                            .when(current, |row| row.bg(color("controls.button")))
                                            .focus_visible(|row| {
                                                row.border_color(color("controls.focus"))
                                            })
                                            .border_1()
                                            .border_color(gpui::transparent_black())
                                            .child(table::row(release_columns(
                                                release.version.clone(),
                                                release.name.clone(),
                                                release.released.clone(),
                                                release.package_type.clone(),
                                            ))),
                                        usable,
                                        CatalogAction::Select(release.id.clone()),
                                        activate,
                                        cx,
                                    );
                                    table::entry(id, position > 0, row)
                                },
                            )),
                    ),
            )
            .child(div().flex().flex_none().justify_end().child(action_button(
                "java-catalog-download",
                "Download",
                usable && selected.is_some(),
                CatalogAction::Install(selected.unwrap_or_default()),
                activate,
                cx,
            )))
    }
}

fn catalog_strip(
    id: &'static str,
    track_id: &'static str,
    label: &'static str,
    scroll: &ScrollHandle,
    items: impl IntoIterator<Item = Stateful<Div>>,
) -> Div {
    use super::scrollbar;
    let row = scrollbar::Axis::Horizontal
        .region(id, scroll)
        .accessibility_id(id)
        .role(Role::Group)
        .aria_label(translate(label))
        .flex()
        .items_center()
        .h(px(29.))
        .min_w_0()
        .gap_2()
        .children(items);
    div()
        .flex()
        .flex_col()
        .flex_none()
        .min_w_0()
        .gap_1()
        .child(scrollbar::horizontal_viewport(scroll, row))
        .child(scrollbar::horizontal_track(track_id, scroll))
}

fn catalog_choice<T: 'static>(
    id: String,
    label: &str,
    enabled: bool,
    selected: bool,
    action: CatalogAction,
    activate: fn(&mut T, CatalogAction, &mut Context<T>),
    cx: &Context<T>,
) -> Stateful<Div> {
    let icon = id
        .strip_prefix("java-catalog-provider/")
        .map(|key| format!("java/{key}.svg"));
    action_button(id, "", enabled && !selected, action, activate, cx)
        .aria_label(if selected {
            format!("{}, {}", translate(label), translate("selected")).into()
        } else {
            translate(label)
        })
        .aria_selected(selected)
        .justify_start()
        .gap_2()
        .px_2()
        .when_some(icon, |row, icon| {
            row.child(gpui::img(icon).size(px(18.)).flex_none())
        })
        .child(div().min_w_0().truncate().child(translate(label)))
        .when(selected, |row| {
            row.border_color(color("controls.focus")).opacity(1.)
        })
}

fn release_columns(
    version: impl Into<SharedString>,
    name: impl Into<SharedString>,
    released: impl Into<SharedString>,
    package: impl Into<SharedString>,
) -> [Div; 4] {
    [
        div()
            .w(gpui::relative(0.23))
            .flex_none()
            .child(div().truncate().child(version.into())),
        div()
            .flex_1()
            .min_w_0()
            .child(div().truncate().child(name.into())),
        div()
            .w(px(78.))
            .flex_none()
            .child(div().truncate().child(released.into())),
        div()
            .w(px(32.))
            .flex_none()
            .child(div().truncate().child(package.into())),
    ]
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
        keep_lists_while_loading: bool,
    ) -> CatalogQuery {
        if !keep_lists_while_loading {
            if provider != self.data.provider {
                self.data.majors.clear();
                self.data.recommended = None;
                self.data.downloads.clear();
            } else if major != self.major {
                self.data.downloads.clear();
            }
        }
        self.data.provider.clone_from(&provider);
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

    pub(super) fn complete(
        &mut self,
        result: Result<CatalogData, String>,
        preserve_existing_major: bool,
    ) {
        self.loading = false;
        match result {
            Ok(data) => {
                self.data = data;
                let available = if preserve_existing_major {
                    &self.data.majors
                } else {
                    self.visible_majors()
                };
                if self.major.is_some_and(|major| !available.contains(&major)) {
                    self.major = None;
                    self.data.downloads.clear();
                }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_switch_keeps_available_major_even_if_not_recommended() {
        let mut catalog = Catalog::default();
        catalog.query(Some("first".into()), Some(17), false, true);
        catalog.complete(
            Ok(CatalogData {
                majors: vec![17, 21],
                recommended: Some(vec![21]),
                ..CatalogData::default()
            }),
            true,
        );
        assert_eq!(catalog.major, Some(17));
        assert!(catalog.recommended_only);

        catalog.query(Some("second".into()), catalog.major, false, true);
        assert_eq!(catalog.data.majors, vec![17, 21]);
        assert!(catalog.loading);
        catalog.complete(
            Ok(CatalogData {
                majors: vec![21],
                recommended: Some(vec![21]),
                ..CatalogData::default()
            }),
            true,
        );
        assert_eq!(catalog.major, None);
    }
}
