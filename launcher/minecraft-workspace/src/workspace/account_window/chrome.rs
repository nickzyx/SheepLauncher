use std::{cell::Cell, rc::Rc};

use gpui::{
    Anchor, AnyView, App, Bounds, Context, Div, FontWeight, Pixels, Render, Role, SharedString,
    Stateful, Window, anchored, canvas, div, point, prelude::*, px,
};

use crate::{
    icons::glyph,
    workspace::{
        preferences::translate,
        theme::{color, shadows},
    },
};

struct Hint {
    label: SharedString,
    target: Option<Rc<Cell<Bounds<Pixels>>>>,
}

impl Render for Hint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let bubble = div()
            .max_w(px(380.))
            .px_2()
            .py_1()
            .rounded(px(6.))
            .when(shadows(), |hint| hint.shadow_md())
            .border_1()
            .border_color(color("window.border"))
            .bg(color("window.surface"))
            .text_size(px(11.))
            .text_color(color("controls.text"))
            .child(self.label.clone());
        match &self.target {
            Some(target) => anchored()
                .attach(target.get(), Anchor::BottomCenter)
                .anchor(Anchor::TopCenter)
                .offset(point(px(0.), px(5.)))
                .snap_to_window_with_margin(px(6.))
                .child(bubble)
                .into_any_element(),
            None => bubble.into_any_element(),
        }
    }
}

pub(super) fn hint(label: SharedString) -> impl Fn(&mut Window, &mut App) -> AnyView + use<> {
    move |_, app| {
        app.new(|_| Hint {
            label: label.clone(),
            target: None,
        })
        .into()
    }
}

pub(in crate::workspace) fn hint_below(
    control: Stateful<Div>,
    label: SharedString,
) -> Stateful<Div> {
    let bounds = Rc::new(Cell::new(Bounds::default()));
    let target = bounds.clone();
    control
        .relative()
        .child(
            canvas(move |bounds, _, _| target.set(bounds), |_, _, _, _| {})
                .absolute()
                .inset_0(),
        )
        .tooltip(move |_, app| {
            app.new(|_| Hint {
                label: label.clone(),
                target: Some(bounds.clone()),
            })
            .into()
        })
}

#[derive(Clone, Copy)]
pub(super) enum Symbol {
    Folder,
    Import,
    Download,
    Refresh,
    More,
}

pub(super) fn tool(
    id: &'static str,
    label: &'static str,
    symbol: Symbol,
    show_label: bool,
    enabled: bool,
) -> Stateful<Div> {
    let label = translate(label);
    let key = match symbol {
        Symbol::Folder => "folder",
        Symbol::Import => "import",
        Symbol::Download => "download",
        Symbol::Refresh => "refresh",
        Symbol::More => "more",
    };
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .flex_none()
        .h(px(34.))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(7.))
        .rounded(px(8.))
        .font_weight(FontWeight::MEDIUM)
        .text_size(px(13.))
        .when(
            !matches!(symbol, Symbol::Refresh | Symbol::More),
            |button| {
                button
                    .bg(color("controls.button"))
                    .border_1()
                    .border_color(color("window.border"))
            },
        )
        .when(enabled, |b| {
            b.cursor_pointer()
                .focusable()
                .tab_stop(true)
                .hover(|s| s.bg(color("controls.buttonHover")))
                .active(|s| s.bg(color("window.selection")))
                .focus_visible(|s| s.border_1().border_color(color("window.accent")))
        })
        .when(!enabled, |b| {
            b.opacity(crate::workspace::theme::DISABLED_OPACITY)
        })
        .child(glyph(key, color("controls.text").into()).size(px(18.)))
        .when(show_label, |b| b.px(px(11.)).child(label.clone()))
        .when(!show_label, |b| b.w(px(34.)).tooltip(hint(label)))
}
