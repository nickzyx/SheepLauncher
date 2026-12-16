use std::time::{Duration, Instant};

use gpui::{Context, Subscription, Task, Window};

use super::TextInput;

const HALF_PERIOD: Duration = Duration::from_millis(500);
const HOLD: Duration = Duration::from_millis(320);

#[derive(Default)]
pub(super) struct CaretBlink {
    started: Option<Instant>,
    timer: Option<Task<()>>,
    blur: Option<Subscription>,
}

impl CaretBlink {
    pub(super) fn reset(&mut self) {
        self.started = None;
        self.timer = None;
    }

    fn stop(&mut self) {
        self.reset();
        self.blur = None;
    }
}

impl TextInput {
    pub(super) fn caret_opacity(
        &mut self,
        in_view: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> f32 {
        if !in_view || cx.reduce_motion() {
            self.caret.stop();
            return if in_view { 1. } else { 0. };
        }

        if self.caret.blur.is_none() {
            // A page can retain the input entity after its field leaves the window.
            self.caret.blur = Some(cx.on_blur(&self.focus, window, |input, _, _| {
                input.caret.stop();
            }));
        }
        let started = self.caret.started.get_or_insert_with(Instant::now);
        let elapsed = started.elapsed();
        let cycle_ms = elapsed.as_millis() % (2 * HALF_PERIOD.as_millis());
        let phase = Duration::from_millis((cycle_ms % HALF_PERIOD.as_millis()) as u64);
        let fading_in = cycle_ms >= HALF_PERIOD.as_millis();
        let progress = if phase < HOLD {
            self.refresh_after(HOLD - phase, window, cx);
            0.
        } else {
            self.caret.timer = None;
            // Refresh without notifying observers that handle text edits.
            window.on_next_frame(|window, _| window.refresh());
            (phase - HOLD).as_secs_f32() / (HALF_PERIOD - HOLD).as_secs_f32()
        };
        let opacity = progress * progress * (3. - 2. * progress);
        if fading_in { opacity } else { 1. - opacity }
    }

    fn refresh_after(&mut self, delay: Duration, window: &mut Window, cx: &mut Context<Self>) {
        if self.caret.timer.is_none() {
            let timer = cx.background_executor().timer(delay);
            self.caret.timer = Some(cx.spawn_in(window, async move |input, cx| {
                timer.await;
                let _ = cx.update(|window, cx| {
                    let _ = input.update(cx, |input, _| {
                        if !input.focus.is_focused(window) || !window.is_window_active() {
                            input.caret.stop();
                            return;
                        }
                        input.caret.timer = None;
                        window.refresh();
                    });
                });
            }));
        }
    }
}
