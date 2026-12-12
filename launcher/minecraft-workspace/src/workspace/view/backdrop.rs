use super::{Workspace, theme};
use crate::workspace::panes::GAME_RADIUS;
use gpui::{Bounds, IntoElement, PathBuilder, canvas, fill, point, prelude::*, px};

// Edges in points relative to the launcher row below the tab bar.
type Rect = [f32; 4];

impl Workspace {
    pub(super) fn game_openings(&self) -> Vec<Rect> {
        if self.presented_backdrops.is_empty() {
            return Vec::new();
        }
        let [w, h] = self.pane_size;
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

// Paint disjoint strips so the gutters, margins and sidebar keep their normal
// color even with translucent themes. Do not paint over the native game windows.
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
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            for [x, y, r, b] in strips(
                bounds.size.width.into(),
                bounds.size.height.into(),
                &openings,
            ) {
                let rect = Bounds::from_corners(
                    bounds.origin + point(px(x), px(y)),
                    bounds.origin + point(px(r), px(b)),
                );
                window.paint_quad(fill(rect, color));
            }
            // The native window has four rounded corners. Continue the header
            // around its top corners and the launcher background around its base.
            for &[left, top, right, bottom] in &openings {
                let r = GAME_RADIUS
                    .min((right - left) / 2.)
                    .min((bottom - top) / 2.);
                if r <= 0. {
                    continue;
                }
                for (y, sy, fill) in [
                    (top, 1., theme::color("sidebar.background").alpha(1.)),
                    (bottom, -1., color),
                ] {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_chrome_pixel_is_painted_once_and_games_stay_clear() {
        let openings = [[2., 3., 10., 12.], [13., 3., 21., 6.], [13., 9., 21., 12.]];
        let regions = strips(28., 14., &openings);
        for y in 0..14 {
            for x in 0..28 {
                let contains = |r: &Rect| {
                    (r[0]..r[2]).contains(&(x as f32)) && (r[1]..r[3]).contains(&(y as f32))
                };
                assert_eq!(
                    regions.iter().filter(|r| contains(r)).count(),
                    usize::from(!openings.iter().any(contains))
                );
            }
        }
    }
}
