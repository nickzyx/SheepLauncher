use gpui::{
    AnyElement, Background, Bounds, Context, Div, FontWeight, PathBuilder, Pixels, Role, Stateful,
    Toggled, Window, canvas, div, fill, img, linear_color_stop, linear_gradient, point, prelude::*,
    px, rgb, rgba, size,
};

use super::{Preferences, translate};
use crate::{
    macos::dock_icon,
    workspace::{preferences::shell, scrollbar, theme::color},
};

#[derive(Clone, Copy)]
enum Preview {
    Auto,
    Light,
    Dark,
    Classic,
    Glass,
}

impl Preview {
    fn option(self) -> (&'static str, &'static str) {
        match self {
            Self::Auto => ("auto", "Auto"),
            Self::Light => ("light", "Light"),
            Self::Dark => ("dark", "Dark"),
            Self::Classic => ("classic", "Classic"),
            Self::Glass => ("glass", "Glass"),
        }
    }

    fn artwork(self) -> impl IntoElement {
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) {
                    return;
                }
                paint_wallpaper(bounds, window);
                match self {
                    Self::Auto | Self::Light | Self::Dark => paint_window(self, bounds, window),
                    Self::Classic | Self::Glass => paint_orb(self, bounds, window),
                }
            },
        )
        .size_full()
    }
}

