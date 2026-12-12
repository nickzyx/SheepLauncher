use std::{
    collections::{HashMap, HashSet},
    panic::Location,
    time::{Duration, Instant},
};

use gpui::{
    App, Bounds, Context, Div, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId,
    ObjectFit, Pixels, Point, Render, ScrollHandle, SharedString, Task, WeakEntity, Window, div,
    img, point, prelude::*, px,
};

use super::{
    INSTANCE_PANEL_INSET, LIBRARY_MAX_WIDTH, Tab, Workspace, color, library_pane, number,
    pane_units,
    tab_motion::{PILL_HEIGHT, tab_pull},
    tab_pill, tab_title, theme,
};
use crate::{
    macos::{self, GamePreview},
    workspace::panes::{pane_frame, position},
};

const PREVIEW_BORDER: Pixels = px(4.);
const PREVIEW_WIDTH: Pixels = px(256.);
const GAME_REFRESH: Duration = Duration::from_millis(200);

const REVEAL_DURATION: Duration = Duration::from_millis(140);

struct Reveal {
    opening: bool,
    progress: Duration,
    last_frame: Instant,
}

impl Reveal {
    fn step(&mut self, opening: bool, now: Instant, reduce_motion: bool) -> f32 {
        // Reverse the same timeline in place, even mid-animation. Time spent
        // holding a stationary tab must not count towards the next transition.
        let elapsed = now.duration_since(self.last_frame);
        self.last_frame = now;
        if reduce_motion {
            self.progress = if opening {
                REVEAL_DURATION
            } else {
                Duration::ZERO
            };
        } else if self.opening == opening {
            self.progress = if opening {
                (self.progress + elapsed).min(REVEAL_DURATION)
            } else {
                self.progress.saturating_sub(elapsed)
            };
        }
        self.opening = opening;
        let t = self.progress.as_secs_f32() / REVEAL_DURATION.as_secs_f32();
        t * t * (3. - 2. * t)
    }
}

struct ReturnToSlot {
    from: Point<Pixels>,
    to: Point<Pixels>,
    expansion: f32,
}

pub(in crate::workspace) struct DraggedTabPill {
    title: SharedString,
    width: Pixels,
    cursor_offset: Point<Pixels>,
    grab: Point<Pixels>,
    strip: ScrollHandle,
    preview: TabPreview,
    reveal: Reveal,
    last_origin: Point<Pixels>,
    returning: Option<ReturnToSlot>,
    game_refresh: Option<Task<()>>,
}

impl DraggedTabPill {
    fn position_pill(&self, pill: Div, origin: Point<Pixels>, at: Point<Pixels>) -> Div {
        macos::clear_tab_preview();
        div().relative().w(self.width).h(px(PILL_HEIGHT)).child(
            pill.absolute()
                .left(at.x - origin.x)
                .top(at.y - origin.y)
                .w_full(),
        )
    }

    pub(super) fn new(
        title: SharedString,
        width: Pixels,
        cursor_offset: Point<Pixels>,
        grab: Point<Pixels>,
        strip: ScrollHandle,
        preview: TabPreview,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.on_release(|this, app| {
            macos::clear_tab_preview();
            this.preview.release_game_images(app);
        })
        .detach();
        Self {
            title,
            width,
            cursor_offset,
            grab,
            strip,
            preview,
            reveal: Reveal {
                opening: false,
                progress: Duration::ZERO,
                last_frame: Instant::now(),
            },
            last_origin: Point::default(),
            returning: None,
            game_refresh: None,
        }
    }
}

impl Render for DraggedTabPill {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pointer = window.mouse_position();
        let origin = if self.returning.is_some() {
            Point::default()
        } else {
            // GPUI snaps the drag root separately from the child offset.
            window.pixel_snap_point(pointer - self.cursor_offset)
        };
        let strip = self.strip.bounds();
        let viewport = window.viewport_size();
        let pill = tab_pill(true)
            .when_some(theme::font_family(), |pill, font| pill.font_family(font))
            .flex_none()
            .child(tab_title(self.title.clone()));

        // Use the same threshold state as the strip even when several mouse
        // events arrive between rendered frames.
        let detached = self
            .preview
            .workspace
            .read_with(cx, |workspace, _| {
                workspace.tab_drag.is_some_and(|drag| drag.outside)
            })
            .unwrap_or(false);
        let pull = tab_pull(
            &self.strip,
            pointer,
            self.grab,
            self.width,
            detached,
            window,
        );
        let opening = self.returning.is_none() && pull.outside;
        let expansion = self
            .reveal
            .step(opening, Instant::now(), cx.reduce_motion());
        if !opening && expansion == 0. {
            // Pause capture, but keep the decoded frame for another pull during
            // this drag. The entity release handler frees it at the end.
            self.game_refresh = None;
            if let Some(landing) = &self.returning {
                self.finish(cx);
                return self.position_pill(pill, origin, landing.to);
            }
            return self.position_pill(pill, origin, pull.origin);
        }
        if !opening || expansion < 1. {
            window.request_animation_frame();
        }

