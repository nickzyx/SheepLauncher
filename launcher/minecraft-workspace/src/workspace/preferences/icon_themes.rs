use super::{
    ICON_PACKS, Preferences,
    custom_theme::{self, Kind},
    translate,
};
use crate::{
    icons::{self, IconLayer},
    workspace::{
        editor,
        input::TextInput,
        palette,
        preferences::shell,
        scrollbar,
        theme::{self, color},
    },
};
use gpui::{Context, Div, Entity, FontWeight, Role, ScrollHandle, div, prelude::*, px};

struct Pack {
    id: String,
    name: String,
    custom: bool,
    layers: Vec<IconLayer>,
}

pub(in crate::workspace::preferences) struct IconGallery {
    search: Entity<TextInput>,
    list: ScrollHandle,
    grid: ScrollHandle,
    selected: Option<String>,
    light: Option<bool>,
    packs: Vec<Pack>,
}

impl IconGallery {
    pub(in crate::workspace::preferences) fn new(cx: &mut Context<Preferences>) -> Self {
        let search = cx.new(|cx| {
            TextInput::new("", "Search themes…", cx)
                .inline()
                .accessible_label("Search icon themes")
                .accessible_id("icon-theme-search")
        });
        cx.observe(&search, |this, _, cx| {
            this.icon_gallery.list.set_offset(Default::default());
            cx.notify()
        })
        .detach();
        Self {
            search,
            list: ScrollHandle::new(),
            grid: ScrollHandle::new(),
            selected: None,
            light: None,
            packs: Vec::new(),
        }
    }
    pub(in crate::workspace::preferences) fn invalidate(&mut self) {
        self.packs.clear();
    }
    pub(in crate::workspace::preferences) fn reset_selection(&mut self) {
        self.selected = None;
    }

    fn load(&mut self, root: &std::path::Path) {
        if !self.packs.is_empty() {
            return;
        }
        let custom = custom_theme::installed(root, Kind::Icons);
        let builtins = ICON_PACKS
            .iter()
            .filter(|(id, _)| !custom.contains_key(*id))
            .map(|&(id, name)| (id.to_string(), name.to_string(), false));
        self.packs = builtins
            .chain(
                custom
                    .iter()
                    .map(|(id, name)| (id.clone(), name.clone(), true)),
            )
            .map(|(id, name, custom)| {
                let layers = if custom {
                    custom_theme::icon_sources_with_fallbacks(root, &id).unwrap_or_default()
                } else {
                    Vec::new()
                };
                let layers = icons::theme_layers(Some(&id), layers);
                Pack {
                    id,
                    name,
                    custom,
                    layers,
                }
            })
            .collect();
    }
}

type Sample = (&'static str, &'static str);
const GROUPS: &[(&str, &[Sample])] = &[
    (
        "Launcher",
        &[
            ("manage", "Launcher"),
            ("java", "Java"),
            ("appearance", "Appearance"),
            ("language", "Language"),
            ("accounts", "Accounts"),
            ("settings", "Settings"),
        ],
    ),
    (
        "Instances",
        &[
            ("version", "Version"),
            ("mods", "Mods"),
            ("worlds", "Worlds"),
            ("screenshots", "Screenshots"),
            ("folder", "Folder"),
            ("notes", "Notes"),
        ],
    ),
    (
        "Game content",
        &[
            ("resource-packs", "Resources"),
            ("shader-packs", "Shaders"),
            ("data-packs", "Data Packs"),
            ("texture-packs", "Textures"),
            ("servers", "Servers"),
            ("core-mods", "Core Mods"),
        ],
    ),
    (
        "Tools & network",
        &[
            ("custom-commands", "Commands"),
            ("logs", "Logs"),
            ("memory", "Memory"),
            ("proxy", "Proxy"),
            ("refresh", "Refresh"),
            ("upgrade", "Updates"),
        ],
    ),
];

