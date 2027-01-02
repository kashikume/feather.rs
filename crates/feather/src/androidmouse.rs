//! A mouse connected to an Android device, passed to the app as on Windows: every button, the
//! wheel, and moving without a button.
//!
//! winit 0.30 makes a touch of every mouse press on Android, without its button, and drops the
//! rest. So the activity takes the mouse's events before winit sees them and hands them to
//! `event` (through a native method, on its own thread), which queues them and wakes the
//! engine's loop; the loop turns them into `PointerCall`s (`AndroidMouse`) and makes the calls
//! it makes for a mouse on Windows.
//!
//! Nothing here uses Android's types, so it is built and tested on every platform.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use winit::event::MouseButton;

/// `MotionEvent.ACTION_CANCEL`.
const ACTION_CANCEL: i32 = 3;
/// `MotionEvent.ACTION_SCROLL`.
const ACTION_SCROLL: i32 = 8;
/// `MotionEvent.ACTION_HOVER_EXIT`.
const ACTION_HOVER_EXIT: i32 = 10;

/// `MotionEvent.BUTTON_*` and what the app is told. `BUTTON_BACK` isn't here: Android also
/// makes "back" of it, which leaves the app.
const BUTTONS: [(i32, MouseButton); 4] = [
    (1, MouseButton::Left),
    (2, MouseButton::Right),
    (4, MouseButton::Middle),
    (16, MouseButton::Forward),
];
const BUTTON_PRIMARY: i32 = 1;

/// How long after the pointer's exit the app is told it left. Android also reports an exit
/// right before a button goes down, which isn't one.
const LEAVE_DELAY: Duration = Duration::from_millis(50);

/// An Android `MotionEvent` of a mouse (see `event`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AndroidMouseEvent {
    pub action: i32,
    pub buttons: i32,
    pub x: f32,
    pub y: f32,
    pub scroll_x: f32,
    pub scroll_y: f32,
}

impl AndroidMouseEvent {
    /// Whether the system took the mouse away: what is released now isn't clicked.
    pub(crate) fn is_cancel(&self) -> bool {
        self.action == ACTION_CANCEL
    }
}

static QUEUE: Mutex<Vec<AndroidMouseEvent>> = Mutex::new(Vec::new());

/// Takes a mouse's `MotionEvent` from the activity: `getActionMasked()`, `getButtonState()`,
/// its place and, of a scroll, its `AXIS_HSCROLL` and `AXIS_VSCROLL`. Can be called from any thread.
///
/// The place is in pixels from the top left corner of the surface the engine draws on. An activity's
/// `dispatchTouchEvent` and `dispatchGenericMotionEvent` get it from the corner of the window, which
/// has a frame e.g. in DeX: take the place of GameActivity's `mSurfaceView` in the window
/// (`getLocationInWindow`) off `getX()` and `getY()`.
///
/// The activity must not pass the event on, or winit makes a touch of it as well.
pub fn event(action: i32, buttons: i32, x: f32, y: f32, scroll_x: f32, scroll_y: f32) {
    QUEUE.lock().unwrap().push(AndroidMouseEvent {
        action,
        buttons,
        x,
        y,
        scroll_x,
        scroll_y,
    });
    crate::app::wake_loop();
}

/// The events queued since the last call, oldest first.
pub(crate) fn take_events() -> Vec<AndroidMouseEvent> {
    std::mem::take(&mut *QUEUE.lock().unwrap())
}

/// What the mouse did, in `FeatherApp` calls; buttons and the wheel are at the last `Moved`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PointerCall {
    /// `on_mouse_moved(x, y)`.
    Moved(f32, f32),
    /// `on_mouse_button(button, pressed, ..)`.
    Button { button: MouseButton, pressed: bool },
    /// `on_mouse_wheel(x, y, ..)`, and `on_zoom`.
    Wheel(f32, f32),
    /// `on_mouse_cancelled()`.
    Cancelled,
    /// `on_mouse_left()`.
    Left,
}

/// Turns the mouse's events into calls.
///
/// Presses and releases come from the buttons down, compared with those of the event before,
/// not from the event's action: Android reports one press in two events, and a second button
/// in another way than the first.
#[derive(Debug, Default)]
pub(crate) struct AndroidMouse {
    /// The buttons down (`MotionEvent.BUTTON_*`).
    buttons: i32,
    /// Where the pointer is, while it is over the window.
    position: Option<(f32, f32)>,
    /// When the pointer went out, until the app is told or it is back.
    exited: Option<Instant>,
}

