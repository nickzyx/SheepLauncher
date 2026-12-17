use std::time::{Duration, Instant};

const REVEAL_DURATION: Duration = Duration::from_millis(140);

pub(in crate::workspace) struct Reveal {
    opening: bool,
    duration: Duration,
    progress: Duration,
    last_frame: Instant,
}

impl Reveal {
    pub(super) fn new(now: Instant) -> Self {
        Self::with_duration(now, REVEAL_DURATION)
    }

    pub(in crate::workspace) fn with_duration(now: Instant, duration: Duration) -> Self {
        Self {
            opening: false,
            duration,
            progress: Duration::ZERO,
            last_frame: now,
        }
    }

    pub(super) fn is_closed(&self) -> bool {
        self.progress.is_zero()
    }

    pub(in crate::workspace) fn step(
        &mut self,
        opening: bool,
        now: Instant,
        reduce_motion: bool,
    ) -> f32 {
        let elapsed = now.duration_since(self.last_frame);
        self.last_frame = now;
        if reduce_motion {
            self.progress = if opening {
                self.duration
            } else {
                Duration::ZERO
            };
        } else if self.opening == opening {
            self.progress = if opening {
                (self.progress + elapsed).min(self.duration)
            } else {
                self.progress.saturating_sub(elapsed)
            };
        }
        self.opening = opening;
        let t = self.progress.as_secs_f32() / self.duration.as_secs_f32();
        t * t * (3. - 2. * t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reveal_reverses_without_jumping_and_respects_reduced_motion() {
        let start = Instant::now();
        let mid = start + REVEAL_DURATION / 2;
        let mut reveal = Reveal::new(start);
        assert_eq!(reveal.step(true, start, false), 0.);
        assert_eq!(reveal.step(true, mid, false), 0.5);
        assert_eq!(reveal.step(false, mid, false), 0.5);
        assert_eq!(reveal.step(false, mid + REVEAL_DURATION, false), 0.);
        assert_eq!(reveal.step(true, mid + REVEAL_DURATION, true), 1.);
        assert_eq!(reveal.step(false, mid + REVEAL_DURATION, true), 0.);
    }
}
