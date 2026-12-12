use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    Anchor, AnyView, App, Bounds, Context, Div, Empty, Pixels, Point, SharedString, Subscription,
    WeakEntity, Window, anchored, deferred, div, point, prelude::*, px,
};

use super::{Workspace, color, tab_motion::PILL_HEIGHT, theme};
use crate::workspace::theme::role_color;

const FADE: Duration = Duration::from_millis(110);

pub(in crate::workspace) struct Tooltip {
    content: Content,
    opened: Instant,
    closing: Option<Instant>,
    _lifetime: Subscription,
}

enum Content {
    Control(&'static str, Bounds<Pixels>),
    Instance(InstanceTooltip, Point<Pixels>),
}

pub(super) fn tab_tooltip(
    label: &'static str,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    cx: &Context<Workspace>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + use<> {
    control_tooltip(label, bounds, PILL_HEIGHT, cx)
}

pub(in crate::workspace) fn control_tooltip(
    label: &'static str,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    row_height: f32,
    cx: &Context<Workspace>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + use<> {
    let owner = cx.weak_entity();
    move |_, cx| {
        let mut anchor = bounds.get();
        anchor.origin.y = anchor.center().y - px(row_height / 2.);
        anchor.size.height = px(row_height);
        show(&owner, Content::Control(label, anchor), cx)
    }
}

pub(super) fn instance_tooltip(
    name: SharedString,
    details: String,
    id: String,
    cx: &Context<Workspace>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + use<> {
    let owner = cx.weak_entity();
    move |window, cx| {
        let play_time = owner
            .read_with(cx, |workspace, _| {
                let seconds = workspace
                    .instances
                    .iter()
                    .find(|item| item.id == id && item.show_time)?
                    .play_time;
                (seconds > 0).then(|| crate::client::format_duration(seconds, false))
            })
            .ok()
            .flatten();
        let info = InstanceTooltip {
            name: name.clone(),
            details: details.clone(),
            play_time,
        };
        show(&owner, Content::Instance(info, window.mouse_position()), cx)
    }
}

// GPUI owns hover timing, scrolling, and cancellation. Its tooltip view lives
// for the hover, while the workspace keeps the bubble for its exit animation.
fn show(owner: &WeakEntity<Workspace>, content: Content, cx: &mut App) -> AnyView {
    let lifetime = cx.new(|_| Empty);
    let _ = owner.update(cx, |workspace, cx| {
        let tooltip = Tooltip {
            content,
            opened: Instant::now(),
            closing: None,
            _lifetime: cx.observe_release(&lifetime, |workspace, _, cx| {
                if let Some(tooltip) = &mut workspace.tooltip {
                    tooltip.closing = Some(Instant::now());
                    cx.notify();
                }
            }),
        };
        workspace.set_tooltip(Some(tooltip));
        cx.notify();
    });
    lifetime.into()
}

impl Workspace {
    pub(in crate::workspace) fn control_tooltip_open(&self) -> bool {
        self.tooltip
            .as_ref()
            .is_some_and(|tooltip| matches!(tooltip.content, Content::Control(..)))
    }

    pub(in crate::workspace) fn dismiss_control_tooltip(&mut self) {
        if self.control_tooltip_open() {
            self.set_tooltip(None);
        }
    }

    fn set_tooltip(&mut self, tooltip: Option<Tooltip>) {
        let overlay = self.game_overlay_open();
        self.tooltip = tooltip;
        if overlay != self.game_overlay_open() && !self.visible_games().is_empty() {
            self.publish_game_layout(false);
        }
    }

    pub(super) fn render_tooltip(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Deferred> {
        let tooltip = self.tooltip.as_ref()?;
        let now = Instant::now();
        let elapsed = tooltip
            .closing
            .unwrap_or(now)
            .duration_since(tooltip.opened)
            .min(FADE);
        let remaining = match tooltip.closing {
            Some(_) if cx.reduce_motion() => Duration::ZERO,
            Some(start) => elapsed.saturating_sub(now.duration_since(start)),
            None if cx.reduce_motion() => FADE,
            None => elapsed,
        };
        if cx.has_active_drag() || (tooltip.closing.is_some() && remaining.is_zero()) {
            self.set_tooltip(None);
            return None;
        }
        if remaining < FADE || tooltip.closing.is_some() {
            window.request_animation_frame();
        }
        let t = remaining.as_secs_f32() / FADE.as_secs_f32();
        let opacity = t * t * (3. - 2. * t);
        let (anchor, bubble) = match &tooltip.content {
            Content::Control(label, bounds) => (
                anchored()
                    .attach(*bounds, Anchor::BottomCenter)
                    .anchor(Anchor::TopCenter)
                    .offset(point(px(0.), px(4.))),
                div()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(color("window.border"))
                    .when(theme::shadows(), |bubble| bubble.shadow_md())
                    .bg(color("tabs.background"))
                    .text_color(color("tabs.inactiveText"))
                    .text_size(px(11.))
                    .child(*label),
            ),
            Content::Instance(info, pointer) => (
                anchored().position(*pointer).offset(point(px(1.), px(1.))),
                info.render(),
            ),
        };
        let bubble = bubble
            .relative()
            .top(px(-3.) * (1. - opacity))
            .opacity(opacity);
        Some(deferred(anchor.child(bubble)))
    }
}

struct InstanceTooltip {
    play_time: Option<String>,
    name: SharedString,
    details: String,
}

impl InstanceTooltip {
    fn render(&self) -> Div {
        div()
            .max_w(px(280.0))
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(color("window.border"))
            .bg(role_color("ToolTipBase").unwrap_or_else(|| color("window.surface")))
            .when(theme::shadows(), |bubble| bubble.shadow_md())
            .text_sm()
            .text_color(role_color("ToolTipText").unwrap_or_else(|| color("window.text")))
            .child(self.name.clone())
            .when(!self.details.is_empty(), |tooltip| {
                tooltip.child(
                    div()
                        .text_xs()
                        .text_color(
                            role_color("ToolTipText").unwrap_or_else(|| color("window.mutedText")),
                        )
                        .child(self.details.clone()),
                )
            })
            .when_some(self.play_time.as_ref(), |tooltip, duration| {
                tooltip.child(
                    div()
                        .text_xs()
                        .text_color(
                            role_color("ToolTipText").unwrap_or_else(|| color("window.mutedText")),
                        )
                        .child(format!("{duration} played")),
                )
            })
    }
}
