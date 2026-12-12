use image::{Frame, Rgba, RgbaImage};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{
    App, Div, ImageId, ImageSource, IntoElement, RenderImage, SharedString, Window, div, img,
    prelude::*, px, rgba,
};

use super::Tab;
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

fn rear_layer(source: ImageSource, depth: usize) -> Div {
    let d = depth as f32;
    let side = SIDE as f32 - SHRINK * d;
    let scale = side / SIDE as f32;
    div()
        .absolute()
        .left(px(STEP * d))
        .top(px(2. + SHRINK * d / 2.))
        .size(px(side))
        .child(card(source, scale))
        .child(
            div()
                .absolute()
                .inset(px(scale))
                .rounded(px(4. * scale))
                .bg(rgba(if depth == 1 { 0x0000002b } else { 0x00000055 })),
        )
}

// GPUI's bitmap element only supports axis-aligned drawing. Rasterize the
// focused card once per image and display scale, leaving the source untouched.
fn tilted(source: &RenderImage, face: bool, scale: u32) -> Arc<RenderImage> {
    let size = source.size(0);
    let (width, height) = (usize::from(size.width), usize::from(size.height));
    let bytes = source.as_bytes(0).expect("decoded tab artwork");
    let (sin, cos) = 7_f32.to_radians().sin_cos();
    let half = SIDE as f32 / 2.;
    let extent = if face { half - 1. } else { half };
    let side = SIDE * scale;
    // Inverse-map subpixels and average in premultiplied alpha. This keeps
    // the pixel-art edges sharp without dark fringes on the transparent rim.
    const SAMPLES: u32 = 4;
    let coord = |p, i| (p as f32 + (i as f32 + 0.5) / SAMPLES as f32) / scale as f32 - half;
    let image = RgbaImage::from_fn(side, side, |x, y| {
        let mut sum = [0_u32; 4];
        for j in 0..SAMPLES {
            for i in 0..SAMPLES {
                let (x, y) = (coord(x, i), coord(y, j));
                let (u, v) = (cos * x - sin * y, sin * x + cos * y);
                if u.abs() >= extent || v.abs() >= extent {
                    continue;
                }
                if face {
                    let dx = (u.abs() - (extent - 4.)).max(0.);
                    let dy = (v.abs() - (extent - 4.)).max(0.);
                    if dx * dx + dy * dy > 16. {
                        continue;
                    }
                }
                let col = (((u / extent + 1.) * 0.5 * width as f32) as usize).min(width - 1);
                let row = (((v / extent + 1.) * 0.5 * height as f32) as usize).min(height - 1);
                let offset = 4 * (row * width + col);
                let alpha = u32::from(bytes[offset + 3]);
                for c in 0..3 {
                    sum[c] += u32::from(bytes[offset + c]) * alpha;
                }
                sum[3] += alpha;
            }
        }
        let alpha = sum[3].max(1);
        let channel = |c: usize| ((sum[c] + alpha / 2) / alpha) as u8;
        Rgba([
            channel(0),
            channel(1),
            channel(2),
            (sum[3] / (SAMPLES * SAMPLES)) as u8,
        ])
    });
    Arc::new(RenderImage::new([Frame::new(image)]))
}

fn artwork(source: &ImageSource, window: &mut Window, cx: &mut App) -> Option<Arc<RenderImage>> {
    match source {
        ImageSource::Image(image) => image.clone().use_render_image(window, cx),
        ImageSource::Render(image) => Some(image.clone()),
        ImageSource::Resource(resource) => window
            .use_asset::<gpui::ImgResourceLoader>(resource, cx)?
            .ok(),
        ImageSource::Custom(load) => load(window, cx)?.ok(),
    }
}

struct Front {
    pane: Tab,
    key: (ImageId, u32),
    image: Arc<RenderImage>,
    outgoing: Option<(Arc<RenderImage>, Instant)>,
}

impl Front {
    fn update(
        &mut self,
        pane: &Tab,
        key: (ImageId, u32),
        render: impl FnOnce() -> Arc<RenderImage>,
        now: Instant,
        animate: bool,
    ) -> Option<(Arc<RenderImage>, f32)> {
        if self.key == key && self.pane != *pane {
            self.outgoing = None;
        } else if self.key != key {
            let next = render();
            // Two independent accounts can supply the same face, even though
            // GPUI assigned their images different IDs.
            self.outgoing =
                (animate && self.pane != *pane && self.image.as_bytes(0) != next.as_bytes(0))
                    .then(|| (self.image.clone(), now));
            self.key = key;
            self.image = next;
        }
        if self.pane != *pane {
            self.pane = pane.clone();
        }
        let (previous, start) = self.outgoing.as_ref()?;
        let elapsed = now.duration_since(*start);
        if !animate || elapsed >= FADE {
            self.outgoing = None;
            return None;
        }
        let t = elapsed.as_secs_f32() / FADE.as_secs_f32();
        Some((previous.clone(), t * t * (3. - 2. * t)))
    }
}