impl AndroidMouse {
    pub fn event(&mut self, event: &AndroidMouseEvent, now: Instant) -> Vec<PointerCall> {
        match event.action {
            ACTION_CANCEL => return self.reset(),
            ACTION_HOVER_EXIT => {
                self.exited = Some(now);
                return Vec::new();
            }
            _ => self.exited = None,
        }
        let mut calls = Vec::new();
        let position = (event.x, event.y);
        if self.position != Some(position) {
            self.position = Some(position);
            calls.push(PointerCall::Moved(position.0, position.1));
        }
        for (bit, button) in BUTTONS {
            let pressed = event.buttons & bit != 0;
            if pressed != (self.buttons & bit != 0) {
                calls.push(PointerCall::Button { button, pressed });
            }
        }
        self.buttons = event.buttons;
        if event.action == ACTION_SCROLL {
            calls.push(PointerCall::Wheel(event.scroll_x, event.scroll_y));
        }
        calls
    }

    /// Tells that the pointer left, once it has been out for `LEAVE_DELAY`.
    pub fn tick(&mut self, now: Instant) -> Option<PointerCall> {
        let exited = self.exited?;
        if now.duration_since(exited) < LEAVE_DELAY {
            return None;
        }
        self.exited = None;
        self.position.take().map(|_| PointerCall::Left)
    }

    /// When `tick` has something to do, if nothing comes before.
    pub fn leaves_at(&self) -> Option<Instant> {
        self.exited.map(|at| at + LEAVE_DELAY)
    }

    /// Whether a button is down.
    pub fn is_down(&self) -> bool {
        self.buttons != 0
    }

