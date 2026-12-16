use super::{Workspace, theme};
use crate::workspace::panes::{GAME_RADIUS, game_pane_background};
use gpui::{Bounds, IntoElement, PathBuilder, canvas, fill, point, prelude::*, px};

type Rect = [f32; 4];

impl Workspace {
    pub(super) fn game_openings(&self) -> Vec<Rect> {
        if self.presented_backdrops.is_empty() {
            return Vec::new();
        }
        let [w, h] = self.pane_size;
        if self.game_only.is_some() {
            return vec![[1., 0., 1. + w, h]];
        }
        self.visible_games()
            .into_iter()
            .filter(|(pid, _)| self.presented_backdrops.contains(pid))
            .map(|(_, [x, y, width, height])| {
                [
                    1. + (x * w).round(),
                    (y * h).round(),
                    1. + ((x + width) * w).round(),
                    ((y + height) * h).round(),
                ]
            })
            .collect()
    }
}

fn strips(width: f32, height: f32, openings: &[Rect]) -> Vec<Rect> {
    let mut regions = vec![[0., 0., width, height]];
    for &[left, top, right, bottom] in openings {
        let mut next = Vec::new();
        for [x, y, r, b] in regions {
            let (l, t, u, v) = (left.max(x), top.max(y), right.min(r), bottom.min(b));
            if l >= u || t >= v {
                next.push([x, y, r, b]);
                continue;
            }
            if y < t {
                next.push([x, y, r, t]);
            }
            if b > v {
                next.push([x, v, r, b]);
            }
            if x < l {
                next.push([x, t, l, v]);
            }
            if r > u {
                next.push([u, t, r, v]);
            }
        }
        regions = next;
    }
    regions
}

pub(super) fn chrome(openings: Vec<Rect>) -> impl IntoElement {
    let color = theme::launcher_color();
    let game_header = game_pane_background();
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            for [left, top, right, bottom] in strips(
                bounds.size.width.into(),
                bounds.size.height.into(),
                &openings,
            ) {
                let rect = Bounds::from_corners(
                    bounds.origin + point(px(left), px(top)),
                    bounds.origin + point(px(right), px(bottom)),
                );
                window.paint_quad(fill(rect, color));
            }
            for &[left, top, right, bottom] in &openings {
                let r = GAME_RADIUS
                    .min((right - left) / 2.)
                    .min((bottom - top) / 2.);
                if r <= 0. {
                    continue;
                }
                for (y, sy, fill) in [(top, 1., game_header), (bottom, -1., color)] {
                    let mut corners = PathBuilder::fill();
                    for (x, sx) in [(left, 1.), (right, -1.)] {
                        let at = |dx: f32, dy: f32| {
                            bounds.origin + point(px(x + sx * dx), px(y + sy * dy))
                        };
                        corners.move_to(at(0., 0.));
                        corners.line_to(at(0., r));
                        corners.arc_to(point(px(r), px(r)), px(0.), false, sx == sy, at(r, 0.));
                        corners.close();
                    }
                    if let Ok(path) = corners.build() {
                        window.paint_path(path, fill);
                    }
                }
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}
