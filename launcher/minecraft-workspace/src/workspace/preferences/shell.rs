use gpui::{
    Bounds, BoxShadow, ContentMask, Context, Div, ElementId, Entity, FocusHandle, FontWeight,
    KeyDownEvent, MouseButton, Pixels, Rgba, Role, ScrollHandle, SharedString, Size, Stateful,
    TitlebarOptions, Window, WindowBounds, WindowOptions, canvas, div, fill, linear_color_stop,
    linear_gradient, point, prelude::*, px, size,
};

use crate::{
    icons::{glyph, settings_icon},
    workspace::{
        account_window::hint_below,
        input::TextInput,
        palette, scrollbar,
        theme::{self, color, preset_color},
    },
};

pub(in crate::workspace) fn action<T: 'static>(
    control: Stateful<Div>,
    id: impl Into<SharedString>,
    enabled: bool,
    cx: &Context<T>,
    activate: impl Fn(&mut T, &mut Window, &mut Context<T>) + Clone + 'static,
) -> Stateful<Div> {
    let control = control.accessibility_id(id);
    if !enabled {
        return crate::workspace::view::disabled_control(control.tab_stop(false));
    }
    let click = activate.clone();
    let owner = cx.weak_entity();
    control
        .on_click(cx.listener(move |this, _, window, cx| click(this, window, cx)))
        .on_a11y_action(gpui::AccessibleAction::Click, move |_, window, cx| {
            let _ = owner.update(cx, |this, cx| activate(this, window, cx));
        })
}

pub(in crate::workspace) fn environment_row(
    name: impl IntoElement,
    value: impl IntoElement,
    actions: impl IntoElement,
) -> Div {
    setting_row()
        .gap_2()
        .flex_none()
        .child(
            div()
                .w(gpui::relative(0.32))
                .flex_none()
                .min_w_0()
                .flex()
                .items_center()
                .child(name),
        )
        .child(div().flex_1().min_w_0().flex().items_center().child(value))
        .child(div().flex().flex_none().justify_end().child(actions))
}

pub(in crate::workspace) fn environment_table<T: 'static>(
    table_id: &'static str,
    cx: &Context<T>,
    value_label: &'static str,
    actions: impl IntoElement,
    status: Option<Stateful<Div>>,
    rows: impl IntoIterator<Item = Div>,
) -> Div {
    div()
        .flex()
        .flex_col()
        .px_3()
        .child(
            card_row(false).child(environment_row(
                div()
                    .relative()
                    .w_full()
                    .child(div().truncate().child(super::translate("Name")))
                    .child(
                        crate::workspace::table::header_divider()
                            .absolute()
                            .right(px(-4.))
                            .top(px(2.)),
                    ),
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .child(div().flex_none().child(super::translate(value_label)))
                    .children(status.map(|status| status.min_w_0().truncate())),
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(actions)
                    .child(crate::workspace::table::padding_button(table_id, cx)),
            )),
        )
        .children(rows.into_iter().map(|row| {
            card_row(true)
                .py(crate::workspace::table::row_size(cx, 5., 1.))
                .child(row)
        }))
}

pub(in crate::workspace) enum EnvironmentAction {
    Edit,
    Save,
    Remove,
}

pub(in crate::workspace) fn environment_icon(
    id: SharedString,
    action: EnvironmentAction,
    enabled: bool,
) -> Stateful<Div> {
    let (icon, label, tint) = match action {
        EnvironmentAction::Edit => ("rename", "Edit", "window.text"),
        EnvironmentAction::Save => ("save", "Save Variable", "window.text"),
        EnvironmentAction::Remove => ("delete", "Remove", "window.danger"),
    };
    crate::workspace::editor::button(id, "", enabled)
        .aria_label(super::translate(label))
        .w(px(28.))
        .px_0()
        .child(crate::icons::glyph(icon, color(tint).into()).size(px(13.)))
}

pub(in crate::workspace) fn environment_cell(content: impl IntoElement) -> Div {
    div()
        .min_w_0()
        .w_full()
        .opacity(0.75)
        .h(px(29.))
        .flex()
        .items_center()
        .rounded(px(5.))
        .border_1()
        .border_color(color("controls.insetBorder"))
        .bg(color("controls.insetInput"))
        .px_2()
        .child(div().min_w_0().truncate().child(content))
}

