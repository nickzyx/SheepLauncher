use gpui::{AnyElement, Context, Div, KeyDownEvent, Role, Stateful, Window, div, prelude::*, px};

use super::{
    PaletteSearch, Workspace, color, form::palette_form_body, palette_action, palette_row,
};
use crate::{
    backend::Release,
    workspace::{
        Dialog,
        creation::{archive_import::SOURCE as ARCHIVE_IMPORT, ftb_app::SOURCE as FTB_APP},
        version_list,
    },
};

#[derive(Default)]
pub(super) struct CreateForm {
    selected: Option<CreateAction>,
}

impl CreateForm {
    pub(super) fn has_selection(&self) -> bool {
        self.selected.is_some()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CreateAction {
    Group,
    Version,
    ImportPack,
}

impl CreateAction {
    const ALL: [Self; 3] = [Self::Group, Self::Version, Self::ImportPack];

    fn label(self) -> &'static str {
        match self {
            Self::Group => "Group",
            Self::Version => "Minecraft version",
            Self::ImportPack => "Import Instance…",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Group => "palette-create-group-field",
            Self::Version => "palette-create-version-field",
            Self::ImportPack => "palette-import-instance",
        }
    }

    fn enabled(self, from_group: bool, custom: bool) -> bool {
        (custom || self == Self::Group) && (!from_group || self != Self::ImportPack)
    }
}

#[derive(Clone)]
pub(super) enum ChoiceKind {
    Group,
    Version,
}

impl ChoiceKind {
    pub(super) fn title(&self) -> &'static str {
        match self {
            Self::Group => "Choose Group",
            Self::Version => "Choose Minecraft Version",
        }
    }

    pub(super) fn search_label(&self) -> &'static str {
        match self {
            Self::Group => "Search groups",
            Self::Version => "Search Minecraft versions",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CreateOption {
    Group(Option<String>),
    NewGroup,
    Version(String),
}

impl CreateOption {
    pub(super) fn label(&self) -> &str {
        match self {
            Self::Group(group) => group_label(group.as_deref()),
            Self::NewGroup => "New Group…",
            Self::Version(version) => version,
        }
    }

    pub(super) fn id(&self) -> String {
        match self {
            Self::Group(None) => "palette-create-group-ungrouped".into(),
            Self::Group(Some(name)) => format!("palette-create-group/{name}"),
            Self::NewGroup => "palette-create-new-group".into(),
            Self::Version(version) => format!("palette-create-version/{version}"),
        }
    }

    pub(super) fn detail(&self) -> Option<String> {
        None
    }
}

fn group_label(group: Option<&str>) -> &str {
    group.filter(|name| !name.is_empty()).unwrap_or("Ungrouped")
}

impl Workspace {
    pub(super) fn creation_versions(&self) -> &[Release] {
        match &self.dialog {
            Some(Dialog::Add { versions, .. }) => versions,
            _ => &[],
        }
    }

    pub(super) fn palette_version_list(
        &self,
        search: &PaletteSearch,
        scroll: &gpui::UniformListScrollHandle,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let filtered: Vec<_> = self
            .creation_versions()
            .iter()
            .enumerate()
            .filter(|(_, release)| release.matches_filter(&search.query))
            .map(|(index, _)| index)
            .collect();
        let count = filtered.len();
        let selected = search.selected.min(count.saturating_sub(1));
        let loading = matches!(self.dialog, Some(Dialog::Add { loading: true, .. }));
        let height = (window.viewport_size().height - px(200.)).clamp(px(48.), px(300.));
        let table = version_list::table(
            count,
            height,
            Some(scroll),
            cx,
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                range
                    .filter_map(|index| {
                        let release = this.creation_versions().get(*filtered.get(index)?)?;
                        Some(
                            version_list::row(
                                release,
                                index == selected,
                                true,
                                cx,
                                |this, window, cx, version| {
                                    this.select_palette_create_option(
                                        &CreateOption::Version(version.to_owned()),
                                        window,
                                        cx,
                                    )
                                },
                            )
                            .on_mouse_move(cx.listener(
                                move |this, _, _, cx| {
                                    if let Some(palette) = &mut this.palette
                                        && palette.search().selected != index
                                    {
                                        palette.search_mut().selected = index;
                                        cx.notify();
                                    }
                                },
                            )),
                        )
                    })
                    .collect()
            }),
        );
        let refresh = palette_row("palette-refresh-minecraft-versions", false)
            .accessibility_id("palette-refresh-minecraft-versions")
            .role(Role::Button)
            .aria_label(if loading {
                "Refreshing versions…"
            } else {
                "Refresh versions"
            })
            .child(if loading { "Refreshing…" } else { "Refresh" });
        div()
            .flex()
            .flex_col()
            .gap_1()
            .p_1()
            .child(
                self.palette_form_header(
                    "New Instance",
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .flex_1()
                        .min_w_0()
                        .child(div().flex_1().min_w_0().child(search.input.clone()))
                        .child(crate::workspace::table::padding_button(
                            "palette-minecraft-versions",
                            cx,
                        )),
                    cx,
                ),
            )
            .when(count > 0, |list| list.child(table))
            .when(count == 0, |list| {
                list.child(
                    div()
                        .p_2()
                        .text_color(color("commandPalette.mutedText"))
                        .child(if loading {
                            "Loading Minecraft versions…"
                        } else {
                            "No matching versions"
                        }),
                )
            })
            .when_some(self.dialog_error.as_ref(), |list, error| {
                list.child(div().p_2().child(error.clone()))
            })
            .child(if loading || self.busy {
                super::super::view::disabled_control(
                    refresh.opacity(crate::workspace::theme::DISABLED_OPACITY),
                )
            } else {
                palette_action(
                    refresh.focusable().tab_stop(true).on_key_down(cx.listener(
                        |this, event: &KeyDownEvent, window, cx| {
                            if matches!(event.keystroke.key.as_str(), "space" | "enter")
                                && !event.keystroke.modifiers.modified()
                            {
                                if !event.is_held {
                                    this.load_instance_versions(true, cx);
                                }
                                window.prevent_default();
                                cx.stop_propagation();
                            }
                        },
                    )),
                    |this, _, cx| this.load_instance_versions(true, cx),
                    cx,
                )
            })
            .children(self.creation_catalog_feedback("palette-version-catalog-feedback"))
            .into_any_element()
    }

