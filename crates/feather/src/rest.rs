//! When `App::run`'s loop draws the next frame, and when it rests: a picture that stands still is
//! drawn once, not at every refresh (`FeatherApp::next_frame`).
//!
//! Only the decision is here, without the window and the GPU, so that it can be tested.

use std::time::Instant;

use crate::featherapp::NextFrame;

/// How many more frames are drawn after the one that shows what happened: what a click changes may
/// show only in the frame after, when the app has taken its UI's events.
const MORE_FRAMES: u32 = 2;

/// What the loop does now (`Rest::next`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Draw a frame.
    Draw,
    /// Sleep until this moment or the next event.
    SleepUntil(Instant),
    /// Sleep until the next event.
    Sleep,
}

/// Counts the frames still to draw.
#[derive(Debug)]
pub struct Rest {
    /// The frames to draw before resting.
    frames: u32,
    /// The app's last answer.
    next: NextFrame,
}

impl Default for Rest {
    fn default() -> Self {
        Self {
            frames: 1 + MORE_FRAMES,
            next: NextFrame::Now,
        }
    }
}

impl Rest {
    /// Something happened that the app may show: input, a new size, a frame asked for.
    pub fn happened(&mut self) {
        self.frames = 1 + MORE_FRAMES;
    }

    /// A frame was drawn. `next` is the app's answer after it; `moving` says that the engine itself
    /// knows of something that goes on (an animation, a finger down).
    pub fn drawn(&mut self, next: NextFrame, moving: bool) {
        self.next = next;
        if moving || next == NextFrame::Now {
            self.happened();
        } else {
            self.frames = self.frames.saturating_sub(1);
        }
    }

    /// What to do at `now`. `timer` is when the loop has something else to do.
    pub fn next(&self, now: Instant, timer: Option<Instant>) -> Step {
        let frame = match self.next {
            NextFrame::At(at) => Some(at),
            NextFrame::Now | NextFrame::WhenNeeded => None,
        };
        if self.frames > 0 || frame.is_some_and(|at| at <= now) {
            return Step::Draw;
        }
        match frame.into_iter().chain(timer).min() {
            Some(moment) => Step::SleepUntil(moment),
            None => Step::Sleep,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use NextFrame::{At, Now, WhenNeeded};

    /// Draws until `rest` sleeps, the app always answering `next`; how many frames that took.
    fn frames_until_rest(rest: &mut Rest, next: NextFrame, now: Instant) -> u32 {
        let mut frames = 0;
        while rest.next(now, None) == Step::Draw {
            rest.drawn(next, false);
            frames += 1;
            assert!(frames < 100, "never rests");
        }
        frames
    }

    #[test]
    fn an_app_that_says_nothing_never_rests() {
        let now = Instant::now();
        let mut rest = Rest::default();
        for _ in 0..100 {
            assert_eq!(rest.next(now, None), Step::Draw);
            rest.drawn(Now, false);
        }
    }

    #[test]
    fn what_happens_is_drawn_with_two_more_frames() {
        let now = Instant::now();
        let mut rest = Rest::default();
        assert_eq!(frames_until_rest(&mut rest, WhenNeeded, now), 3);
        assert_eq!(rest.next(now, None), Step::Sleep);
        rest.happened();
        assert_eq!(frames_until_rest(&mut rest, WhenNeeded, now), 3);
        // Something else during them: counted from there.
        rest.happened();
        rest.drawn(WhenNeeded, false);
        rest.happened();
        assert_eq!(frames_until_rest(&mut rest, WhenNeeded, now), 3);
    }

    #[test]
    fn what_the_engine_knows_to_move_is_drawn() {
        let now = Instant::now();
        let mut rest = Rest::default();
        for _ in 0..100 {
            rest.drawn(WhenNeeded, true);
            assert_eq!(rest.next(now, None), Step::Draw);
        }
        assert_eq!(frames_until_rest(&mut rest, WhenNeeded, now), 3);
    }

    #[test]
    fn a_frame_at_a_moment_is_one_frame() {
        let now = Instant::now();
        let second = Duration::from_secs(1);
        let mut rest = Rest::default();
        frames_until_rest(&mut rest, At(now + second), now);
        assert_eq!(rest.next(now, None), Step::SleepUntil(now + second));
        assert_eq!(rest.next(now + second, None), Step::Draw);
        rest.drawn(At(now + 2 * second), false);
        assert_eq!(
            rest.next(now + second, None),
            Step::SleepUntil(now + 2 * second)
        );
        // Input in between is drawn at once.
        rest.happened();
        assert_eq!(rest.next(now + second, None), Step::Draw);
    }

    #[test]
    fn the_earlier_of_frame_and_timer_ends_the_sleep() {
        let now = Instant::now();
        let (soon, late) = (now + Duration::from_secs(1), now + Duration::from_secs(2));
        let mut rest = Rest::default();
        frames_until_rest(&mut rest, WhenNeeded, now);
        assert_eq!(rest.next(now, Some(soon)), Step::SleepUntil(soon));
        rest.drawn(At(late), false);
        assert_eq!(rest.next(now, Some(soon)), Step::SleepUntil(soon));
        rest.drawn(At(soon), false);
        assert_eq!(rest.next(now, Some(late)), Step::SleepUntil(soon));
        // A timer alone draws nothing.
        rest.drawn(WhenNeeded, false);
        assert_ne!(rest.next(late, Some(soon)), Step::Draw);
    }
}
