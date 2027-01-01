//! Touches passed to the app as the mouse, as GuitarPrompter does on Android, and two fingers as
//! a zoom (`FeatherApp::on_zoom`).
//!
//! The first finger down is followed until it lifts, as the mouse with its left button pressed.
//! Before the press, the pointer moves to where the finger is, so that hover-based UI
//! (featherui's buttons) finds what is under it; after the release, the pointer leaves, so
//! nothing stays highlighted under a lifted finger. When the system takes the touch over (a swipe
//! from the screen's edge), the press is cancelled instead of released.
//!
//! A finger that lifts without having moved is a click (`FeatherApp::on_click`, `click.rs`). If it
//! was held for `HOLD_TIME` it is the right button's, as in Windows: the left button's press is
//! cancelled, and the right one is pressed and released. That is decided when it lifts, so a
//! finger may rest on something before dragging it.
//!
//! A second finger down while the first is followed turns the touch into a pinch: the mouse
//! press is cancelled (no click), and the two fingers zoom about the point midway between them,
//! by how much further apart they get. When one of them lifts the pinch ends, and nothing more
//! is passed on until all fingers are up, so the view doesn't jump to the finger left down.
//! Further fingers are ignored.

use std::time::{Duration, Instant};

use winit::event::{MouseButton, TouchPhase};

use crate::click::{Click, ClickRules, Clicks};
use crate::zoom::{Zoom, ZoomPhase};

/// Below this distance between the two fingers (pixels), a pinch counts it as this, so fingers
/// on the same spot don't divide by zero.
const MIN_PINCH_DISTANCE: f32 = 10.0;
/// A finger held this long without moving is a right click when it lifts.
pub const HOLD_TIME: Duration = Duration::from_millis(500);

/// What a touch means for the app, in `FeatherApp` calls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MouseCall {
    /// `on_mouse_moved(x, y)`.
    Moved(f32, f32),
    /// `on_mouse_button(button, pressed, x, y)`.
    Button {
        button: MouseButton,
        pressed: bool,
        x: f32,
        y: f32,
    },
    /// `on_click(click)`.
    Click(Click),
    /// `on_mouse_left()`.
    Left,
    /// `on_mouse_cancelled()`.
    Cancelled,
    /// `on_zoom(zoom)`.
    Zoom(Zoom),
}

/// What the fingers down are doing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Mode {
    /// No finger is down.
    #[default]
    Idle,
    /// This finger is the mouse.
    Mouse(u64),
    /// These two fingers pinch, this far apart at the last step.
    Pinch { a: u64, b: u64, distance: f32 },
    /// A pinch ended: waiting for all fingers to lift.
    Waiting,
}

/// Turns touches into mouse and zoom calls.
#[derive(Debug, Default)]
pub struct TouchAsMouse {
    /// Every finger down (winit's touch `id`) and where it is.
    fingers: Vec<(u64, f32, f32)>,
    mode: Mode,
    clicks: Clicks,
    /// When the finger that is the mouse went down, and when it was last known to be down.
    down: Option<(Instant, Instant)>,
}

impl TouchAsMouse {
    /// The calls for finger `id` in `phase` at `(x, y)` (window pixels, from the top left), on a
    /// screen with this `scale_factor`.
    pub fn touch(
        &mut self,
        id: u64,
        phase: TouchPhase,
        x: f32,
        y: f32,
        now: Instant,
        scale_factor: f32,
    ) -> Vec<MouseCall> {
        match phase {
            TouchPhase::Started => self.started(id, x, y, now, scale_factor),
            TouchPhase::Moved => self.moved(id, x, y),
            TouchPhase::Ended => self.ended(id, x, y, false),
            TouchPhase::Cancelled => self.ended(id, x, y, true),
        }
    }

    /// All touches so far were passed to `touch`: a finger not lifted is still down. Called every
    /// frame, before drawing it. How long a finger was held is counted up to the last call, as
    /// its lifting may be heard of much later than it happened, after a slow frame: a tap would
    /// look like a long press.
    pub fn still_down(&mut self, now: Instant) {
        if let Some((_, seen)) = &mut self.down {
            *seen = now;
        }
    }

