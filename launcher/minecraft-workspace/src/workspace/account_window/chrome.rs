use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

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

const HINT_FADE: Duration = Duration::from_millis(110);

struct HintMotion {
    progress: f32,
    hovered: bool,
    updated: Instant,
}

impl HintMotion {
    fn opacity(&mut self, hovered: bool, window: &Window, cx: &App) -> f32 {
        let now = Instant::now();
        let step = now.duration_since(self.updated).as_secs_f32() / HINT_FADE.as_secs_f32();
        self.updated = now;
        if cx.reduce_motion() {
            self.progress = if hovered { 1. } else { 0. };
        } else {
            self.progress = if self.hovered {
                (self.progress + step).min(1.)
            } else {
                (self.progress - step).max(0.)
            };
            if (hovered && self.progress < 1.) || (!hovered && self.progress > 0.) {
                window.request_animation_frame();
            }
        }
        self.hovered = hovered;
        let t = self.progress;
        t * t * (3. - 2. * t)
    }
}

struct Hint {
    label: SharedString,
    target: Option<(Rc<Cell<Bounds<Pixels>>>, HintMotion)>,
}

impl Render for Hint {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
        match &mut self.target {
            Some((target, motion)) => {
                let bounds = target.get();
                let opacity = motion.opacity(bounds.contains(&window.mouse_position()), window, cx);
                anchored()
                    .attach(bounds, Anchor::BottomCenter)
                    .anchor(Anchor::TopCenter)
                    .offset(point(px(0.), px(5.)))
                    .snap_to_window_with_margin(px(6.))
                    .child(
                        bubble
                            .relative()
                            .top(px(-3.) * (1. - opacity))
                            .opacity(opacity),
                    )
                    .into_any_element()
            }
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
        .on_hover(|_, window, _| window.refresh())
        // Keep the view alive after pointer exit so it can finish fading out.
        .hoverable_tooltip(move |_, app| {
            app.new(|_| Hint {
                label: label.clone(),
                target: Some((
                    bounds.clone(),
                    HintMotion {
                        progress: 0.,
                        hovered: true,
                        updated: Instant::now(),
                    },
                )),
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
