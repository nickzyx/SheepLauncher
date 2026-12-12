use super::{
    AccountsWindow, preview,
    skins::{BUNDLED, Model, Skin},
    stage,
};
use crate::{
    icons::glyph,
    workspace::{preferences::translate, scrollbar::with_scrollbar, theme::color},
};
use gpui::{
    App, Context, CursorStyle, DispatchPhase, Div, FontWeight, IntoElement, MouseButton,
    MouseMoveEvent, ObjectFit, Pixels, Point, RenderImage, Role, ScrollHandle, Task, Window,
    canvas, div, img, prelude::*, px, relative,
};
use preview::Orbit;
use std::{f32::consts::PI, sync::Arc, time::Duration};

const THUMBNAIL_YAW: f32 = 0.28;
const DRAG_SENSITIVITY: f32 = 0.018;

struct Tile {
    skin: Skin,
    thumbnail: Option<Arc<RenderImage>>,
}

impl Tile {
    fn new(skin: Skin) -> Self {
        let thumbnail = preview::render(
            skin.png(skin.model),
            skin.model == Model::Slim,
            THUMBNAIL_YAW,
        );
        Self { skin, thumbnail }
    }
}

struct PreviewRequest {
    skin: Skin,
    model: Model,
    orbit: Orbit,
}

struct SettledPreview {
    request: Arc<PreviewRequest>,
    frame: Option<Arc<RenderImage>>,
    _task: Task<()>,
}

pub(super) struct Wardrobe {
    skin: Skin,
    model: Model,
    gallery: [Tile; BUNDLED.len()],
    scroll: ScrollHandle,
    orbit: Orbit,
    drag: Option<(Point<Pixels>, Orbit)>,
    settled: Option<SettledPreview>,
    frame: Option<Arc<RenderImage>>,
}

impl Wardrobe {
    pub(super) fn new() -> Self {
        let skin = BUNDLED[0];
        Self {
            skin,
            model: skin.model,
            gallery: BUNDLED.map(Tile::new),
            scroll: ScrollHandle::new(),
            orbit: Orbit::FRONT,
            drag: None,
            settled: None,
            frame: None,
        }
    }

    fn reset_view(&mut self) {
        self.orbit = Orbit::FRONT;
        self.drag = None;
    }

    pub(super) fn release(&mut self, cx: &mut App) {
        self.settled = None;
        for frame in self.frame.take().into_iter().chain(
            self.gallery
                .iter_mut()
                .filter_map(|tile| tile.thumbnail.take()),
        ) {
            cx.drop_image(frame, None);
        }
    }
}