    pub(super) fn palette_create_options(
        &self,
        kind: &ChoiceKind,
    ) -> (Vec<CreateOption>, Option<CreateOption>) {
        let Some(Dialog::Add {
            group,
            versions,
            version,
            creation,
            ..
        }) = &self.dialog
        else {
            return (Vec::new(), None);
        };
        match kind {
            ChoiceKind::Group => {
                let mut names = self.groups.keys().cloned().collect::<Vec<_>>();
                names.sort_by_cached_key(|name| name.to_lowercase());
                let options = [CreateOption::Group(None), CreateOption::NewGroup]
                    .into_iter()
                    .chain(
                        names
                            .into_iter()
                            .map(|name| CreateOption::Group(Some(name))),
                    )
                    .collect();
                let selected = if creation.editing_group {
                    CreateOption::NewGroup
                } else {
                    CreateOption::Group(group.clone())
                };
                (options, Some(selected))
            }
            ChoiceKind::Version => (
                versions
                    .iter()
                    .map(|release| CreateOption::Version(release.version.clone()))
                    .collect(),
                version.clone().map(CreateOption::Version),
            ),
        }
    }

    pub(super) fn select_palette_create_option(
        &mut self,
        option: &CreateOption,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.palette_back(window, cx);
        let Some(Dialog::Add {
            group,
            version,
            versions,
            creation,
            ..
        }) = &mut self.dialog
        else {
            return;
        };
        match option {
            CreateOption::Group(value) => {
                *group = value.clone();
                creation.editing_group = false;
            }
            CreateOption::NewGroup => {
                creation.editing_group = true;
                window.focus(&creation.new_group.read(cx).focus_handle(), cx);
            }
            CreateOption::Version(value) => {
                *version = Some(value.clone());
                if let Some(release) = versions.iter().find(|release| release.version == *value)
                    && let Some(index) = crate::workspace::creation::FILTERS
                        .iter()
                        .position(|(kind, _)| *kind == release.kind)
                {
                    creation.filters[index] = true;
                }
                self.update_creation_name(cx);
            }
        }
        cx.notify();
    }