impl Preferences {
    pub(in crate::workspace::preferences) fn icon_themes(
        &mut self,
        window: &gpui::Window,
        cx: &Context<Self>,
    ) -> Div {
        let viewport = window.viewport_size();
        let compact = viewport.width < px(880.);
        self.icon_gallery
            .load(&self.launcher.data.join(Kind::Icons.directory()));
        let gallery = &self.icon_gallery;
        let active = self.get(Kind::Icons.key(), cx);
        let selected = gallery.selected.as_deref().unwrap_or(&active);
        let pack = gallery
            .packs
            .iter()
            .find(|p| p.id == selected)
            .or_else(|| gallery.packs.iter().find(|p| p.id == active))
            .unwrap_or(&gallery.packs[0]);

        let applied = active == pack.id;
        let custom = applied && pack.custom;
        let left = self.icon_pack_list(pack, &active, compact, custom, cx);
        let panel = self.icon_preview_panel(pack, compact, cx);
        let id = pack.id.clone();
        let actions = div()
            .flex()
            .flex_wrap()
            .justify_between()
            .gap_2()
            .items_center()
            .child(shell::action(
                editor::primary("apply-icon-theme", "Apply Theme", !applied),
                "apply-icon-theme",
                !applied,
                cx,
                move |this, _, cx| this.set("IconTheme", &id, cx),
            ))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .flex_wrap()
                    .when(!compact, |d| d.child(self.icon_actions(custom, cx)))
                    .child(shell::action(
                        editor::button("cancel-icon-theme", "Cancel", !applied),
                        "cancel-icon-theme",
                        !applied,
                        cx,
                        |this, _, cx| {
                            this.icon_gallery.reset_selection();
                            cx.notify()
                        },
                    )),
            );
        div()
            .flex_none()
            .h((viewport.height - px(108.)).clamp(px(300.), px(550.)))
            .flex()
            .gap_1()
            .child(left)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(panel)
                    .child(actions),
            )
    }

    fn icon_pack_list(
        &self,
        pack: &Pack,
        active: &str,
        compact: bool,
        custom: bool,
        cx: &Context<Self>,
    ) -> Div {
        let gallery = &self.icon_gallery;
        let query = gallery.search.read(cx).value().trim().to_lowercase();
        let matched = gallery
            .packs
            .iter()
            .enumerate()
            .filter(|(_, p)| p.name.to_lowercase().contains(&query))
            .collect::<Vec<_>>();
        let list = scrollbar::Axis::Vertical
            .region("icon-themes", &gallery.list)
            .accessibility_id("icon-theme-options")
            .role(Role::ListBox)
            .aria_label(translate("Icon Themes"))
            .flex()
            .flex_col()
            .gap_2()
            .min_h_0()
            .flex_1()
            .pr_3()
            .when(matched.is_empty(), |d| {
                d.child(translate("No matching themes"))
            })
            .children(matched.into_iter().map(|(index, p)| {
                Self::icon_pack_card(index, p, pack.id == p.id, active == p.id, cx)
            }));
        div()
            .flex()
            .flex_col()
            .w(gpui::relative(0.32))
            .min_w(px(170.))
            .max_w(px(260.))
            .gap_3()
            .child(
                div()
                    .mr_3()
                    .h(px(30.))
                    .flex_none()
                    .px_2()
                    .rounded(px(7.))
                    .bg(color("controls.search"))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(palette::search_icon())
                    .child(gallery.search.clone()),
            )
            .child(
                scrollbar::with_scrollbar("icon-pack-scroll", &gallery.list, list)
                    .on_scroll(scrollbar::Axis::Vertical.contain_scroll(&gallery.list)),
            )
            .when(compact, |d| d.child(self.icon_actions(custom, cx)))
    }

    fn icon_pack_card(
        index: usize,
        p: &Pack,
        picked: bool,
        applied: bool,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let id = p.id.clone();
        let (title, description) = if p.custom {
            (p.name.as_str(), "Custom theme")
        } else if id == "workspace" {
            (p.name.as_str(), "Default")
        } else if id == icons::KUBAI_LINE {
            (p.name.as_str(), "Kubai Icons")
        } else {
            (
                p.name.strip_prefix("MultiMC · ").unwrap_or(&p.name),
                "MultiMC",
            )
        };
        let card = div()
            .id(("icon-theme", index))
            .role(Role::ListBoxOption)
            .aria_selected(picked)
            .when(applied, |card| card.aria_description(translate("Applied")))
            .aria_label(p.name.clone())
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .flex_none()
            .rounded(px(10.))
            .border_1()
            .bg(theme::preset_color("settings.card", "controls.card"))
            .border_color(color("controls.divider"))
            .when(picked, |d| {
                d.bg(color("window.selection"))
                    .border_color(color("window.accent"))
            })
            .when(!picked, |d| d.hover(|s| s.bg(color("controls.rowHover"))))
            .focus_visible(|s| s.border_color(color("controls.focus")))
            .py_2()
            .px_3()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_1()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title.to_string()),
                    )
                    .when(applied, |d| {
                        d.child(
                            div()
                                .flex_none()
                                .size(px(15.))
                                .rounded_full()
                                .bg(color("window.accent"))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    icons::glyph("check", color("controls.primaryText").into())
                                        .size(px(11.)),
                                ),
                        )
                    }),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(color("controls.secondary"))
                    .child(translate(description)),
            )
            .child(div().mt_1().flex().gap_1().children(
                ["folder", "worlds", "screenshots", "settings"].map(|key| {
                    icons::preview_icon(&p.layers, key, theme::light_mode()).size(px(24.))
                }),
            ));
        shell::action(
            card,
            format!("icon-theme/{id}"),
            true,
            cx,
            move |this, _, cx| {
                this.icon_gallery.selected = Some(id.clone());
                cx.notify();
            },
        )
    }

    fn icon_background_toggle(light: bool, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .flex_none()
            .p(px(2.))
            .rounded(px(7.))
            .bg(color("controls.search"))
            .children([(true, "Light"), (false, "Dark")].map(|(mode, label)| {
                div()
                    .id(("icon-background", mode as usize))
                    .role(Role::Button)
                    .aria_label(translate(label))
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .rounded(px(5.))
                    .px_2()
                    .py_1()
                    .text_size(px(12.))
                    .text_color(color("controls.secondary"))
                    .when(mode == light, |d| {
                        d.bg(color("controls.button"))
                            .text_color(color("window.text"))
                    })
                    .focus_visible(|s| s.bg(color("window.selection")))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.icon_gallery.light = Some(mode);
                        cx.notify();
                    }))
                    .child(translate(label))
            }))
    }

    fn icon_preview_panel(&self, pack: &Pack, compact: bool, cx: &Context<Self>) -> Div {
        let gallery = &self.icon_gallery;
        let light = gallery.light.unwrap_or_else(theme::light_mode);
        let toggle = Self::icon_background_toggle(light, cx);
        let secondary = theme::mode_color(light, "controls.secondary");
        let grid = scrollbar::Axis::Vertical
            .region("icon-group-grid", &gallery.grid)
            .accessibility_id("icon-theme-preview-grid")
            .role(Role::Group)
            .aria_label(translate("Icon preview"))
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2()
            .px_3()
            .py_2()
            .text_color(theme::mode_color(light, "window.text"))
            .children(GROUPS.iter().map(|&(group, items)| {
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(translate(group)),
                    )
                    .child(
                        div()
                            .grid()
                            .grid_cols(if compact { 3 } else { 6 })
                            .gap_y_2()
                            .children(items.iter().map(|&(key, label)| {
                                div()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .gap(px(3.))
                                    .child(
                                        icons::preview_icon(&pack.layers, key, light).size(px(48.)),
                                    )
                                    .child(
                                        div()
                                            .max_w_full()
                                            .truncate()
                                            .text_color(secondary)
                                            .text_size(px(if compact { 10. } else { 11. }))
                                            .child(translate(label)),
                                    )
                            })),
                    )
            }));

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .rounded(px(10.))
            .overflow_hidden()
            .border_1()
            .border_color(color("controls.divider"))
            .bg(theme::preset_color("settings.card", "controls.card"))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(color("controls.divider"))
                    .child(
                        div()
                            .min_w_0()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(pack.name.clone()),
                    )
                    .child(toggle),
            )
            .child(
                scrollbar::with_scrollbar("icon-preview-scroll", &gallery.grid, grid)
                    .on_scroll(scrollbar::Axis::Vertical.contain_scroll(&gallery.grid))
                    .rounded_b(px(9.))
                    .bg(theme::mode_color(light, "controls.card")),
            )
    }
}