impl AccountsWindow {
    pub(super) fn demo_appearance(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let current = self.wardrobe.skin.name;
        let tiles = self
            .wardrobe
            .gallery
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                let skin = entry.skin;
                tile(
                    index,
                    skin.name,
                    entry.thumbnail.clone(),
                    current == skin.name,
                )
                .h(px(124.))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.wardrobe.skin = skin;
                    this.wardrobe.model = skin.model;
                    cx.notify();
                }))
            })
            .collect::<Vec<_>>();
        let gallery = div()
            .id("demo-skin-gallery")
            .grid()
            .grid_cols(3)
            .gap_2()
            .children(tiles);
        let preview = self.doll(window, cx);
        let models = [Model::Classic, Model::Slim].into_iter().map(|model| {
            let selected = self.wardrobe.model == model;
            inspector_button(model.label(), model.label(), true, selected)
                .aria_selected(selected)
                .px_3()
                .h(px(29.))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.wardrobe.model = model;
                    cx.notify();
                }))
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .p_4()
            .pt(px(40.))
            .gap_3()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(22.))
                            .child(translate("Minecraft Accounts")),
                    )
                    .child(translate(
                        "Minecraft Demo uses no account. Choose a bundled skin to preview it here.",
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap_3()
                    .child(
                        with_scrollbar(
                            "demo-appearance-scroll",
                            &self.wardrobe.scroll,
                            div()
                                .id("demo-appearance-list")
                                .size_full()
                                .overflow_y_scroll()
                                .track_scroll(&self.wardrobe.scroll)
                                .child(gallery),
                        )
                        .flex_1()
                        .min_w_0(),
                    )
                    .child(
                        div()
                            .w(relative(0.46))
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .rounded(px(12.))
                            .border_1()
                            .border_color(color("window.border"))
                            .bg(color("controls.card"))
                            .child(
                                div()
                                    .px_4()
                                    .py_3()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(current),
                            )
                            .child(preview)
                            .child(self.rotation_controls(cx))
                            .child(
                                div()
                                    .flex_none()
                                    .flex()
                                    .justify_center()
                                    .gap_2()
                                    .pb_3()
                                    .children(models),
                            ),
                    ),
            )
    }

    fn rotation_controls(&self, cx: &Context<Self>) -> Div {
        let can_reset = self.wardrobe.orbit != Orbit::FRONT;
        div()
            .h(px(55.))
            .flex_none()
            .flex()
            .justify_center()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .text_color(color("window.mutedText"))
                    .text_size(px(12.))
                    .child(translate("Drag to rotate")),
            )
            .child(
                inspector_button("reset-view", "Reset View", can_reset, false)
                    .h(px(25.))
                    .px(px(8.))
                    .text_size(px(11.))
                    .when(can_reset, |button| {
                        button.on_click(cx.listener(|this, _, _, cx| {
                            this.wardrobe.reset_view();
                            cx.notify();
                        }))
                    }),
            )
    }

    fn doll(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        let frame = self.preview_frame(cx);
        if let Some(old) = self.wardrobe.frame.take()
            && frame.as_ref().is_none_or(|new| !Arc::ptr_eq(new, &old))
        {
            cx.drop_image(old, Some(window));
        }
        self.wardrobe.frame = frame.clone();
        div()
            .id("skin-preview")
            .flex_1()
            .min_w_0()
            .relative()
            .min_h_0()
            .flex()
            .items_center()
            .justify_center()
            .when(frame.is_some(), |d| d.child(stage::background()))
            .when_some(frame, |d, image| {
                d.cursor(if self.wardrobe.drag.is_some() {
                    CursorStyle::ClosedHand
                } else {
                    CursorStyle::OpenHand
                })
                .focusable()
                .tab_stop(true)
                .role(Role::Image)
                .aria_label(translate("Skin Preview"))
                .aria_description(translate(
                    "Drag or use the arrow keys to rotate. Press Home to reset the view.",
                ))
                .child(img(image).size_full().object_fit(ObjectFit::Contain))
                .child(self.capture_preview_drag(cx))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
                        if e.click_count == 2 {
                            this.wardrobe.reset_view();
                        } else {
                            this.wardrobe.drag = Some((e.position, this.wardrobe.orbit));
                        }
                        cx.notify();
                    }),
                )
                .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                    if event.keystroke.modifiers.modified() {
                        return;
                    }
                    const STEP: f32 = PI / 18.;
                    let (yaw, pitch) = match event.keystroke.key.as_str() {
                        "left" => (-STEP, 0.),
                        "right" => (STEP, 0.),
                        "up" => (0., -STEP),
                        "down" => (0., STEP),
                        "home" => {
                            this.wardrobe.reset_view();
                            cx.stop_propagation();
                            cx.notify();
                            return;
                        }
                        _ => return,
                    };
                    this.wardrobe.orbit = this.wardrobe.orbit.turned(yaw, pitch);
                    cx.stop_propagation();
                    cx.notify();
                }))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.wardrobe.drag = None;
                        cx.notify();
                    }),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        if this.wardrobe.drag.take().is_some() {
                            cx.notify();
                        }
                    }),
                )
            })
    }

    fn preview_frame(&mut self, cx: &mut Context<Self>) -> Option<Arc<RenderImage>> {
        let skin = self.wardrobe.skin;
        let model = self.wardrobe.model;
        let orbit = self.wardrobe.orbit;
        let png = skin.png(model);
        if self.wardrobe.settled.as_ref().is_some_and(|preview| {
            let request = &preview.request;
            request.orbit != orbit || request.model != model || request.skin.name != skin.name
        }) {
            self.wardrobe.settled = None;
        }
        if self.wardrobe.drag.is_none() && self.wardrobe.settled.is_none() {
            let request = Arc::new(PreviewRequest { skin, model, orbit });
            let started = request.clone();
            let task = cx.spawn(async move |view, cx| {
                // Keyboard repeats and fast selection changes should supersede the queued frame.
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
                let render = started.clone();
                let frame = cx
                    .background_executor()
                    .spawn(async move {
                        preview::inspector(
                            render.skin.png(render.model),
                            render.model == Model::Slim,
                            render.orbit,
                            false,
                        )
                    })
                    .await;
                let _ = view.update(cx, |this, cx| {
                    if let Some(preview) = &mut this.wardrobe.settled
                        && Arc::ptr_eq(&preview.request, &started)
                    {
                        preview.frame = frame;
                        cx.notify();
                    }
                });
            });
            self.wardrobe.settled = Some(SettledPreview {
                request,
                frame: None,
                _task: task,
            });
        }
        self.wardrobe
            .settled
            .as_ref()
            .and_then(|preview| preview.frame.clone())
            .or_else(|| preview::inspector(png, model == Model::Slim, orbit, true))
    }

    fn capture_preview_drag(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let view = cx.weak_entity();
        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let _ = view.update(cx, |this, cx| {
                        let Some((start, angle)) = this.wardrobe.drag else {
                            return;
                        };
                        if event.pressed_button == Some(MouseButton::Left) {
                            let distance = event.position - start;
                            this.wardrobe.orbit = angle.turned(
                                f32::from(distance.x) * DRAG_SENSITIVITY,
                                f32::from(distance.y) * DRAG_SENSITIVITY,
                            );
                        } else {
                            this.wardrobe.drag = None;
                        }
                        cx.notify();
                    });
                });
            },
        )
        .absolute()
        .size_full()
    }
}

