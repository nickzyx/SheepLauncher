use gpui::{Bounds, Pixels, Point, point, px};

use super::PILL_HEIGHT;

const REATTACH_MARGIN: Pixels = px(4.);
const LEFT_OVERPULL_LIMIT: Pixels = px(14.75);

pub(super) struct StripState {
    pub(super) scrollable: bool,
    pub(super) detached: bool,
}

pub(super) fn pull(
    strip: Bounds<Pixels>,
    scroll_x: Pixels,
    pointer: Point<Pixels>,
    grab: Point<Pixels>,
    width: Pixels,
    viewport_width: Pixels,
    state: StripState,
) -> (Point<Pixels>, bool) {
    let origin = pointer - grab;
    let height = px(PILL_HEIGHT);
    let pill_clearance = (strip.top() - (origin.y + height))
        .max(origin.y - strip.bottom())
        .max(strip.left() - (origin.x + width))
        .max(origin.x - strip.right());
    let pointer_clearance = (strip.left() - pointer.x).max(pointer.x - viewport_width);
    let detached = pill_clearance >= px(0.)
        || pointer_clearance > px(0.)
        || (state.detached && pill_clearance.max(pointer_clearance) > -REATTACH_MARGIN);

    let rest_y = strip.center().y - height * 0.5;
    let vertical_threshold = strip.bottom() - rest_y;
    // Ignore tiny vertical movements during horizontal reorders. Ease into
    // the normal pull curve without a jump as the pointer leaves the row.
    let dy = origin.y - rest_y;
    let blend = ((dy.abs() - px(2.)) / px(8.)).clamp(0., 1.);
    let y = rest_y + resisted(dy, vertical_threshold) * (blend * (2. - blend));

    let rest_right = (strip.right() - width).max(strip.left());
    let x = if origin.x < strip.left() {
        // A clipped tab can already extend past the strip edge at rest.
        let overpull = (strip.left() - (origin.x - scroll_x)).max(px(0.));
        strip.left() - resisted(overpull, vertical_threshold).min(LEFT_OVERPULL_LIMIT)
    } else if !state.scrollable && origin.x > rest_right {
        rest_right + resisted(origin.x - rest_right, width)
    } else {
        origin.x
    };

    (point(x, y), detached)
}

fn resisted(delta: Pixels, threshold: Pixels) -> Pixels {
    if threshold <= px(0.) {
        return px(0.);
    }
    let delta = delta.clamp(-threshold, threshold);
    delta * (0.56 / (1. + delta.abs() / (threshold * 3.)))
}