impl Preferences {
    pub(in crate::workspace::preferences) fn appearance_card(
        &self,
        cx: &Context<Self>,
    ) -> AnyElement {
        let scheme = self.color_scheme(cx);
        let style = self.get("InterfaceStyle", cx);
        let tint = self.get("TintWithTheme", cx) != "false";
        shell::preferences_card()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .pt(px(10.))
                    .pb_2()
                    .child(option_group(
                        "Color scheme",
                        3.,
                        [Preview::Auto, Preview::Light, Preview::Dark]
                            .map(|preview| self.appearance_option(preview, &scheme, cx)),
                    ))
                    .child(div().flex_none().w(px(1.)).bg(color("controls.divider")))
                    .child(option_group(
                        "Interface style",
                        2.,
                        [Preview::Classic, Preview::Glass]
                            .map(|preview| self.appearance_option(preview, &style, cx)),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .min_h(px(38.))
                    .border_t_1()
                    .border_color(color("controls.divider"))
                    .child(translate("Tint with theme"))
                    .child(shell::action(
                        shell::preferences_toggle(
                            "TintWithTheme",
                            translate("Tint with theme"),
                            tint,
                        ),
                        "TintWithTheme",
                        true,
                        cx,
                        move |prefs, _, cx| {
                            prefs.set("TintWithTheme", if tint { "false" } else { "true" }, cx);
                        },
                    )),
            )
            .into_any_element()
    }

    pub(in crate::workspace::preferences) fn prepare_dock_previews(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let scale = dock_icon::preview_scale(window.scale_factor());
        let task = &mut self.dock_preview_tasks[scale - 1];
        if task.is_some() || dock_icon::previews_loaded(scale) {
            return;
        }
        *task = Some(cx.spawn(async move |weak, cx| {
            cx.background_executor()
                .spawn(async move { dock_icon::load_previews(scale) })
                .await;
            let _ = weak.update(cx, |_, cx| cx.notify());
        }));
    }

    pub(in crate::workspace::preferences) fn dock_icon_card(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let current = dock_icon::resolve(self.initial.get("DockIcon").map_or("", String::as_str));
        let accent = color("window.accent");
        let scale = dock_icon::preview_scale(window.scale_factor());
        let scroll = &self.dock_icon_scroll;
        let tile = |width, selected| {
            div()
                .w(px(width))
                .h(px(68.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(12.))
                .border_2()
                .border_color(if selected {
                    accent
                } else {
                    gpui::transparent_black().into()
                })
        };
        let dynamic = translate("Dynamic");
        let dynamic_selected = current.is_none();
        let dynamic_tile = dock_icon_option(
            dock_icon::SYSTEM,
            dynamic.clone(),
            dynamic_selected,
            div()
                .w(px(272.))
                .flex()
                .flex_col()
                .child(
                    div()
                        .h(px(23.))
                        .pl_1()
                        .text_size(px(12.))
                        .text_color(color("controls.secondary"))
                        .child(dynamic),
                )
                .child(tile(272., dynamic_selected).gap(px(2.)).children(
                    dock_icon::DYNAMIC.iter().map(|artwork| dock_preview(artwork, scale)),
                ))
                .child(shell::picker_caption("Sheep Launcher", dynamic_selected)),
            cx,
        );
        shell::preferences_card()
            .px_0()
            .min_w_0()
            .overflow_hidden()
            .child(scrollbar::horizontal_viewport(
                scroll,
                scrollbar::Axis::Horizontal
                    .region("dock-icon-options", scroll)
                    .accessibility_id("preferences-dock-icons")
                    .role(Role::RadioGroup)
                    .aria_label(translate("Dock Icon"))
                    .w_full()
                    .min_w_0()
                    .flex()
                    .items_start()
                    .gap_2()
                    .px(px(10.))
                    .pt_2()
                    .pb(px(6.))
                    .child(
                        div().flex().flex_none().gap_2().child(dynamic_tile).child(
                            div()
                                .mt(px(33.))
                                .w(px(1.))
                                .h(px(48.))
                                .bg(color("controls.divider")),
                        ),
                    )
                    .children(dock_icon::ARTWORK.iter().map(|icon| {
                        let label = translate(icon.label);
                        let selected = current.is_some_and(|current| current.id == icon.id);
                        dock_icon_option(
                            icon.id,
                            label.clone(),
                            selected,
                            div()
                                .pt(px(23.))
                                .w(px(80.))
                                .flex()
                                .flex_col()
                                .items_center()
                                .child(tile(68., selected).child(dock_preview(&icon.artwork, scale)))
                                .child(shell::picker_caption(label, selected).w_full()),
                            cx,
                        )
                    })),
            ))
            .child(
                div()
                    .px_1()
                    .pb_2()
                    .child(scrollbar::horizontal_track("dock-icons", scroll)),
            )
            .into_any_element()
    }

    fn appearance_option(
        &self,
        preview: Preview,
        current: &str,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let (id, name) = preview.option();
        let label = translate(name);
        let selected = current == id;
        let accent = color("window.accent");
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label.clone())
            .aria_selected(selected)
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .group(id)
            .rounded(px(18.))
            .focus_visible(move |option| option.bg(accent.opacity(0.12)))
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .w_full()
                    .h(px(93.))
                    .flex_none()
                    .rounded(px(18.))
                    .border_2()
                    .border_color(if selected {
                        accent
                    } else {
                        gpui::transparent_black().into()
                    })
                    .group_hover(id, move |tile| {
                        tile.border_color(if selected {
                            accent
                        } else {
                            accent.opacity(0.55)
                        })
                    })
                    .p(px(2.))
                    .child(
                        div()
                            .size_full()
                            .overflow_hidden()
                            .rounded(px(14.))
                            .border_1()
                            .border_color(rgba(0x5eafff32))
                            .bg(gradient(160., 0x03497f, 0x012855))
                            .child(preview.artwork()),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .truncate()
                    .text_center()
                    .text_size(px(11.))
                    .text_color(color(if selected {
                        "window.text"
                    } else {
                        "controls.secondary"
                    }))
                    .when(selected, |title| title.font_weight(FontWeight::SEMIBOLD))
                    .child(label),
            )
            .on_click(cx.listener(move |prefs, _, _, cx| match preview {
                Preview::Auto | Preview::Light | Preview::Dark => prefs.choose_scheme(id, cx),
                Preview::Classic | Preview::Glass => prefs.set("InterfaceStyle", id, cx),
            }))
    }
}

fn dock_preview(artwork: &dock_icon::DockPreview, scale: usize) -> Div {
    let side = px(artwork.size as f32);
    div()
        .flex_none()
        .size(side)
        .when_some(artwork.preview(scale), |preview, image| {
            preview.child(img(image).size(side))
        })
}

fn dock_icon_option(
    id: &'static str,
    label: gpui::SharedString,
    selected: bool,
    content: Div,
    cx: &Context<Preferences>,
) -> Stateful<Div> {
    let control_id = format!("preferences-dock-icon/{id}");
    let accent = color("window.accent");
    shell::action(
        div()
            .id(control_id.clone())
            .role(Role::RadioButton)
            .aria_label(label)
            .aria_toggled(if selected {
                Toggled::True
            } else {
                Toggled::False
            })
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .flex_none()
            .rounded(px(10.))
            .focus_visible(move |option| option.bg(accent.opacity(0.15)))
            .child(content),
        control_id,
        true,
        cx,
        move |prefs, _, cx| prefs.set("DockIcon", id, cx),
    )
}

fn option_group(
    title: &'static str,
    width: f32,
    choices: impl IntoIterator<Item = Stateful<Div>>,
) -> Stateful<Div> {
    let label = translate(title);
    div()
        .id(title)
        .role(Role::Group)
        .aria_label(label.clone())
        .flex()
        .flex_col()
        .gap_1()
        .flex_basis(px(0.))
        .flex_grow(width)
        .min_w_0()
        .child(
            div()
                .px(px(4.))
                .truncate()
                .text_size(px(12.))
                .text_color(color("controls.secondary"))
                .child(label),
        )
        .child(div().flex().gap_1().children(choices))
}

fn gradient(angle: f32, top: u32, bottom: u32) -> Background {
    linear_gradient(
        angle,
        linear_color_stop(rgb(top), 0.),
        linear_color_stop(rgb(bottom), 1.),
    )
}

fn paint_wallpaper(bounds: Bounds<Pixels>, window: &mut Window) {
    let radius = px(13.0).min(bounds.size.width.min(bounds.size.height) / 2.);
    let corner_x = radius / bounds.size.width;
    let corner_y = radius / bounds.size.height;
    let mut facet = |vertices: &[(f32, f32)], gradient: Background| {
        let mut path = PathBuilder::fill();
        for (index, &(x, y)) in vertices.iter().enumerate() {
            let vertex = bounds.origin + point(bounds.size.width * x, bounds.size.height * y);
            if index == 0 {
                path.move_to(vertex);
            } else {
                path.line_to(vertex);
            }
        }
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, gradient);
        }
    };

    facet(
        &[
            (0.38, 0.),
            (0.59, 0.),
            (0.31, 0.29),
            (0.16, 0.70),
            (corner_x * 0.12, 1. - corner_y * 0.54),
            (0., 1. - corner_y),
        ],
        gradient(133., 0x01274c, 0x06497e),
    );
    facet(
        &[
            (0., 0.35),
            (0.14, 0.61),
            (0.34, 1.),
            (corner_x, 1.),
            (corner_x * 0.29, 1. - corner_y * 0.29),
            (0., 1. - corner_y),
        ],
        gradient(178., 0x07568b, 0x034474),
    );
    facet(
        &[
            (0., 0.77),
            (0.28, 0.38),
            (0.34, 0.28),
            (0.25, 0.70),
            (corner_x * 0.29, 1. - corner_y * 0.29),
            (0., 1. - corner_y),
        ],
        gradient(128., 0x075997, 0x0064a6),
    );
    facet(
        &[(0.44, 1.), (0.71, 0.69), (1., 0.44), (1., 0.58), (0.62, 1.)],
        gradient(178., 0x07588e, 0x034172),
    );
    facet(
        &[
            (0.62, 1.),
            (1., 0.58),
            (1., 1. - corner_y),
            (1. - corner_x * 0.29, 1. - corner_y * 0.29),
            (1. - corner_x, 1.),
        ],
        gradient(154., 0x064982, 0x013162),
    );
}