pub(in crate::workspace) fn empty_environment_row<T: 'static>(
    edit_id: &'static str,
    enabled: bool,
    cx: &Context<T>,
    edit: impl Fn(&mut T, &mut Window, &mut Context<T>) + Clone + 'static,
) -> Div {
    environment_row(
        environment_cell(""),
        environment_cell(""),
        action(
            environment_icon(edit_id.into(), EnvironmentAction::Edit, enabled),
            edit_id,
            enabled,
            cx,
            edit,
        ),
    )
}

pub(in crate::workspace) fn environment_value(id: String, value: String) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Label)
        .a11y_synthetic_children(|tree| tree.parent_node().set_hidden())
        .truncate()
        .child(value)
}

pub(in crate::workspace) const WINDOW_DIMENSION_BOUNDS: (u32, u32) = (1, 65_536);

pub(in crate::workspace) struct NumberStepper<'a> {
    pub id: &'static str,
    pub label: &'static str,
    pub value: &'a str,
    pub fallback: &'a str,
    pub bounds: (u32, u32),
    pub step: u32,
    pub editable: bool,
}

impl NumberStepper<'_> {
    pub(in crate::workspace) fn render<T: 'static>(
        self,
        field: impl IntoElement,
        cx: &Context<T>,
        set: impl Fn(&mut T, u32, &mut Context<T>) + Clone + 'static,
    ) -> Div {
        let (minimum, maximum) = self.bounds;
        let parse = |text: &str| {
            text.trim()
                .parse::<u32>()
                .ok()
                .filter(|value| (minimum..=maximum).contains(value))
        };
        let typed = parse(self.value);
        let value = typed.or_else(|| parse(self.fallback)).unwrap_or(minimum);
        let button = |direction, symbol, next: u32| {
            let id = format!("{}/{direction}", self.id);
            let enabled = self.editable && typed != Some(next);
            let label = format!(
                "{} {}",
                super::translate(direction),
                super::translate(self.label)
            );
            let control = crate::workspace::editor::button(id.clone(), symbol, enabled)
                .aria_label(label)
                .w(px(29.))
                .px_0();
            let set = set.clone();
            action(control, id, enabled, cx, move |this, _, cx| {
                set(this, next, cx)
            })
        };
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .w(px(168.))
            .max_w(gpui::relative(0.60))
            .child(button(
                "Decrease",
                "−",
                value.saturating_sub(self.step).max(minimum),
            ))
            .child(div().flex_1().min_w_0().child(field))
            .child(button(
                "Increase",
                "+",
                value.saturating_add(self.step).min(maximum),
            ))
    }
}

pub(in crate::workspace) fn dropdown_action<T: 'static>(
    control: Stateful<Div>,
    id: impl Into<SharedString>,
    enabled: bool,
    open: bool,
    cx: &Context<T>,
    activate: impl Fn(&mut T, &mut Window, &mut Context<T>) + Clone + 'static,
) -> Stateful<Div> {
    let keyboard = activate.clone();
    action(
        control.when(enabled, |control| {
            control
                .focusable()
                .tab_stop(true)
                .cursor_pointer()
                .focus_visible(|control| control.bg(color("controls.controlHover")))
                .on_key_down(
                    cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                        if !open
                            && matches!(event.keystroke.key.as_str(), "enter" | "return" | "space")
                            && !event.keystroke.modifiers.modified()
                        {
                            if !event.is_held {
                                keyboard(this, window, cx);
                            }
                            cx.stop_propagation();
                        }
                    }),
                )
        }),
        id,
        enabled,
        cx,
        activate,
    )
}

pub(in crate::workspace) fn options(
    title: impl Into<SharedString>,
    bounds: Bounds<Pixels>,
    min: Size<Pixels>,
) -> WindowOptions {
    WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(title.into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(20.), px(19.))),
        }),
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(min),
        is_minimizable: false,
        app_owns_titlebar_drag: true,
        ..Default::default()
    }
}

pub(in crate::workspace) fn settings_options(
    title: impl Into<SharedString>,
    bounds: Bounds<Pixels>,
    min: Size<Pixels>,
) -> WindowOptions {
    positioned_settings_options(
        title.into(),
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(min),
            ..Default::default()
        },
    )
}