        let preview_width = PREVIEW_WIDTH.min((viewport.width - px(16.)).max(self.width));
        let width = self.width + (preview_width - self.width) * expansion;
        let pill_radius = number("tabs.borderRadius");
        let preview_radius = number("tabs.previewBorderRadius");
        let radius = px(pill_radius + (preview_radius - pill_radius) * expansion);
        let inner_radius = (radius - PREVIEW_BORDER).max(px(0.));
        // Inset the rectangular thumbnail just enough to clear the rounded corners.
        let inset = (inner_radius * (1. - std::f32::consts::FRAC_1_SQRT_2)).ceil();
        // Lay out once at the expanded scale. The clip grows down from the
        // header without reflowing library tiles or resizing the game image.
        let body_width = preview_width - (PREVIEW_BORDER + px(1.)) * 2.;
        let Some((height, body)) = self.preview.render(body_width, window, cx) else {
            if self.returning.is_some() {
                self.finish(cx);
                return div();
            }
            return self.position_pill(
                pill.when(theme::shadows(), |pill| pill.shadow_md()),
                origin,
                pull.origin,
            );
        };
        if !self.preview.games.is_empty() && self.game_refresh.is_none() {
            let timer = cx.background_executor().timer(GAME_REFRESH);
            self.game_refresh = Some(cx.spawn(async move |view, cx| {
                timer.await;
                let _ = view.update(cx, |this, cx| {
                    this.game_refresh = None;
                    cx.notify();
                });
            }));
        }
        let cursor_fraction = (f32::from(self.grab.x) / f32::from(self.width)).clamp(0., 1.);
        let left = (pointer.x - preview_width * cursor_fraction).clamp(
            px(8.),
            (viewport.width - preview_width - px(8.)).max(px(8.)),
        );
        let body_height = (height + px(1.)) * expansion;
        let card_height = px(PILL_HEIGHT) + body_height;
        let top =
            (pointer.y - self.grab.y).clamp(px(0.), (viewport.height - card_height).max(px(0.)));
        let at = if let Some(landing) = &self.returning {
            landing.to + (landing.from - landing.to) * (expansion / landing.expansion)
        } else {
            pull.origin + (point(left, top) - pull.origin) * expansion
        };
        self.last_origin = at;
        if at.x < strip.left() && at.y < strip.bottom() {
            macos::set_tab_preview_bounds(Bounds::new(at, gpui::size(width, card_height)), radius);
        } else {
            macos::clear_tab_preview();
        }

        div().relative().w(width).h(card_height).child(
            div()
                .absolute()
                .left(at.x - origin.x)
                .top(at.y - origin.y)
                .w(width)
                .h(card_height)
                .rounded(radius)
                .overflow_hidden()
                .when(theme::shadows(), |preview| preview.shadow_md())
                .bg(color("window.background").alpha(1.))
                .border(PREVIEW_BORDER)
                .border_color(color("tabs.activeBackground"))
                .child(
                    pill.w_full()
                        .pl(pane_units(12.).to_pixels(window.rem_size()) + px(1.) - PREVIEW_BORDER)
                        .h(px(PILL_HEIGHT) - PREVIEW_BORDER * 2.)
                        .rounded_t(inner_radius)
                        .rounded_b((inner_radius - body_height).max(px(0.)))
                        .border_0(),
                )
                .child(
                    div()
                        .relative()
                        .mx(inset)
                        .h((body_height - inset).max(px(0.)))
                        .overflow_hidden()
                        .child(
                            body.absolute()
                                .top_0()
                                .left((width - body_width) * 0.5 - PREVIEW_BORDER - inset)
                                .w(body_width),
                        ),
                ),
        )
    }
}

impl DraggedTabPill {
    pub(super) fn retract(&mut self, to: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        if cx.reduce_motion() || self.reveal.progress.is_zero() {
            return false;
        }
        let expansion = self.reveal.step(false, Instant::now(), false);
        if expansion == 0. {
            return false;
        }
        self.returning = Some(ReturnToSlot {
            from: self.last_origin,
            to,
            expansion,
        });
        cx.notify();
        true
    }

    fn finish(&self, cx: &mut Context<Self>) {
        macos::clear_tab_preview();
        let owner = self.preview.workspace.clone();
        let id = cx.entity_id();
        cx.defer(move |cx| {
            let _ = owner.update(cx, |workspace, cx| workspace.finish_tab_preview(id, cx));
        });
    }
}