    /// Whether a finger is down. Frames go on meanwhile: `still_down` counts on them.
    pub fn is_down(&self) -> bool {
        !self.fingers.is_empty()
    }

    /// Forgets all fingers (the app is suspended): a pinch ends, a press is cancelled.
    pub fn reset(&mut self) -> Vec<MouseCall> {
        let calls = match self.mode {
            Mode::Mouse(_) => vec![MouseCall::Cancelled, MouseCall::Left],
            Mode::Pinch { a, b, .. } => match self.midpoint(a, b) {
                Some((x, y)) => vec![MouseCall::Zoom(Zoom::new(ZoomPhase::Ended, 1.0, x, y))],
                None => Vec::new(),
            },
            Mode::Idle | Mode::Waiting => Vec::new(),
        };
        self.fingers.clear();
        self.clicks.cancel();
        self.mode = Mode::Idle;
        calls
    }

    fn started(
        &mut self,
        id: u64,
        x: f32,
        y: f32,
        now: Instant,
        scale_factor: f32,
    ) -> Vec<MouseCall> {
        self.fingers.retain(|f| f.0 != id);
        self.fingers.push((id, x, y));
        match self.mode {
            Mode::Idle => {
                self.mode = Mode::Mouse(id);
                self.down = Some((now, now));
                let rules = ClickRules::touch(scale_factor);
                self.clicks.press(MouseButton::Left, x, y, now, &rules);
                vec![
                    MouseCall::Moved(x, y),
                    button(MouseButton::Left, true, x, y),
                ]
            }
            Mode::Mouse(first) => {
                self.clicks.cancel();
                let (Some(distance), Some((mx, my))) =
                    (self.distance(first, id), self.midpoint(first, id))
                else {
                    return Vec::new();
                };
                self.mode = Mode::Pinch {
                    a: first,
                    b: id,
                    distance,
                };
                vec![
                    MouseCall::Cancelled,
                    MouseCall::Left,
                    MouseCall::Zoom(Zoom::new(ZoomPhase::Started, 1.0, mx, my)),
                ]
            }
            Mode::Pinch { .. } | Mode::Waiting => Vec::new(),
        }
    }

    fn moved(&mut self, id: u64, x: f32, y: f32) -> Vec<MouseCall> {
        let Some(finger) = self.fingers.iter_mut().find(|f| f.0 == id) else {
            return Vec::new();
        };
        if (finger.1, finger.2) == (x, y) {
            return Vec::new();
        }
        (finger.1, finger.2) = (x, y);
        match self.mode {
            Mode::Mouse(f) if f == id => {
                self.clicks.moved(x, y);
                vec![MouseCall::Moved(x, y)]
            }
            Mode::Pinch { a, b, distance } if id == a || id == b => {
                let (Some(now), Some((mx, my))) = (self.distance(a, b), self.midpoint(a, b)) else {
                    return Vec::new();
                };
                self.mode = Mode::Pinch {
                    a,
                    b,
                    distance: now,
                };
                vec![MouseCall::Zoom(Zoom::new(
                    ZoomPhase::Changed,
                    now / distance,
                    mx,
                    my,
                ))]
            }
            _ => Vec::new(),
        }
    }

    /// Finger `id` lifted, or (`cancelled`) the system took its gesture over, e.g. a swipe from the
    /// screen's edge: then it wasn't meant for what is under it, and the press is cancelled.
    /// (GuitarPrompter releases it, which clicks.)
    fn ended(&mut self, id: u64, x: f32, y: f32, cancelled: bool) -> Vec<MouseCall> {
        let Some(index) = self.fingers.iter().position(|f| f.0 == id) else {
            return Vec::new();
        };
        self.fingers[index] = (id, x, y);
        let calls = match self.mode {
            Mode::Mouse(f) if f == id && cancelled => {
                self.mode = Mode::Idle;
                self.clicks.cancel();
                vec![MouseCall::Cancelled, MouseCall::Left]
            }
            Mode::Mouse(f) if f == id => {
                self.mode = Mode::Idle;
                self.lifted(x, y)
            }
            Mode::Pinch { a, b, .. } if id == a || id == b => {
                self.mode = Mode::Waiting;
                match self.midpoint(a, b) {
                    Some((mx, my)) => {
                        vec![MouseCall::Zoom(Zoom::new(ZoomPhase::Ended, 1.0, mx, my))]
                    }
                    None => Vec::new(),
                }
            }
            _ => Vec::new(),
        };
        self.fingers.remove(index);
        if self.fingers.is_empty() {
            self.mode = Mode::Idle;
        }
        calls
    }

