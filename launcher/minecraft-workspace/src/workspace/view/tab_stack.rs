use std::time::{Duration, Instant};

use gpui::{
    App, BoxShadow, Div, ImageSource, IntoElement, SharedString, Window, div, img, prelude::*, px,
    rgba,
};

use super::{Tab, theme};
use crate::workspace::tab_icons::SIDE;

const STEP: f32 = 7.;
const SHRINK: f32 = 2.;
const FADE: Duration = Duration::from_millis(150);

#[derive(Clone, IntoElement)]
pub(super) struct TabLabel {
    pub(super) title: SharedString,
    pub(super) pane: Tab,
    pub(super) front: ImageSource,
    pub(super) behind: Vec<ImageSource>,
}

// Studio exports include one point of transparent padding on all four sides.
// The account face is raw pixel art, so give it that same inset at any scale.
pub(super) fn card(source: ImageSource, scale: f32) -> Div {
    let face = matches!(source, ImageSource::Render(_));
    let side = SIDE as f32 * scale;
    div().relative().flex_none().size(px(side)).child(
        img(source)
            .absolute()
            .size_full()
            .when(face, |face| {
                face.top(px(scale))
                    .left(px(scale))
                    .size(px(side - 2. * scale))
                    .rounded(px(4. * scale))
            })
            .with_fallback(|| img("instances/grass").size_full().into_any_element()),
    )
}

fn layer(source: ImageSource, depth: usize, stacked: bool) -> Div {
    let d = depth as f32;
    let side = SIDE as f32 - SHRINK * d;
    let scale = side / SIDE as f32;
    let frame = || div().absolute().inset(px(scale)).rounded(px(4. * scale));
    div()
        .absolute()
        .left(px(STEP * d))
        .top(px(2. + SHRINK * d / 2.))
        .size(px(side))
        .when(stacked && theme::shadows(), |layer| {
            layer.child(frame().shadow(vec![
                BoxShadow::new(px(1.), px(0.5), rgba(0x00000088).into()).blur_radius(px(2.)),
            ]))
        })
        .child(card(source, scale))
        .when(depth > 0, |layer| {
            layer.child(frame().bg(rgba(if depth == 1 { 0x0000002b } else { 0x00000055 })))
        })
}

struct Front {
    pane: Tab,
    image: ImageSource,
    outgoing: Option<(ImageSource, Instant)>,
}

impl Front {
    fn update(
        &mut self,
        label: &TabLabel,
        now: Instant,
        reduce_motion: bool,
    ) -> Option<(ImageSource, f32)> {
        if self.pane != label.pane {
            self.pane = label.pane.clone();
            self.outgoing = Some((self.image.clone(), now));
        }
        self.image = label.front.clone();
        let (previous, start) = self.outgoing.as_ref()?;
        let elapsed = now.duration_since(*start);
        if reduce_motion || elapsed >= FADE {
            self.outgoing = None;
            return None;
        }
        let t = elapsed.as_secs_f32() / FADE.as_secs_f32();
        Some((previous.clone(), t * t * (3. - 2. * t)))
    }
}

impl TabLabel {
    fn fade(&self, window: &mut Window, cx: &App) -> Option<(ImageSource, f32)> {
        if self.behind.is_empty() {
            return None;
        }
        // The parent tab's stable ID keeps this transition local to one stack.
        window.with_global_id("stack-front".into(), |id, window| {
            window.with_element_state(id, |state: Option<Front>, _| {
                let mut front = state.unwrap_or_else(|| Front {
                    pane: self.pane.clone(),
                    image: self.front.clone(),
                    outgoing: None,
                });
                let fade = front.update(self, Instant::now(), cx.reduce_motion());
                (fade, front)
            })
        })
    }
}

impl RenderOnce for TabLabel {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let stacked = !self.behind.is_empty();
        let fade = self.fade(window, cx);
        let mut stack = div()
            .relative()
            .w(px(SIDE as f32 + (STEP - SHRINK) * self.behind.len() as f32))
            .h(px(22.))
            .flex_none()
            .children(
                self.behind
                    .into_iter()
                    .enumerate()
                    .rev()
                    .map(|(index, icon)| layer(icon, index + 1, true)),
            );
        let front = layer(self.front, 0, stacked);
        stack = if let Some((previous, opacity)) = fade {
            window.request_animation_frame();
            stack
                .child(layer(previous, 0, false).opacity(1. - opacity))
                .child(front.opacity(opacity))
        } else {
            stack.child(front)
        };
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(6.))
            .child(stack)
            .child(div().flex_1().min_w_0().truncate().child(self.title))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pane_fade_survives_repaints_and_respects_reduced_motion() {
        let mut front = Front {
            pane: Tab::Library(0),
            image: "launcher".into(),
            outgoing: None,
        };
        let mut label = TabLabel {
            title: "1.8.9".into(),
            pane: Tab::Game("demo".into()),
            front: "skin".into(),
            behind: vec!["launcher".into()],
        };
        let start = Instant::now();
        assert_eq!(front.update(&label, start, false).unwrap().1, 0.);
        assert_eq!(
            front.update(&label, start + FADE / 2, false).unwrap().1,
            0.5
        );
        assert!(front.update(&label, start + FADE, false).is_none());
        assert!(front.update(&label, start + FADE * 2, false).is_none());
        label.pane = Tab::Library(0);
        assert!(front.update(&label, start + FADE * 3, true).is_none());
        assert!(front.outgoing.is_none());
    }
}