fn inspector_button(
    id: &'static str,
    label: &'static str,
    enabled: bool,
    accent: bool,
) -> gpui::Stateful<Div> {
    let label = translate(label);
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .border_1()
        .border_color(color("window.border"))
        .bg(color("controls.button"))
        .when(accent, |b| {
            b.bg(color("window.accent"))
                .text_color(color("window.settingsBackground"))
                .font_weight(FontWeight::SEMIBOLD)
        })
        .when(enabled, |b| {
            b.focusable()
                .tab_stop(true)
                .cursor_pointer()
                .hover(move |s| {
                    s.bg(color(if accent {
                        "window.accentText"
                    } else {
                        "controls.buttonHover"
                    }))
                })
                .focus_visible(|s| s.border_1().border_color(color("controls.text")))
        })
        .when(!enabled, |b| b.opacity(0.45))
        .child(label)
}

fn tile(
    index: usize,
    label: &str,
    image: Option<Arc<RenderImage>>,
    selected: bool,
) -> gpui::Stateful<Div> {
    div()
        .id(("appearance-item", index))
        .role(Role::Button)
        .aria_label(label.to_owned())
        .aria_selected(selected)
        .relative()
        .min_w_0()
        .min_h_0()
        .py(px(10.))
        .px(px(5.))
        .rounded(px(12.))
        .border_1()
        .border_color(color("controls.thumbnailBorder"))
        .bg(color("controls.thumbnail"))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(5.))
        .overflow_hidden()
        .cursor_pointer()
        .focusable()
        .tab_stop(true)
        .when(!selected, |d| d.hover(|d| d.bg(color("controls.navHover"))))
        .focus_visible(|d| d.border_color(color("window.accent")))
        .when(selected, |d| {
            d.bg(color("controls.thumbnail").blend(color("window.selection").opacity(0.52)))
                .border(px(1.5))
                .border_color(color("window.accent"))
        })
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .relative()
                .when_some(image, |d, image| {
                    d.child(stage::thumbnail_shadow())
                        .child(img(image).size_full().object_fit(ObjectFit::Contain))
                }),
        )
        .child(
            div()
                .truncate()
                .max_w_full()
                .flex_none()
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(13.))
                .child(label.to_owned()),
        )
        .when(selected, |d| {
            d.child(
                div()
                    .absolute()
                    .right(px(5.))
                    .top(px(5.))
                    .rounded_full()
                    .size(px(19.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(color("window.accent"))
                    .child(glyph("check", color("window.settingsBackground").into()).size(px(18.))),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_skins_render_in_both_models_and_rotate() {
        let wardrobe = Wardrobe::new();
        assert!(!wardrobe.gallery.is_empty());
        assert!(wardrobe.gallery.iter().all(|tile| tile.thumbnail.is_some()));
        let skin = wardrobe.skin;
        let render = |model, orbit| {
            preview::inspector(skin.png(model), model == Model::Slim, orbit, true)
                .expect("embedded texture should render")
        };
        let classic = render(Model::Classic, Orbit::FRONT);
        let slim = render(Model::Slim, Orbit::FRONT);
        let turned = render(Model::Classic, Orbit::FRONT.turned(1.0, 0.3));
        let pixels = classic.as_bytes(0).unwrap();
        assert!(pixels.chunks_exact(4).any(|pixel| pixel[3] > 0));
        assert_ne!(pixels, slim.as_bytes(0).unwrap());
        assert_ne!(pixels, turned.as_bytes(0).unwrap());
    }
}