pub(in crate::workspace) fn standard_settings_options(
    title: impl Into<SharedString>,
    opening_height: Pixels,
    minimum_height: Pixels,
    cx: &gpui::App,
) -> WindowOptions {
    positioned_settings_options(
        title.into(),
        crate::macos::settings_window_options(opening_height, minimum_height, cx),
    )
}

fn positioned_settings_options(title: SharedString, size_options: WindowOptions) -> WindowOptions {
    WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(title),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        is_minimizable: true,
        app_owns_titlebar_drag: true,
        ..size_options
    }
}

pub(in crate::workspace) fn root(focus: &FocusHandle) -> Div {
    div()
        .size_full()
        .track_focus(focus)
        .key_context("AuxiliaryWindow")
        .flex()
        .bg(color("window.settingsBackground"))
        .text_color(color("window.text"))
        .text_size(px(13.))
        .when_some(theme::font_family(), |view, family| {
            view.font_family(family)
        })
}

pub(in crate::workspace) fn shortcuts<V: 'static>(
    root: Div,
    cx: &Context<V>,
    search: Entity<TextInput>,
    navigate: fn(&mut V, bool, &mut Window, &mut Context<V>),
) -> Div {
    root.on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
        if event.keystroke.modifiers.platform {
            match event.keystroke.key.as_str() {
                "f" => window.focus(&search.read(cx).focus_handle(), cx),
                "[" => navigate(view, false, window, cx),
                "]" => navigate(view, true, window, cx),
                _ => return,
            }
            cx.stop_propagation();
        }
    }))
}

pub(in crate::workspace) fn navigation(
    id: impl Into<ElementId>,
    scroll: &ScrollHandle,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(scroll)
        .p_2()
}

pub(in crate::workspace) fn sidebar(
    search: Entity<TextInput>,
    scroll: &ScrollHandle,
    navigation: impl IntoElement,
) -> Div {
    sidebar_content(
        theme::settings_sidebar(),
        color("controls.search"),
        search,
        scroll,
        navigation,
    )
}

pub(super) fn preferences_sidebar(
    search: Entity<TextInput>,
    scroll: &ScrollHandle,
    navigation: impl IntoElement,
) -> Div {
    sidebar_content(
        theme::settings_sidebar()
            .bg(preset_color("settings.sidebar", "sidebar.background"))
            .border_color(preset_color("settings.sidebarBorder", "sidebar.border")),
        preset_color("settings.search", "controls.search"),
        search,
        scroll,
        navigation,
    )
}

fn sidebar_content(
    panel: Div,
    search_fill: gpui::Rgba,
    search: Entity<TextInput>,
    scroll: &ScrollHandle,
    navigation: impl IntoElement,
) -> Div {
    panel
        .child(
            div()
                .h(px(50.))
                .flex_none()
                .on_mouse_down(MouseButton::Left, |_, w, _| w.start_window_move()),
        )
        .child(search_field(search).mx(px(10.)).bg(search_fill))
        .child(scrollbar::with_scrollbar(
            "preferences-navigation-scrollbar",
            scroll,
            navigation,
        ))
}

const NAV_ROW_HEIGHT: f32 = 32.;

pub(in crate::workspace) fn row(
    id: impl Into<ElementId>,
    label: SharedString,
    subtitle: Option<SharedString>,
    icon: impl IntoElement,
    active: bool,
) -> Stateful<Div> {
    nav_row(
        id,
        label,
        subtitle,
        icon,
        active,
        color(if active {
            "sidebar.text"
        } else {
            "sidebar.mutedText"
        }),
        color("sidebar.selection"),
    )
    .focusable()
    .tab_stop(true)
    .focus_visible(|row| row.border_color(color("controls.focus")))
}

pub(super) fn preferences_row(
    id: impl Into<ElementId>,
    label: SharedString,
    icon: &'static str,
    active: bool,
) -> Stateful<Div> {
    nav_row(
        id,
        label,
        None,
        settings_icon(icon),
        active,
        if active {
            preset_color("settings.navText", "sidebar.text")
        } else {
            preset_color("settings.inactiveNavText", "sidebar.mutedText")
        },
        preset_color("settings.selectedNav", "sidebar.selection"),
    )
}