    fn choose_palette_create_action(
        &mut self,
        action: CreateAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Dialog::Add {
            from_group,
            creation,
            ..
        }) = &self.dialog
        else {
            return;
        };
        if self.busy
            || creation.icon_picker.is_some()
            || !action.enabled(*from_group, creation.source == "custom")
        {
            return;
        }
        let kind = match action {
            CreateAction::Group => ChoiceKind::Group,
            CreateAction::Version => ChoiceKind::Version,
            CreateAction::ImportPack => {
                let icon = creation.icon.clone();
                if self.take_command_palette(window, cx) {
                    self.publish_selection();
                    self.open_add(cx);
                    if let Some(Dialog::Add { creation, .. }) = self.creation_dialog_mut() {
                        creation.icon = icon;
                        self.set_source("import", cx);
                    }
                }
                return;
            }
        };
        self.push_palette_create_choice(kind, window, cx);
    }

    fn palette_create_form_mut(&mut self) -> Option<&mut CreateForm> {
        Some(&mut self.palette.as_mut()?.form.as_mut()?.create)
    }

    pub(super) fn palette_create_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if event.keystroke.key == "escape" && self.dismiss_creation_menu(cx) {
            return true;
        }
        let Some(Dialog::Add {
            from_group,
            creation,
            ..
        }) = &self.dialog
        else {
            return false;
        };
        if creation.icon_picker.is_some() || creation.source == "curseforge" {
            return false;
        }
        let from_group = *from_group;
        let custom = creation.source == "custom";
        if creation.source == ARCHIVE_IMPORT
            && creation
                .archive_import
                .input
                .read(cx)
                .focus_handle()
                .is_focused(window)
            && !event.keystroke.modifiers.platform
        {
            return false;
        }
        if !custom
            && creation.focused_pack_input(window, cx).is_some()
            && event.keystroke.key != "escape"
        {
            return if event.keystroke.key == "enter" {
                self.pack_search_enter(window, cx)
            } else {
                false
            };
        }
        let group_focused = creation.editing_group
            && creation
                .new_group
                .read(cx)
                .focus_handle()
                .is_focused(window);
        if group_focused {
            return false;
        }
        let Some(form) = self.palette_create_form_mut() else {
            return false;
        };
        let stroke = &event.keystroke;
        let modifiers = stroke.modifiers;
        let key = stroke.key.as_str();
        if matches!(key, "up" | "down" | "tab")
            && !(modifiers.platform || modifiers.control || modifiers.alt || modifiers.function)
        {
            let actions = [None]
                .into_iter()
                .chain(
                    CreateAction::ALL
                        .into_iter()
                        .filter(|action| action.enabled(from_group, custom))
                        .map(Some),
                )
                .collect::<Vec<_>>();
            let selected = actions
                .iter()
                .position(|action| *action == form.selected)
                .unwrap_or_default();
            let backward = key == "up" || (key == "tab" && modifiers.shift);
            let offset = if backward { actions.len() - 1 } else { 1 };
            form.selected = actions[(selected + offset) % actions.len()];
            cx.notify();
            return true;
        }
        if key == "enter" && modifiers == gpui::Modifiers::command() {
            self.submit_dialog(cx);
            return true;
        }
        if key == "enter"
            && !modifiers.modified()
            && let Some(action) = form.selected
        {
            self.choose_palette_create_action(action, window, cx);
            return true;
        }
        if stroke.key_char.is_some() && form.selected.take().is_some() {
            cx.notify();
        }
        false
    }

    pub(super) fn palette_create(&self, cx: &Context<Self>) -> AnyElement {
        let Some(Dialog::Add {
            name,
            group,
            from_group,
            versions,
            version,
            loading,
            creation,
        }) = &self.dialog
        else {
            return div().into_any_element();
        };
        if creation.source == "curseforge" {
            return div()
                .flex()
                .flex_col()
                .pt(px(4.))
                .child(self.palette_form_header("New Instance", div(), cx))
                .child(
                    palette_form_body()
                        .gap_1()
                        .child(self.creation_sources(creation, cx))
                        .child(self.creation_picker(creation, true, cx)),
                )
                .into_any_element();
        }
        let enabled = creation.ready(version.as_deref(), cx);
        let ftb_app = creation.source == FTB_APP;
        let archive = creation.source == ARCHIVE_IMPORT;
        let archive_locked = archive && self.busy;
        let selected = self
            .palette
            .as_ref()
            .and_then(|palette| palette.form.as_ref())
            .and_then(|form| form.create.selected);
        let version_label = if *loading {
            "Loading versions…"
        } else {
            version.as_deref().unwrap_or("Choose a version…")
        };
        let rows = CreateAction::ALL
            .into_iter()
            .filter(|action| action.enabled(*from_group, creation.source == "custom"))
            .map(|action| {
                let value = match action {
                    CreateAction::Group if creation.editing_group => Some("New Group…"),
                    CreateAction::Group => Some(group_label(group.as_deref())),
                    CreateAction::Version => Some(version_label),
                    CreateAction::ImportPack => Some("Modrinth .mrpack or instance .zip"),
                };
                self.palette_create_row(
                    action,
                    value,
                    selected,
                    !self.busy && creation.icon_picker.is_none(),
                    cx,
                )
            });
        let name = div()
            .min_w_0()
            .flex_1()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if let Some(form) = this.palette_create_form_mut()
                        && form.selected.take().is_some()
                    {
                        cx.notify();
                    }
                }),
            )
            .child(if archive_locked {
                Self::archive_locked_text(
                    "creation-instance-name",
                    "Instance name",
                    name.read(cx).value().to_owned().into(),
                )
                .into_any_element()
            } else {
                name.clone().into_any_element()
            });
        div()
            .flex()
            .flex_col()
            .pt(px(4.))
            .child(self.palette_form_header(
                if archive {
                    "Import Instance"
                } else {
                    "New Instance"
                },
                name,
                cx,
            ))
            .child(
                palette_form_body()
                    .gap_1()
                    .child(self.creation_sources(creation, cx))
                    .when(archive, |body| {
                        body.child(self.creation_picker(creation, true, cx))
                    })
                    .children(rows)
                    .when(!ftb_app && !archive, |body| {
                        body.child(self.creation_icon_control(creation, cx))
                            .child(self.creation_template_control(creation, cx))
                            .child(self.creation_root_control(creation, cx))
                    })
                    .when(creation.editing_group, |body| {
                        if archive_locked {
                            body.child(Self::archive_locked_text(
                                "creation-new-group-name",
                                "New group name",
                                creation.new_group.read(cx).value().to_owned().into(),
                            ))
                        } else {
                            body.child(creation.new_group.clone())
                        }
                    })
                    .when(!archive, |body| {
                        body.child(self.creation_picker(creation, true, cx))
                    })
                    .when(
                        creation.source == "custom" && !*loading && versions.is_empty(),
                        |body| {
                            body.child(
                                div()
                                    .px(px(10.))
                                    .text_color(color("commandPalette.mutedText"))
                                    .child(
                                        "Open the Minecraft version list to refresh the catalog.",
                                    ),
                            )
                        },
                    ),
            )
            .child(self.palette_form_footer(
                if ftb_app || archive {
                    "Import Instance"
                } else {
                    "Create Instance"
                },
                enabled,
                false,
                cx,
            ))
            .into_any_element()
    }

    fn palette_create_row(
        &self,
        action: CreateAction,
        value: Option<&str>,
        selected: Option<CreateAction>,
        enabled: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let id = action.id();
        palette_row(id, enabled && selected == Some(action))
            .accessibility_id(id)
            .role(Role::Button)
            .aria_label(action.label())
            .child(div().min_w_0().truncate().child(action.label()))
            .when_some(value, |row, value| {
                row.aria_description(value.to_owned()).child(
                    div()
                        .min_w_0()
                        .truncate()
                        .ml_2()
                        .opacity(0.8)
                        .child(value.to_owned()),
                )
            })
            .when(!enabled, |row| {
                super::super::view::disabled_control(
                    row.opacity(crate::workspace::theme::DISABLED_OPACITY),
                )
            })
            .when(enabled, |row| {
                palette_action(
                    row,
                    move |this, window, cx| this.choose_palette_create_action(action, window, cx),
                    cx,
                )
            })
    }
}
