//! The time frames are drawn for (`FeatherApp::on_update`), as even as the display's refreshes.

use std::collections::VecDeque;

/// How many of the last intervals between frames give the usual one.
const INTERVALS: usize = 16;
/// How many of the last errors the clock looks at: more than twice the frames held up in a row
/// that it should pass over.
const ERRORS: usize = 5;
/// How many frames it takes to know the rhythm; until then the time is the real one.
const FRAMES_NEEDED: usize = 8;
/// A pause between frames, in seconds, after which the clock starts again from the real time
/// (the window was minimized, something was loaded).
const PAUSE: f64 = 0.25;
/// How much of its error the clock corrects in a frame.
const CORRECTION: f64 = 0.1;
/// The most a small error (`SMALL`) changes the step from one frame to the next, as a part of it.
const MAX_CHANGE: f64 = 0.05;
/// Errors up to this many frames are small: corrected too slowly to be seen.
const SMALL: f64 = 1.5;
/// How much of a larger error is corrected in a frame.
const LARGE_CORRECTION: f64 = 0.25;

/// Turns the moments frames are begun at into the times they are drawn for.
///
/// With one frame per display refresh, frames are shown evenly but not begun evenly: a few wait
/// for the display, so when the driver or the system holds one up for 30 ms, the next begins at
/// once and the display misses nothing. Frames drawn for the moments they were begun at would
/// then show two uneven steps, seen as a jerk. (The Adreno X1-85's driver does this inside
/// `vkQueuePresentKHR`, about twice a second.)
///
/// So the time goes on by the usual interval between frames, and follows the real time slowly:
/// by the median of its last errors, which a frame held up doesn't change, while a refresh really
/// lost does. It never goes back.
#[derive(Default)]
pub struct FrameClock {
    /// The last frame's real moment and the time given for it.
    last: Option<(f64, f64)>,
    /// The last intervals between frames, and how far the real time was ahead of the clock.
    intervals: VecDeque<f64>,
    errors: VecDeque<f64>,
    /// No frames came since the last one on purpose (`rest`).
    rested: bool,
}

impl FrameClock {
    /// The frames stop for a while: the next one begins a new rhythm, however soon it comes.
    pub fn rest(&mut self) {
        self.rested = true;
    }

    /// The time to draw a frame for that is begun at `now`; both in seconds from the same start.
    pub fn tick(&mut self, now: f64) -> f64 {
        let time = match self.last {
            Some((last_now, last_time)) if !self.rested && now - last_now < PAUSE => {
                push(&mut self.intervals, now - last_now, INTERVALS);
                if self.intervals.len() < FRAMES_NEEDED {
                    now.max(last_time)
                } else {
                    self.follow(now, last_time)
                }
            }
            _ => return self.real_time(now),
        };
        self.last = Some((now, time));
        time
    }

    /// The real time `now` (never before the last frame's time), for a frame that follows no
    /// rhythm. Forgets the one there was.
    pub fn real_time(&mut self, now: f64) -> f64 {
        self.intervals.clear();
        self.errors.clear();
        self.rested = false;
        let time = self.last.map_or(now, |(_, last_time)| now.max(last_time));
        self.last = Some((now, time));
        time
    }

    fn follow(&mut self, now: f64, last_time: f64) -> f64 {
        let step = middle_mean(&self.intervals, self.intervals.len() / 4);
        let expected = last_time + step;
        push(&mut self.errors, now - expected, ERRORS);
        let error = middle_mean(&self.errors, (self.errors.len() - 1) / 2);
        let correction = if error.abs() <= SMALL * step {
            (error * CORRECTION).clamp(-MAX_CHANGE * step, MAX_CHANGE * step)
        } else {
            (error * LARGE_CORRECTION).max(-0.5 * step)
        };
        // The errors kept are those of the clock as corrected.
        self.errors.iter_mut().for_each(|e| *e -= correction);
        expected + correction
    }
}

/// Adds `value` to the last `count` values.
fn push(values: &mut VecDeque<f64>, value: f64, count: usize) {
    if values.len() == count {
        values.pop_front();
    }
    values.push_back(value);
}

