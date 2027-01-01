//! Zooming, the same on every platform (`FeatherApp::on_zoom`): the mouse wheel on Windows,
//! two fingers pinching on Android (`touch.rs`).
//!
//! The wheel has no end of its own, so `WheelZoom` makes one: a gesture ends once the wheel has
//! been still for `ZOOM_WHEEL_END_DELAY`, or at once when other input comes.

use std::time::{Duration, Instant};

/// Where a zoom gesture is (`Zoom::phase`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoomPhase {
    /// The gesture starts (`factor` is 1): the second finger is down, or the wheel starts
    /// turning.
    Started,
    /// The gesture goes on: zoom by `factor`.
    Changed,
    /// The gesture is over (`factor` is 1): a finger lifted, or the wheel has been still for
    /// `ZOOM_WHEEL_END_DELAY`. E.g. for snapping to a zoom level.
    Ended,
}

/// A step of zooming (`FeatherApp::on_zoom`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zoom {
    pub phase: ZoomPhase,
    /// How much bigger things should get: 1.25 zooms in by 25 %, 0.8 out by as much. Multiply
    /// the app's scale by it.
    pub factor: f32,
    /// The point to zoom about, in window pixels from the top left: the mouse pointer, or the
    /// point midway between the fingers. What is under it should stay under it.
    pub x: f32,
    pub y: f32,
}

impl Zoom {
    pub fn new(phase: ZoomPhase, factor: f32, x: f32, y: f32) -> Self {
        Self {
            phase,
            factor,
            x,
            y,
        }
    }
}

/// How much a line of the mouse wheel zooms (`FeatherApp::on_zoom`): 10 %, as GuitarPrompter.
pub const ZOOM_PER_WHEEL_LINE: f32 = 1.1;

/// How long the wheel stays still before its zoom gesture ends.
pub const ZOOM_WHEEL_END_DELAY: Duration = Duration::from_millis(250);

/// The mouse wheel as zoom gestures.
#[derive(Debug, Default)]
pub struct WheelZoom {
    /// While a gesture goes on: where the wheel last turned, and when.
    last: Option<(f32, f32, Instant)>,
}

impl WheelZoom {
    /// The wheel turned by `delta_y` lines (positive away from the user: zoom in) with the
    /// pointer at `(x, y)`, at `now`. The first turn starts a gesture.
    pub fn turn(&mut self, delta_y: f32, x: f32, y: f32, now: Instant) -> Vec<Zoom> {
        if delta_y == 0.0 {
            return Vec::new();
        }
        let mut zooms = Vec::with_capacity(2);
        if self.last.is_none() {
            zooms.push(Zoom::new(ZoomPhase::Started, 1.0, x, y));
        }
        let factor = ZOOM_PER_WHEEL_LINE.powf(delta_y);
        zooms.push(Zoom::new(ZoomPhase::Changed, factor, x, y));
        self.last = Some((x, y, now));
        zooms
    }

    /// The end of the gesture, if the wheel has been still long enough at `now`.
    pub fn tick(&mut self, now: Instant) -> Option<Zoom> {
        match self.last {
            Some((_, _, at)) if now.saturating_duration_since(at) >= ZOOM_WHEEL_END_DELAY => {
                self.end()
            }
            _ => None,
        }
    }

    /// When `tick` has something to do, if nothing comes before.
    pub fn ends_at(&self) -> Option<Instant> {
        self.last.map(|(_, _, at)| at + ZOOM_WHEEL_END_DELAY)
    }

    /// Ends the gesture now (other input came), if one goes on.
    pub fn end(&mut self) -> Option<Zoom> {
        self.last
            .take()
            .map(|(x, y, _)| Zoom::new(ZoomPhase::Ended, 1.0, x, y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ZoomPhase::{Changed, Ended, Started};

    #[test]
    fn the_first_turn_starts_a_gesture_later_ones_change_it() {
        let mut wheel = WheelZoom::default();
        let t = Instant::now();
        assert_eq!(
            wheel.turn(1.0, 10.0, 20.0, t),
            [
                Zoom::new(Started, 1.0, 10.0, 20.0),
                Zoom::new(Changed, 1.1, 10.0, 20.0)
            ]
        );
        let zooms = wheel.turn(-2.0, 11.0, 21.0, t + Duration::from_millis(100));
        assert_eq!(zooms.len(), 1);
        assert_eq!(zooms[0].phase, Changed);
        assert!((zooms[0].factor - 1.0 / 1.21).abs() < 1e-6);
        assert_eq!((zooms[0].x, zooms[0].y), (11.0, 21.0));
    }

    #[test]
    fn a_horizontal_turn_does_not_zoom() {
        let mut wheel = WheelZoom::default();
        assert!(wheel.turn(0.0, 1.0, 2.0, Instant::now()).is_empty());
        assert_eq!(wheel.end(), None);
    }

    #[test]
    fn the_gesture_ends_once_the_wheel_is_still() {
        let mut wheel = WheelZoom::default();
        let t = Instant::now();
        wheel.turn(1.0, 10.0, 20.0, t);
        wheel.turn(1.0, 12.0, 22.0, t + Duration::from_millis(200));
        // Still for less than the delay since the last turn.
        assert_eq!(wheel.tick(t + Duration::from_millis(400)), None);
        assert_eq!(
            wheel.tick(t + Duration::from_millis(450)),
            Some(Zoom::new(Ended, 1.0, 12.0, 22.0))
        );
        assert_eq!(wheel.tick(t + Duration::from_secs(5)), None);
        // The next turn starts a new gesture.
        assert_eq!(
            wheel.turn(1.0, 0.0, 0.0, t + Duration::from_secs(6))[0].phase,
            Started
        );
    }

    #[test]
    fn other_input_ends_the_gesture_at_once() {
        let mut wheel = WheelZoom::default();
        assert_eq!(wheel.end(), None);
        wheel.turn(-1.0, 5.0, 6.0, Instant::now());
        assert_eq!(wheel.end(), Some(Zoom::new(Ended, 1.0, 5.0, 6.0)));
        assert_eq!(wheel.end(), None);
    }
}
