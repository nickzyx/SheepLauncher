use std::sync::{Arc, OnceLock};

use gpui::{
    Bounds, Corners, IntoElement, PathBuilder, Pixels, Point, RenderImage, Window,
    WindowAppearance, canvas, point, prelude::*, px, rgb, size,
};
use image::{Frame, Pixel, Rgba, RgbaImage};

const MODEL_ASPECT: f32 = 2.0 / 3.0;

pub(super) fn background() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |bounds, (), window, _| {
            let light = matches!(
                window.appearance(),
                WindowAppearance::Light | WindowAppearance::VibrantLight
            );
            let model_height = bounds.size.height.min(bounds.size.width / MODEL_ASPECT);
            if model_height <= px(0.) {
                return;
            }
            let _ = window.paint_image(
                bounds,
                bounds,
                Corners::default(),
                atmosphere(light),
                0,
                false,
            );
            let feet = bounds.center() + point(px(0.), model_height * 0.47);
            let shadow_size = size(model_height * 0.61, model_height * 0.20);
            let shadow_bounds = Bounds::new(
                feet - point(shadow_size.width / 2., shadow_size.height / 2.),
                shadow_size,
            );
            let _ = window.paint_image(
                shadow_bounds,
                shadow_bounds,
                Corners::default(),
                shadow(),
                0,
                false,
            );
            paint_rotation_ring(window, feet, model_height, light);
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

pub(super) fn thumbnail_shadow() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |bounds, _, window, _| {
            let height = bounds.size.height.min(bounds.size.width / MODEL_ASPECT);
            let feet = bounds.center() + point(px(0.), height * 0.463);
            let shadow = shadow();
            let bounds = Bounds::centered_at(feet, size(height * 0.58, height * 0.12));
            let _ = window.paint_image(bounds, bounds, Corners::default(), shadow, 0, false);
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

fn atmosphere(light: bool) -> Arc<RenderImage> {
    static DARK: OnceLock<Arc<RenderImage>> = OnceLock::new();
    static LIGHT: OnceLock<Arc<RenderImage>> = OnceLock::new();
    let cache = if light { &LIGHT } else { &DARK };
    cache
        .get_or_init(|| {
            const WIDTH: u32 = 544;
            const HEIGHT: u32 = 480;
            let glow = if light {
                [147, 112, 200]
            } else {
                [106, 74, 146]
            };
            let points = if light {
                [95, 69, 123]
            } else {
                [154, 123, 188]
            };
            let grid = if light {
                [105, 76, 140]
            } else {
                [130, 101, 162]
            };
            let image = RgbaImage::from_fn(WIDTH, HEIGHT, |x, y| {
                let x = x as f32 - WIDTH as f32 / 2.;
                let y = y as f32;
                let glow_x = x / 187.;
                let glow_y = (y - 246.) / 190.;
                let radial = (-(glow_x * glow_x + glow_y * glow_y) * 1.2).exp();
                let mut pixel = layer(glow, radial * if light { 0.21 } else { 0.37 });

                let dot_x = lattice_distance(x, 35.);
                let dot_y = lattice_distance(y - 18., 34.);
                let dot_distance = (dot_x * dot_x + dot_y * dot_y).sqrt();
                let dot_fade = smooth(0., 34., y)
                    * (1. - smooth(306., 345., y))
                    * (1. - smooth(228., 270., x.abs()));
                pixel.blend(&layer(
                    points,
                    (1. - smooth(0.55, 1.65, dot_distance)) * dot_fade * 0.35,
                ));

                let depth = ((y - 315.) / 165.).clamp(0., 1.);
                let spacing = 18. * (1. + 0.32 * depth);
                let floor_y = y - 405.;
                let floor_x = x * 0.44;
                let line = lattice_distance(floor_y - floor_x, spacing)
                    .min(lattice_distance(floor_y + floor_x, spacing));
                let grid_fade = smooth(0., 0.28, depth)
                    * (1. - smooth(0.69, 1., depth))
                    * (1. - smooth(172., 278., x.abs()));
                pixel.blend(&layer(
                    grid,
                    (1. - smooth(0.05, 1.1, line)) * grid_fade * 0.18,
                ));
                pixel
            });
            Arc::new(RenderImage::new([Frame::new(image)]))
        })
        .clone()
}

fn shadow() -> Arc<RenderImage> {
    static SHADOW: OnceLock<Arc<RenderImage>> = OnceLock::new();
    SHADOW
        .get_or_init(|| {
            let image = RgbaImage::from_fn(224, 80, |x, y| {
                let x = (x as f32 - 111.5) / 111.5;
                let y = (y as f32 - 39.5) / 39.5;
                let distance = x * x + y * y;
                // A wide, soft edge helps the tightly cast shadow blend into the grid.
                let mut pixel = layer([25, 17, 35], (1. - smooth(0.23, 1., distance)) * 0.40);
                pixel.blend(&layer(
                    [10, 7, 14],
                    (1. - smooth(0.03, 0.71, distance)) * 0.77,
                ));
                pixel
            });
            Arc::new(RenderImage::new([Frame::new(image)]))
        })
        .clone()
}

fn paint_rotation_ring(window: &mut Window, center: Point<Pixels>, height: Pixels, light: bool) {
    let color = rgb(if light { 0x7755a9 } else { 0xcbb0fa });
    let radius_x = height * 0.246;
    let radius_y = height * 0.046;
    let at = |side: f32, t: f32| center + point(radius_x * (side * t.cos()), radius_y * t.sin());
    for side in [-1., 1.] {
        let mut arc = PathBuilder::stroke(px(1.1));
        arc.move_to(at(side, -0.58));
        for step in 1..=24 {
            arc.line_to(at(side, -0.58 + 1.69 * step as f32 / 24.));
        }
        if let Ok(path) = arc.build() {
            window.paint_path(path, color);
        }
        let base = at(side, 1.085);
        let tip = base + point(px(-side * 6.), px(0.8));
        let mut arrow = PathBuilder::fill();
        arrow.add_polygon(
            &[
                tip,
                base + point(px(side * 3.), px(-3.8)),
                base + point(px(side * 1.), px(0.)),
                base + point(px(side * 3.), px(3.8)),
            ],
            true,
        );
        if let Ok(path) = arrow.build() {
            window.paint_path(path, color);
        }
    }
}

fn lattice_distance(position: f32, spacing: f32) -> f32 {
    let index = position / spacing;
    (index - index.round()).abs() * spacing
}

fn smooth(start: f32, end: f32, value: f32) -> f32 {
    let t = ((value - start) / (end - start)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn layer([r, g, b]: [u8; 3], opacity: f32) -> Rgba<u8> {
    Rgba([b, g, r, (opacity * 255.).round() as u8]) // GPUI images use BGRA.
}