fn nav_row(
    id: impl Into<ElementId>,
    label: SharedString,
    subtitle: Option<SharedString>,
    icon: impl IntoElement,
    active: bool,
    text: gpui::Rgba,
    selected_fill: gpui::Rgba,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .aria_selected(active)
        .cursor_pointer()
        .text_color(text)
        .border_1()
        .border_color(gpui::transparent_black())
        .h(px(NAV_ROW_HEIGHT))
        .px_2()
        .rounded(px(theme::number("sidebar.rowRadius")))
        .flex()
        .items_center()
        .gap_2()
        .when(active, |d| {
            d.bg(selected_fill).font_weight(FontWeight::SEMIBOLD)
        })
        .child(icon)
        .map(|row| match subtitle {
            Some(subtitle) => row.aria_description(subtitle.clone()).child(
                div()
                    .flex()
                    .flex_col()
                    .line_height(px(16.))
                    .child(label)
                    .child(
                        div()
                            .text_size(px(10.))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(color("window.mutedText"))
                            .child(subtitle),
                    ),
            ),
            None => row.child(label),
        })
}

pub(in crate::workspace) fn header(
    title: impl Into<SharedString>,
    history: impl IntoElement,
) -> Div {
    div()
        .h(px(42.))
        .flex_none()
        .px_4()
        .flex()
        .items_center()
        .gap_3()
        .child(history)
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::BOLD)
                .text_size(px(15.))
                .child(title.into()),
        )
        .child(
            div()
                .flex_1()
                .h_full()
                .on_mouse_down(MouseButton::Left, |_, w, _| w.start_window_move()),
        )
}

pub(in crate::workspace) fn page(header: impl IntoElement, body: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .h_full()
        .overflow_hidden()
        .child(header)
        .child(body)
}

pub(in crate::workspace) fn with_header_fade(body: impl IntoElement, background: Rgba) -> Div {
    div()
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .child(body)
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let blur = px(8.);
                    let margin = blur * 3.;
                    let edge = Bounds::new(
                        bounds.origin - point(margin, margin),
                        size(bounds.size.width + margin * 2., margin),
                    );
                    let seam = Bounds::new(bounds.origin, size(bounds.size.width, px(14.)));
                    let shadow =
                        BoxShadow::new(px(0.), px(0.), background.into()).blur_radius(blur);
                    window.with_content_mask(Some(ContentMask { bounds }), |window| {
                        window.paint_drop_shadows(edge, Default::default(), &[shadow]);
                        window.paint_quad(fill(
                            seam,
                            linear_gradient(
                                180.,
                                linear_color_stop(background, 0.),
                                linear_color_stop(background.opacity(0.), 1.),
                            ),
                        ));
                    });
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(28.)),
        )
}

pub(in crate::workspace) fn card() -> Div {
    div().rounded(px(10.)).bg(color("controls.card")).px_3()
}

pub(in crate::workspace) fn search_field(input: Entity<TextInput>) -> Div {
    div()
        .h(px(28.))
        .flex_none()
        .px(px(10.))
        .rounded_full()
        .bg(preset_color("settings.search", "controls.search"))
        .flex()
        .items_center()
        .gap_2()
        .child(palette::search_icon())
        .child(input)
}

pub(in crate::workspace) fn preferences_card() -> Div {
    card().bg(preset_color("settings.card", "controls.card"))
}

pub(super) const PICKER_HEADING_HEIGHT: f32 = 23.;
pub(super) const PICKER_PREVIEW_HEIGHT: f32 = 76.;
pub(super) const PICKER_FIRST_ITEM: usize = 1;

pub(super) fn picker_panel(
    scroll: &ScrollHandle,
    track_id: &'static str,
    region: Stateful<Div>,
    cards: impl IntoIterator<Item = Stateful<Div>>,
) -> Div {
    let inset = || div().w(px(2.)).flex_none();
    let row = region
        .w_full()
        .min_w_0()
        .flex()
        .items_start()
        .gap_2()
        .pt_2()
        .pb(px(6.))
        .child(inset())
        .children(cards)
        .child(inset());
    preferences_card()
        .px_0()
        .min_w_0()
        .overflow_hidden()
        .child(scrollbar::horizontal_viewport(scroll, row))
        .child(
            div()
                .px_1()
                .pb_2()
                .child(scrollbar::horizontal_track(track_id, scroll)),
        )
}

pub(super) fn picker_heading(label: SharedString) -> Div {
    div()
        .h(px(PICKER_HEADING_HEIGHT))
        .pl_1()
        .text_size(px(12.))
        .text_color(color("controls.secondary"))
        .child(label)
}