    /// The finger that is the mouse lifted at `(x, y)`.
    fn lifted(&mut self, x: f32, y: f32) -> Vec<MouseCall> {
        self.clicks.moved(x, y);
        let click = self.clicks.release(MouseButton::Left);
        let held = self
            .down
            .take()
            .is_some_and(|(pressed, seen)| seen.duration_since(pressed) >= HOLD_TIME);
        match click {
            Some(click) if held => {
                // Not the first of a double click.
                self.clicks.cancel();
                vec![
                    MouseCall::Cancelled,
                    MouseCall::Left,
                    MouseCall::Moved(x, y),
                    button(MouseButton::Right, true, x, y),
                    button(MouseButton::Right, false, x, y),
                    MouseCall::Click(Click {
                        button: MouseButton::Right,
                        count: 1,
                        ..click
                    }),
                    MouseCall::Left,
                ]
            }
            click => {
                let mut calls = vec![button(MouseButton::Left, false, x, y)];
                calls.extend(click.map(MouseCall::Click));
                calls.push(MouseCall::Left);
                calls
            }
        }
    }

    fn position(&self, id: u64) -> Option<(f32, f32)> {
        self.fingers
            .iter()
            .find(|f| f.0 == id)
            .map(|&(_, x, y)| (x, y))
    }

    fn midpoint(&self, a: u64, b: u64) -> Option<(f32, f32)> {
        let (ax, ay) = self.position(a)?;
        let (bx, by) = self.position(b)?;
        Some(((ax + bx) / 2.0, (ay + by) / 2.0))
    }

    fn distance(&self, a: u64, b: u64) -> Option<f32> {
        let (ax, ay) = self.position(a)?;
        let (bx, by) = self.position(b)?;
        Some((bx - ax).hypot(by - ay).max(MIN_PINCH_DISTANCE))
    }
}