    /// Lets everything go (the system took the mouse away, the app is suspended, or a finger
    /// touches the screen): the left
    /// button's press is cancelled, the other buttons are released, the pointer leaves.
    pub fn reset(&mut self) -> Vec<PointerCall> {
        let mut calls = Vec::new();
        for (bit, button) in BUTTONS {
            if self.buttons & bit == 0 {
                continue;
            }
            calls.push(if bit == BUTTON_PRIMARY {
                PointerCall::Cancelled
            } else {
                PointerCall::Button {
                    button,
                    pressed: false,
                }
            });
        }
        if self.position.is_some() {
            calls.push(PointerCall::Left);
        }
        *self = Self::default();
        calls
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOWN: i32 = 0;
    const UP: i32 = 1;
    const MOVE: i32 = 2;
    const HOVER_MOVE: i32 = 7;
    const HOVER_ENTER: i32 = 9;
    const BUTTON_PRESS: i32 = 11;
    const BUTTON_RELEASE: i32 = 12;

    fn at(action: i32, buttons: i32, x: f32, y: f32) -> AndroidMouseEvent {
        AndroidMouseEvent {
            action,
            buttons,
            x,
            y,
            scroll_x: 0.0,
            scroll_y: 0.0,
        }
    }

    fn button(button: MouseButton, pressed: bool) -> PointerCall {
        PointerCall::Button { button, pressed }
    }

    /// The calls for `events`, all at once.
    fn calls(mouse: &mut AndroidMouse, events: &[AndroidMouseEvent]) -> Vec<PointerCall> {
        let now = Instant::now();
        events.iter().flat_map(|e| mouse.event(e, now)).collect()
    }

    #[test]
    fn every_button_is_passed_once_though_reported_twice() {
        for (bit, name) in BUTTONS {
            let mut mouse = AndroidMouse::default();
            let made = calls(
                &mut mouse,
                &[
                    at(HOVER_ENTER, 0, 5.0, 6.0),
                    at(ACTION_HOVER_EXIT, 0, 5.0, 6.0),
                    at(DOWN, bit, 5.0, 6.0),
                    at(BUTTON_PRESS, bit, 5.0, 6.0),
                    at(MOVE, bit, 7.0, 8.0),
                    at(BUTTON_RELEASE, 0, 7.0, 8.0),
                    at(UP, 0, 7.0, 8.0),
                    at(HOVER_ENTER, 0, 7.0, 8.0),
                ],
            );
            assert_eq!(
                made,
                [
                    PointerCall::Moved(5.0, 6.0),
                    button(name, true),
                    PointerCall::Moved(7.0, 8.0),
                    button(name, false),
                ]
            );
        }
    }

    #[test]
    fn two_buttons_go_down_and_up_on_their_own() {
        let mut mouse = AndroidMouse::default();
        let made = calls(
            &mut mouse,
            &[
                at(DOWN, 1, 1.0, 1.0),
                at(MOVE, 3, 1.0, 1.0),
                at(BUTTON_PRESS, 3, 1.0, 1.0),
                at(BUTTON_RELEASE, 2, 1.0, 1.0),
                at(UP, 0, 1.0, 1.0),
            ],
        );
        assert_eq!(
            made,
            [
                PointerCall::Moved(1.0, 1.0),
                button(MouseButton::Left, true),
                button(MouseButton::Right, true),
                button(MouseButton::Left, false),
                button(MouseButton::Right, false),
            ]
        );
    }

    #[test]
    fn the_side_back_button_is_left_to_android() {
        let mut mouse = AndroidMouse::default();
        calls(&mut mouse, &[at(HOVER_ENTER, 0, 1.0, 1.0)]);
        assert!(calls(&mut mouse, &[at(DOWN, 8, 1.0, 1.0), at(UP, 0, 1.0, 1.0)]).is_empty());
    }

    #[test]
    fn a_down_without_buttons_is_no_press() {
        // A touchpad's two-finger scroll comes as a drag with no button.
        let mut mouse = AndroidMouse::default();
        assert_eq!(
            calls(&mut mouse, &[at(DOWN, 0, 1.0, 1.0), at(UP, 0, 1.0, 1.0)]),
            [PointerCall::Moved(1.0, 1.0)]
        );
    }

    #[test]
    fn leaving_is_told_after_a_delay_and_once() {
        let mut mouse = AndroidMouse::default();
        let start = Instant::now();
        mouse.event(&at(HOVER_MOVE, 0, 1.0, 1.0), start);
        assert!(mouse
            .event(&at(ACTION_HOVER_EXIT, 0, 1.0, 1.0), start)
            .is_empty());
        assert_eq!(mouse.tick(start), None);
        assert_eq!(mouse.tick(start + LEAVE_DELAY), Some(PointerCall::Left));
        assert_eq!(mouse.tick(start + 2 * LEAVE_DELAY), None);
        // Back at the same place: a move again.
        assert_eq!(
            mouse.event(&at(HOVER_ENTER, 0, 1.0, 1.0), start),
            [PointerCall::Moved(1.0, 1.0)]
        );
    }

    #[test]
    fn an_exit_before_a_press_is_not_leaving() {
        let mut mouse = AndroidMouse::default();
        let start = Instant::now();
        mouse.event(&at(HOVER_MOVE, 0, 1.0, 1.0), start);
        mouse.event(&at(ACTION_HOVER_EXIT, 0, 1.0, 1.0), start);
        // The loop may run between the two.
        assert_eq!(mouse.tick(start + Duration::from_millis(5)), None);
        mouse.event(&at(DOWN, 1, 1.0, 1.0), start + Duration::from_millis(6));
        assert_eq!(mouse.tick(start + 2 * LEAVE_DELAY), None);
    }

    #[test]
    fn the_wheel_moves_the_pointer_first() {
        let mut mouse = AndroidMouse::default();
        let scroll = AndroidMouseEvent {
            scroll_x: -1.0,
            scroll_y: 2.0,
            ..at(ACTION_SCROLL, 0, 3.0, 4.0)
        };
        assert_eq!(
            calls(&mut mouse, &[scroll, scroll]),
            [
                PointerCall::Moved(3.0, 4.0),
                PointerCall::Wheel(-1.0, 2.0),
                PointerCall::Wheel(-1.0, 2.0),
            ]
        );
    }

    #[test]
    fn a_cancel_lets_everything_go() {
        let mut mouse = AndroidMouse::default();
        calls(&mut mouse, &[at(DOWN, 3, 1.0, 1.0)]);
        assert_eq!(
            calls(&mut mouse, &[at(ACTION_CANCEL, 0, 1.0, 1.0)]),
            [
                PointerCall::Cancelled,
                button(MouseButton::Right, false),
                PointerCall::Left,
            ]
        );
        assert!(mouse.reset().is_empty());
    }

    #[test]
    fn an_exit_after_letting_go_says_nothing_more() {
        // A finger took over; Android's exit of the mouse comes after its touch.
        let mut mouse = AndroidMouse::default();
        let start = Instant::now();
        mouse.event(&at(HOVER_MOVE, 0, 1.0, 1.0), start);
        assert_eq!(mouse.reset(), [PointerCall::Left]);
        mouse.event(&at(ACTION_HOVER_EXIT, 0, 1.0, 1.0), start);
        assert_eq!(mouse.tick(start + LEAVE_DELAY), None);
    }
}