pub(super) fn picker_preview(width: f32, ring: Rgba) -> Div {
    div()
        .relative()
        .w(px(width))
        .h(px(PICKER_PREVIEW_HEIGHT))
        .p(px(2.))
        .rounded(px(18.))
        .border_2()
        .border_color(ring)
}

pub(super) fn picker_divider() -> Div {
    div()
        .absolute()
        .left(px(-10.))
        .top(px(14.))
        .h(px(48.))
        .w(px(1.))
        .bg(color("window.text").opacity(0.26))
}

pub(super) fn picker_caption(label: impl Into<SharedString>, selected: bool) -> Div {
    div()
        .truncate()
        .px_1()
        .text_center()
        .text_size(px(11.))
        .text_color(color(if selected {
            "window.text"
        } else {
            "controls.secondary"
        }))
        .when(selected, |caption| {
            caption.font_weight(FontWeight::SEMIBOLD)
        })
        .child(label.into())
}

pub(in crate::workspace) fn card_row(divided: bool) -> Div {
    div().py(px(5.)).when(divided, |row| {
        row.border_t_1().border_color(color("controls.divider"))
    })
}

pub(super) const FOLDER_ROW_HEIGHT: f32 = 30.;

pub(in crate::workspace) fn folder_path(
    id: impl Into<SharedString>,
    displayed: &str,
    name: &str,
) -> Stateful<Div> {
    let id = id.into();
    hint_below(
        div()
            .id(id.clone())
            .accessibility_id(id)
            .role(Role::Group)
            .aria_label(name.to_owned())
            .aria_description(displayed.to_owned())
            .flex()
            .flex_1()
            .min_w_0()
            .h(px(FOLDER_ROW_HEIGHT))
            .px_2()
            .items_center()
            .gap_2()
            .rounded(px(6.))
            .border_1()
            .border_color(color("controls.insetBorder"))
            .bg(color("controls.insetInput"))
            .child(
                glyph("folder", color("window.mutedText").into())
                    .size(px(16.))
                    .flex_none(),
            )
            .child(div().min_w_0().truncate().child(name.to_owned())),
        displayed.to_owned().into(),
    )
}

pub(in crate::workspace) fn setting_row() -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .min_h(px(35.))
        .gap_3()
}

pub(in crate::workspace) fn toggle(
    key: &'static str,
    label: SharedString,
    on: bool,
) -> Stateful<Div> {
    launcher_toggle(key, label, on, true)
}

pub(in crate::workspace) fn launcher_toggle(
    key: impl Into<gpui::ElementId>,
    label: SharedString,
    on: bool,
    enabled: bool,
) -> Stateful<Div> {
    switch(
        key,
        label,
        on,
        enabled,
        color("controls.switchActive"),
        color("controls.activeSwitchKnob"),
    )
}

pub(super) fn preferences_toggle(
    key: &'static str,
    label: SharedString,
    on: bool,
) -> Stateful<Div> {
    switch(
        key,
        label,
        on,
        true,
        preset_color("settings.switchActive", "controls.switchActive"),
        preset_color("settings.activeSwitchKnob", "controls.activeSwitchKnob"),
    )
}

fn switch(
    key: impl Into<gpui::ElementId>,
    label: SharedString,
    on: bool,
    enabled: bool,
    active_track: gpui::Rgba,
    active_knob: gpui::Rgba,
) -> Stateful<Div> {
    div()
        .id(key)
        .role(Role::Switch)
        .aria_label(label)
        .aria_toggled(if on {
            gpui::Toggled::True
        } else {
            gpui::Toggled::False
        })
        .when(enabled, |control| {
            control.focusable().tab_stop(true).cursor_pointer()
        })
        .when(!enabled, |control| {
            control.opacity(crate::workspace::theme::DISABLED_OPACITY)
        })
        .flex_none()
        .flex()
        .items_center()
        .w(px(35.))
        .h(px(18.))
        .px(px(2.))
        .rounded_full()
        .focus_visible(|s| {
            s.border_1()
                .border_color(color("controls.focus"))
                .px(px(1.))
        })
        .bg(if on {
            active_track
        } else {
            color("controls.switchTrack")
        })
        .when(on, |d| d.justify_end())
        .child(div().size(px(14.)).rounded_full().bg(if on {
            active_knob
        } else {
            color("controls.switchKnob")
        }))
}