pub(super) struct TabPreview {
    workspace: WeakEntity<Workspace>,
    tab_id: u64,
    games: HashMap<u32, GamePreview>,
}

impl TabPreview {
    pub(super) fn new(workspace: WeakEntity<Workspace>, tab_id: u64) -> Self {
        Self {
            workspace,
            tab_id,
            games: HashMap::new(),
        }
    }

    fn release_game_images(&mut self, cx: &mut App) {
        for (_, preview) in self.games.drain() {
            preview.release(cx);
        }
    }

    fn render(
        &mut self,
        width: Pixels,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<(Pixels, Div)> {
        let rendered = self
            .workspace
            .update(cx, |workspace, cx| {
                let [source_width, source_height] = workspace.content_size();
                let height = (width * (source_height / source_width))
                    .clamp(px(104.), px(192.))
                    .min((window.viewport_size().height - px(PILL_HEIGHT + 1.)).max(px(1.)));
                let (focused, layout) =
                    workspace
                        .tabs
                        .layout_for_tab(self.tab_id, source_width, source_height)?;
                let split = layout.panes.len() > 1;
                // A lone library is a centered, width-limited column. Fit that
                // column to the thumbnail without scaling down the empty margins.
                let (scale, content_width, content_height) =
                    if !split && matches!(focused, Tab::Library(_)) {
                        let column = pane_units(LIBRARY_MAX_WIDTH + INSTANCE_PANEL_INSET * 2.)
                            .to_pixels(window.rem_size());
                        (width / column.min(px(source_width)), width, height)
                    } else {
                        let scale = (f32::from(width) / source_width)
                            .min(f32::from(height) / source_height);
                        (scale, px(source_width * scale), px(source_height * scale))
                    };
                let mut content = div()
                    .relative()
                    .flex_none()
                    .w(content_width)
                    .h(content_height)
                    .overflow_hidden()
                    .when_some(theme::font_family(), |preview, font| {
                        preview.font_family(font)
                    })
                    .text_color(color("window.text"))
                    .text_size(pane_units(14.));

                let mut present_games = HashSet::new();
                for (leaf, rect) in layout.panes {
                    let id = match leaf {
                        Tab::Library(id) => ElementId::from(("preview-library-pane", *id)),
                        Tab::Game(path) => ElementId::Path(path.as_path().into()),
                    };
                    let pane = match leaf {
                        Tab::Library(id) => library_pane(
                            rect,
                            split && leaf == focused,
                            workspace.library_preview(*id, scale),
                        ),
                        Tab::Game(_) => {
                            let frame = workspace
                                .pane_session(leaf)
                                .and_then(|session| session.game.as_ref())
                                .and_then(|game| {
                                    let selection = workspace.selection.as_ref().ok()?;
                                    let pid = game.id();
                                    present_games.insert(pid);
                                    self.games
                                        .entry(pid)
                                        .or_insert_with(|| selection.game_preview(pid))
                                        .image(window, cx)
                                });
                            let body = match frame {
                                Some(image) => img(image)
                                    .size_full()
                                    .object_fit(ObjectFit::Contain)
                                    .into_any_element(),
                                None => workspace.session_body(leaf, None),
                            };
                            pane_frame(rect, false, split, leaf == focused)
                                .when(split, |pane| pane.border_1())
                                .child(body)
                        }
                    };
                    content = content.child(pane.id(id));
                }
                for (_, preview) in self.games.extract_if(|pid, _| !present_games.contains(pid)) {
                    preview.release(cx);
                }
                for divider in layout.dividers {
                    content = content.child(position(divider.rect).bg(color("panes.divider")));
                }
                Some((
                    height,
                    div()
                        .w_full()
                        .h(height)
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(ScaledPaneContent {
                            element: content.into_any_element(),
                            rem_size: window.rem_size() * scale,
                        }),
                ))
            })
            .ok()
            .flatten();
        if rendered.is_none() {
            self.release_game_images(cx);
        }
        rendered
    }
}

// Use the ordinary pane view's layout units at thumbnail scale for layout, text and paint.
struct ScaledPaneContent {
    element: gpui::AnyElement,
    rem_size: Pixels,
}

impl Element for ScaledPaneContent {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some("tab-preview-content".into())
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (
            window.with_rem_size(Some(self.rem_size), |window| {
                self.element.request_layout(window, cx)
            }),
            (),
        )
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_rem_size(Some(self.rem_size), |window| {
            self.element.prepaint(window, cx);
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_rem_size(Some(self.rem_size), |window| self.element.paint(window, cx));
    }
}