fn paint_window(preview: Preview, bounds: Bounds<Pixels>, window: &mut Window) {
    let light = matches!(preview, Preview::Light);
    let width = (bounds.size.width - px(8.)).clamp(px(0.), px(44.));
    let scale = width / px(44.);
    let unit = |value| px(value) * scale;
    let miniature = Bounds::centered_at(bounds.center(), size(width, unit(40.)));
    let at = |x, y| miniature.origin + point(unit(x), unit(y));
    let rounded_rect = |x, y, w, h, radius, color: u32| {
        fill(Bounds::new(at(x, y), size(unit(w), unit(h))), rgb(color)).corner_radii(unit(radius))
    };
    let swatch = |mode, path| u32::from(crate::workspace::theme::mode_color(mode, path)) >> 8;
    let frame = swatch(light, "window.background");
    let pane_border = swatch(light, "window.border");
    let pane_fill = swatch(light, "panes.background");
    window.paint_quad(rounded_rect(0., 1., 44., 40., 7., frame).background(rgba(0x000e2266)));
    window.paint_quad(rounded_rect(0., 0., 44., 40., 7., frame));
    for (x, y, w, h) in [
        (3., 10., 38., 14.),
        (3., 26., 18., 11.),
        (23., 26., 18., 11.),
    ] {
        window.paint_quad(
            rounded_rect(x, y, w, h, 2.4, pane_fill)
                .border_widths(unit(0.8))
                .border_color(rgb(pane_border)),
        );
    }
    if matches!(preview, Preview::Auto) {
        let mut path = PathBuilder::fill();
        path.move_to(at(7., 0.));
        path.line_to(at(28., 0.));
        path.line_to(at(15., 40.));
        path.line_to(at(7., 40.));
        path.curve_to(at(0., 33.), at(0., 40.));
        path.line_to(at(0., 7.));
        path.curve_to(at(7., 0.), at(0., 0.));
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, rgb(swatch(true, "window.background")));
        }
        window.paint_quad(rounded_rect(
            3.,
            10.,
            20.,
            0.8,
            0.4,
            swatch(true, "window.border"),
        ));
        window.paint_quad(rounded_rect(
            3.,
            23.,
            16.,
            0.8,
            0.4,
            swatch(true, "window.border"),
        ));
        window.paint_quad(rounded_rect(
            3.,
            26.,
            15.,
            0.8,
            0.4,
            swatch(true, "window.border"),
        ));
    }
    for (x, color) in [(4., 0xff5e57), (9., 0xffbd2e), (14., 0x27c840)] {
        window.paint_quad(rounded_rect(x, 3., 3.4, 3.4, 1.7, color));
    }
}

fn paint_orb(preview: Preview, bounds: Bounds<Pixels>, window: &mut Window) {
    let diameter = (bounds.size.width - px(8.)).clamp(px(0.), px(42.));
    let ball = Bounds::centered_at(bounds.center(), size(diameter, diameter));
    let glass = matches!(preview, Preview::Glass);
    let surface = if glass {
        linear_gradient(
            154.,
            linear_color_stop(rgba(0x233049da), 0.),
            linear_color_stop(rgba(0x110f1af2), 1.),
        )
    } else {
        gradient(146., 0x15121f, 0x100e19)
    };
    window.paint_quad(
        fill(ball, surface)
            .corner_radii(diameter / 2.)
            .border_widths(px(1.))
            .border_color(rgb(if glass { 0x405670 } else { 0x1e283d })),
    );
}