/// The mean of `values` without the `cut` smallest and the `cut` largest.
fn middle_mean(values: &VecDeque<f64>, cut: usize) -> f64 {
    let mut sorted: Vec<f64> = values.iter().copied().collect();
    sorted.sort_by(f64::total_cmp);
    let middle = &sorted[cut..sorted.len() - cut];
    middle.iter().sum::<f64>() / middle.len() as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    const HZ60: f64 = 1.0 / 60.0;

    /// The clock's times for frames begun at `moments`.
    fn times(moments: &[f64]) -> Vec<f64> {
        let mut clock = FrameClock::default();
        moments.iter().map(|&now| clock.tick(now)).collect()
    }

    /// The largest difference of a step of `times` from `step`, as a part of it.
    fn unevenness(times: &[f64], step: f64) -> f64 {
        let off = |w: &[f64]| ((w[1] - w[0]) / step - 1.0).abs();
        times.windows(2).map(off).fold(0.0, f64::max)
    }

    #[test]
    fn frames_held_up_get_even_times() {
        // As measured in demo 22: every 36 frames one is begun up to 28 ms late.
        let moments: Vec<f64> = (0..600)
            .map(|k| k as f64 * HZ60 + if k % 36 == 20 { 0.028 } else { 0.0 })
            .collect();
        assert!(unevenness(&moments[60..], HZ60) > 1.6);
        let times = times(&moments);
        assert!(unevenness(&times[60..], HZ60) < 0.01);
        assert!((times[599] - moments[599]).abs() < 0.002);
    }

    #[test]
    fn small_irregularities_are_smoothed() {
        let moments: Vec<f64> = (0..600)
            .map(|k| k as f64 * HZ60 + 0.0004 * ((k * 7919 % 13) as f64 - 6.0) / 6.0)
            .collect();
        assert!(unevenness(&times(&moments)[60..], HZ60) < 0.01);
    }

    #[test]
    fn a_lost_refresh_is_caught_up_without_a_jump() {
        let moments: Vec<f64> = (0..300)
            .map(|k| (k + usize::from(k >= 100)) as f64 * HZ60)
            .collect();
        let times = times(&moments);
        assert!(unevenness(&times[60..], HZ60) < 0.06);
        assert!((times[200] - moments[200]).abs() < 0.001);
    }

    #[test]
    fn another_frame_rate_is_followed() {
        // 60 Hz, then 120 (another monitor), then 30 (a scene too heavy for 60).
        let mut now = 0.0;
        let mut moments = Vec::new();
        for (frames, step) in [(200, HZ60), (200, HZ60 / 2.0), (200, HZ60 * 2.0)] {
            for _ in 0..frames {
                moments.push(now);
                now += step;
            }
        }
        let times = times(&moments);
        assert!(times.windows(2).all(|w| w[1] >= w[0]), "goes back");
        for (time, now) in times.iter().zip(&moments) {
            assert!((time - now).abs() < 0.1, "{time} at {now}");
        }
        for end in [199, 399, 599] {
            assert!((times[end] - moments[end]).abs() < 0.002);
            assert!(unevenness(&times[end - 60..end], moments[end] - moments[end - 1]) < 0.01);
        }
    }

    #[test]
    fn frames_that_miss_every_other_refresh_get_even_times() {
        // 40 frames a second on a 60 Hz display: 1 and 2 refreshes in turn.
        let moments: Vec<f64> = (0..400)
            .map(|k| (k + k / 2) as f64 * HZ60)
            .collect();
        let times = times(&moments);
        assert!(unevenness(&times[100..], 1.5 * HZ60) < 0.1);
        assert!((times[399] - moments[399]).abs() < 0.02);
    }

    #[test]
    fn after_a_pause_the_time_is_the_real_one() {
        let mut clock = FrameClock::default();
        for k in 0..100 {
            clock.tick(k as f64 * HZ60);
        }
        assert_eq!(clock.tick(10.0), 10.0);
        assert_eq!(clock.tick(10.0 + HZ60), 10.0 + HZ60);
    }

    #[test]
    fn after_a_short_rest_the_time_is_the_real_one() {
        let mut clock = FrameClock::default();
        for k in 0..100 {
            clock.tick(k as f64 * HZ60);
        }
        let now = 99.0 * HZ60 + 0.1;
        clock.rest();
        assert_eq!(clock.tick(now), now);
        // The rest isn't one of the intervals of the new rhythm.
        let moments: Vec<f64> = (1..60).map(|k| now + k as f64 * HZ60).collect();
        let times: Vec<f64> = moments.iter().map(|&m| clock.tick(m)).collect();
        assert!(unevenness(&times, HZ60) < 0.01);
    }

    #[test]
    fn the_real_time_never_goes_back() {
        let mut clock = FrameClock::default();
        let last = (0..100).map(|k| clock.tick(k as f64 * HZ60 + 0.005)).last().unwrap();
        // The next frame begins early, and follows no rhythm.
        assert_eq!(clock.real_time(last - 0.004), last);
        assert_eq!(clock.real_time(last + 0.001), last + 0.001);
    }
}