impl TabLabel {
    fn front_layer(&self, window: &mut Window, cx: &mut App) -> Div {
        let layer = div().absolute().top(px(2.)).size(px(SIDE as f32));
        if self.behind.is_empty() {
            return layer.child(card(self.front.clone(), 1.));
        }
        let Some(source) = artwork(&self.front, window, cx)
            .filter(|s| s.frame_count() == 1 && s.size(0).width.0 > 0 && s.size(0).height.0 > 0)
        else {
            return layer.child(card(self.front.clone(), 1.));
        };
        let scale = window.scale_factor().ceil().clamp(1., 3.) as u32;
        let key = (source.id, scale);
        let render = || tilted(&source, matches!(self.front, ImageSource::Render(_)), scale);
        let animate = !cx.reduce_motion();
        window.with_global_id("stack-front".into(), |id, window| {
            window.with_element_state(id, |state: Option<Front>, window| {
                let mut front = state.unwrap_or_else(|| Front {
                    pane: self.pane.clone(),
                    key,
                    image: render(),
                    outgoing: None,
                });
                let fade = front.update(&self.pane, key, render, Instant::now(), animate);
                let icon = |image: Arc<RenderImage>| {
                    div().absolute().size_full().child(img(image).size_full())
                };
                let current = icon(front.image.clone());
                let layer = if let Some((previous, opacity)) = fade {
                    window.request_animation_frame();
                    layer
                        .child(icon(previous).opacity(1. - opacity))
                        .child(current.opacity(opacity))
                } else {
                    layer.child(current)
                };
                (layer, front)
            })
        })
    }
}

impl RenderOnce for TabLabel {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let front = self.front_layer(window, cx);
        let stack = div()
            .relative()
            .w(px(SIDE as f32 + (STEP - SHRINK) * self.behind.len() as f32))
            .h(px(22.))
            .flex_none()
            .children(
                self.behind
                    .into_iter()
                    .enumerate()
                    .rev()
                    .map(|(index, icon)| rear_layer(icon, index + 1)),
            )
            .child(front);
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

    fn icon(value: u8) -> Arc<RenderImage> {
        Arc::new(RenderImage::new([Frame::new(RgbaImage::from_pixel(
            32,
            32,
            Rgba([value, 0, 0, 255]),
        ))]))
    }

    fn initial() -> Front {
        let image = icon(10);
        Front {
            pane: Tab::Library(0),
            key: (image.id, 1),
            image,
            outgoing: None,
        }
    }

    #[test]
    fn equal_icons_skip_the_fade_even_with_separate_decodes() {
        let mut front = initial();
        let now = Instant::now();
        assert!(
            front
                .update(&Tab::Library(1), front.key, || unreachable!(), now, true)
                .is_none()
        );
        let duplicate = icon(10);
        let game = Tab::Game("demo".into());
        assert!(
            front
                .update(&game, (duplicate.id, 1), || duplicate, now, true)
                .is_none()
        );
        assert_eq!(front.pane, game);
        assert!(front.outgoing.is_none());
    }

    #[test]
    fn pane_fade_survives_repaints_and_respects_reduced_motion() {
        let mut front = initial();
        let game = Tab::Game("demo".into());
        let next = icon(20);
        let key = (next.id, 1);
        let start = Instant::now();
        assert_eq!(
            front.update(&game, key, || next, start, true).unwrap().1,
            0.
        );
        assert_eq!(
            front
                .update(&game, key, || unreachable!(), start + FADE / 2, true)
                .unwrap()
                .1,
            0.5
        );
        assert!(
            front
                .update(&game, key, || unreachable!(), start + FADE, true)
                .is_none()
        );
        let other = icon(30);
        assert!(
            front
                .update(
                    &Tab::Library(2),
                    (other.id, 1),
                    || other,
                    start + FADE * 2,
                    false
                )
                .is_none()
        );
    }

    #[test]
    fn tilted_face_keeps_clear_corners_and_a_rising_top_edge() {
        let face = tilted(&icon(255), true, 2);
        let alpha = |x: usize, y: usize| face.as_bytes(0).unwrap()[4 * (y * 36 + x) + 3];
        assert_eq!(alpha(0, 0), 0);
        assert_eq!(alpha(18, 18), 255);
        assert!(alpha(24, 2) > alpha(11, 2));
    }
}