fn button(button: MouseButton, pressed: bool, x: f32, y: f32) -> MouseCall {
    MouseCall::Button {
        button,
        pressed,
        x,
        y,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use MouseCall::{Cancelled, Left};
    use TouchPhase::{Ended, Moved, Started};

    /// `TouchAsMouse` with a clock of its own, on a screen with a scale factor of 1.
    struct Screen {
        touch: TouchAsMouse,
        now: Instant,
    }

    impl Default for Screen {
        fn default() -> Self {
            Self {
                touch: TouchAsMouse::default(),
                now: Instant::now(),
            }
        }
    }

    impl Screen {
        fn touch(&mut self, id: u64, phase: TouchPhase, x: f32, y: f32) -> Vec<MouseCall> {
            self.touch.touch(id, phase, x, y, self.now, 1.0)
        }

        fn reset(&mut self) -> Vec<MouseCall> {
            self.touch.reset()
        }

        /// Time passes, with a frame every 10 ms.
        fn wait(&mut self, ms: u64) {
            for _ in 0..ms / 10 {
                self.now += Duration::from_millis(10);
                self.touch.still_down(self.now);
            }
        }

        /// Lifts finger 1 at `(x, y)`: the button and count of the click it makes.
        fn lift(&mut self, x: f32, y: f32) -> Option<(MouseButton, u32)> {
            self.touch(1, Ended, x, y)
                .iter()
                .find_map(|call| match call {
                    MouseCall::Click(click) => Some((click.button, click.count)),
                    _ => None,
                })
        }

        fn tap(&mut self, x: f32, y: f32) -> Option<(MouseButton, u32)> {
            self.touch(1, Started, x, y);
            self.wait(50);
            self.lift(x, y)
        }
    }

    fn press(x: f32, y: f32) -> MouseCall {
        button(MouseButton::Left, true, x, y)
    }

    fn release(x: f32, y: f32) -> MouseCall {
        button(MouseButton::Left, false, x, y)
    }

    fn click(button: MouseButton, x: f32, y: f32) -> MouseCall {
        MouseCall::Click(Click {
            button,
            count: 1,
            x,
            y,
        })
    }

    fn zoom(phase: ZoomPhase, factor: f32, x: f32, y: f32) -> MouseCall {
        MouseCall::Zoom(Zoom::new(phase, factor, x, y))
    }

    #[test]
    fn a_tap_moves_presses_releases_and_leaves() {
        let mut touch = Screen::default();
        assert_eq!(
            touch.touch(1, Started, 10.0, 20.0),
            vec![MouseCall::Moved(10.0, 20.0), press(10.0, 20.0)]
        );
        assert_eq!(
            touch.touch(1, Ended, 10.0, 20.0),
            vec![
                release(10.0, 20.0),
                click(MouseButton::Left, 10.0, 20.0),
                Left
            ]
        );
    }

    #[test]
    fn a_drag_moves_the_pointer() {
        let mut touch = Screen::default();
        touch.touch(1, Started, 10.0, 20.0);
        assert_eq!(
            touch.touch(1, Moved, 15.0, 30.0),
            vec![MouseCall::Moved(15.0, 30.0)]
        );
        assert_eq!(
            touch.touch(1, Ended, 16.0, 31.0),
            vec![release(16.0, 31.0), Left]
        );
    }

    #[test]
    fn a_touch_the_system_takes_over_is_cancelled() {
        let mut touch = Screen::default();
        touch.touch(1, Started, 10.0, 20.0);
        assert_eq!(
            touch.touch(1, TouchPhase::Cancelled, 12.0, 22.0),
            vec![Cancelled, Left]
        );
        assert!(touch.touch(1, Moved, 13.0, 23.0).is_empty());
        // In a pinch, it ends the pinch, as lifting does.
        touch.touch(1, Started, 0.0, 0.0);
        touch.touch(2, Started, 100.0, 0.0);
        assert_eq!(
            touch.touch(2, TouchPhase::Cancelled, 100.0, 0.0),
            vec![zoom(ZoomPhase::Ended, 1.0, 50.0, 0.0)]
        );
    }

    #[test]
    fn moves_and_ends_without_a_start_are_ignored() {
        let mut touch = Screen::default();
        assert!(touch.touch(1, Moved, 10.0, 20.0).is_empty());
        assert!(touch.touch(1, Ended, 10.0, 20.0).is_empty());
    }

    #[test]
    fn a_second_finger_cancels_the_press_and_starts_a_pinch() {
        let mut touch = Screen::default();
        touch.touch(1, Started, 100.0, 100.0);
        assert_eq!(
            touch.touch(2, Started, 200.0, 100.0),
            vec![Cancelled, Left, zoom(ZoomPhase::Started, 1.0, 150.0, 100.0)]
        );
    }

    #[test]
    fn spreading_zooms_in_and_closing_zooms_out_about_the_midpoint() {
        let mut touch = Screen::default();
        touch.touch(1, Started, 100.0, 100.0);
        touch.touch(2, Started, 200.0, 100.0);
        // 100 apart, then 200: twice as big, about the new midpoint.
        assert_eq!(
            touch.touch(2, Moved, 300.0, 100.0),
            vec![zoom(ZoomPhase::Changed, 2.0, 200.0, 100.0)]
        );
        // Then 50: a quarter.
        assert_eq!(
            touch.touch(1, Moved, 250.0, 100.0),
            vec![zoom(ZoomPhase::Changed, 0.25, 275.0, 100.0)]
        );
        // Unchanged positions send nothing.
        assert!(touch.touch(1, Moved, 250.0, 100.0).is_empty());
        assert_eq!(
            touch.touch(1, Ended, 250.0, 100.0),
            vec![zoom(ZoomPhase::Ended, 1.0, 275.0, 100.0)]
        );
    }

    #[test]
    fn the_product_of_the_steps_is_the_distance_ratio() {
        let mut touch = Screen::default();
        touch.touch(1, Started, 0.0, 0.0);
        touch.touch(2, Started, 100.0, 0.0);
        let mut total = 1.0;
        for step in 1..=10 {
            let x = 100.0 + step as f32 * 30.0;
            for call in touch.touch(2, Moved, x, step as f32 * 7.0) {
                if let MouseCall::Zoom(z) = call {
                    total *= z.factor;
                }
            }
        }
        let distance = 400.0f32.hypot(70.0);
        assert!((total - distance / 100.0).abs() < 1e-4, "{total}");
    }

    #[test]
    fn fingers_on_one_spot_do_not_divide_by_zero() {
        let mut touch = Screen::default();
        touch.touch(1, Started, 50.0, 50.0);
        touch.touch(2, Started, 50.0, 50.0);
        assert_eq!(
            touch.touch(2, Moved, 70.0, 50.0),
            vec![zoom(ZoomPhase::Changed, 2.0, 60.0, 50.0)]
        );
    }

    #[test]
    fn a_third_finger_is_ignored() {
        let mut touch = Screen::default();
        touch.touch(1, Started, 0.0, 0.0);
        touch.touch(2, Started, 100.0, 0.0);
        assert!(touch.touch(3, Started, 500.0, 500.0).is_empty());
        assert!(touch.touch(3, Moved, 600.0, 500.0).is_empty());
        assert!(touch.touch(3, Ended, 600.0, 500.0).is_empty());
        assert_eq!(
            touch.touch(2, Moved, 200.0, 0.0),
            vec![zoom(ZoomPhase::Changed, 2.0, 100.0, 0.0)]
        );
    }

    #[test]
    fn nothing_after_a_pinch_until_all_fingers_are_up() {
        let mut touch = Screen::default();
        touch.touch(1, Started, 0.0, 0.0);
        touch.touch(2, Started, 100.0, 0.0);
        touch.touch(1, Ended, 0.0, 0.0);
        // Finger 2 is still down: not the mouse.
        assert!(touch.touch(2, Moved, 150.0, 0.0).is_empty());
        assert!(touch.touch(3, Started, 70.0, 80.0).is_empty());
        assert!(touch.touch(2, Ended, 150.0, 0.0).is_empty());
        assert!(touch.touch(3, Ended, 70.0, 80.0).is_empty());
        // All up: the next finger is the mouse again.
        assert_eq!(
            touch.touch(4, Started, 70.0, 80.0),
            vec![MouseCall::Moved(70.0, 80.0), press(70.0, 80.0)]
        );
    }

    #[test]
    fn reset_ends_a_pinch_or_cancels_a_press() {
        let mut touch = Screen::default();
        assert!(touch.reset().is_empty());
        touch.touch(1, Started, 0.0, 0.0);
        assert_eq!(touch.reset(), vec![Cancelled, Left]);
        // The finger is forgotten: its end is ignored.
        assert!(touch.touch(1, Ended, 0.0, 0.0).is_empty());

        touch.touch(1, Started, 0.0, 0.0);
        touch.touch(2, Started, 100.0, 0.0);
        assert_eq!(touch.reset(), vec![zoom(ZoomPhase::Ended, 1.0, 50.0, 0.0)]);
        assert_eq!(
            touch.touch(3, Started, 5.0, 6.0),
            vec![MouseCall::Moved(5.0, 6.0), press(5.0, 6.0)]
        );
    }

    #[test]
    fn a_finger_held_still_is_a_right_click_when_it_lifts() {
        let mut touch = Screen::default();
        touch.touch(1, Started, 10.0, 20.0);
        touch.wait(500);
        // It may shake a little.
        assert_eq!(
            touch.touch(1, Moved, 13.0, 20.0),
            vec![MouseCall::Moved(13.0, 20.0)]
        );
        assert_eq!(
            touch.touch(1, Ended, 13.0, 20.0),
            vec![
                Cancelled,
                Left,
                MouseCall::Moved(13.0, 20.0),
                button(MouseButton::Right, true, 13.0, 20.0),
                button(MouseButton::Right, false, 13.0, 20.0),
                click(MouseButton::Right, 10.0, 20.0),
                Left
            ]
        );
    }

    #[test]
    fn a_finger_held_less_is_a_left_click() {
        let mut touch = Screen::default();
        touch.touch(1, Started, 10.0, 20.0);
        touch.wait(490);
        assert_eq!(touch.lift(10.0, 20.0), Some((MouseButton::Left, 1)));
    }

    #[test]
    fn a_finger_held_and_then_moved_drags_with_the_left_button() {
        let mut touch = Screen::default();
        touch.touch(1, Started, 10.0, 20.0);
        touch.wait(1000);
        assert_eq!(
            touch.touch(1, Moved, 19.0, 20.0),
            vec![MouseCall::Moved(19.0, 20.0)]
        );
        touch.wait(1000);
        // Back where it was: still a drag.
        touch.touch(1, Moved, 10.0, 20.0);
        assert_eq!(
            touch.touch(1, Ended, 10.0, 20.0),
            vec![release(10.0, 20.0), Left]
        );
    }

    #[test]
    fn a_tap_during_a_slow_frame_is_no_long_press() {
        let mut touch = Screen::default();
        touch.touch(1, Started, 10.0, 20.0);
        touch.wait(20);
        // The next frame takes long, and the finger lifts during it.
        touch.now += Duration::from_secs(2);
        assert_eq!(touch.lift(10.0, 20.0), Some((MouseButton::Left, 1)));
    }

    #[test]
    fn two_quick_taps_are_a_double_click() {
        let mut touch = Screen::default();
        let mut taps = [0, 100, 100, 1000].map(|pause| {
            touch.wait(pause);
            // Fingers don't hit the same spot twice.
            touch.tap(100.0 + pause as f32 / 5.0, 100.0).unwrap().1
        });
        assert_eq!(taps, [1, 2, 1, 1]);
        // Two places.
        touch.wait(1000);
        taps[0] = touch.tap(100.0, 100.0).unwrap().1;
        taps[1] = touch.tap(125.0, 100.0).unwrap().1;
        assert_eq!(taps[..2], [1, 1]);
    }

    #[test]
    fn a_long_press_is_no_part_of_a_double_click() {
        let mut touch = Screen::default();
        touch.tap(10.0, 10.0);
        touch.touch(1, Started, 10.0, 10.0);
        touch.wait(600);
        assert_eq!(touch.lift(10.0, 10.0), Some((MouseButton::Right, 1)));
        assert_eq!(touch.tap(10.0, 10.0), Some((MouseButton::Left, 1)));
    }

    #[test]
    fn a_pinch_a_cancel_and_a_suspend_make_no_click() {
        let mut touch = Screen::default();
        let single = Some((MouseButton::Left, 1));
        for held in [0, 1000] {
            touch.wait(1000);
            assert_eq!(touch.tap(10.0, 10.0), single);
            touch.touch(1, Started, 10.0, 10.0);
            touch.wait(held);
            touch.touch(2, Started, 90.0, 10.0);
            assert_eq!(touch.lift(10.0, 10.0), None);
            assert!(touch.touch(2, Ended, 90.0, 10.0).is_empty());
            // Not the second of two either.
            assert_eq!(touch.tap(10.0, 10.0), single);

            touch.touch(1, Started, 10.0, 10.0);
            touch.wait(held);
            assert_eq!(
                touch.touch(1, TouchPhase::Cancelled, 10.0, 10.0),
                vec![Cancelled, Left]
            );
            assert_eq!(touch.tap(10.0, 10.0), single);

            touch.touch(1, Started, 10.0, 10.0);
            touch.wait(held);
            assert_eq!(touch.reset(), vec![Cancelled, Left]);
            assert_eq!(touch.tap(10.0, 10.0), single);
        }
    }
}
