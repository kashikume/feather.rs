//! Clicks: what a press turned out to be once it is released (`FeatherApp::on_click`), for the
//! mouse and, through `touch.rs`, for a finger.
//!
//! As in Windows, a click is told at once, without waiting for a second one, and the second of a
//! double click is told as such. Unlike Windows' messages, which make the second *press* the
//! double click, it is told when that press is released: until then it can become a drag.

use std::time::{Duration, Instant};

use winit::event::MouseButton;

/// A press released without having been dragged (`FeatherApp::on_click`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Click {
    /// The button. A finger is the left one, or the right one when it was held
    /// (`touch::HOLD_TIME`).
    pub button: MouseButton,
    /// 1, or 2 for a double click: the second of two clicks close in time and place. The first
    /// was told as 1, and a third is a 1 again.
    pub count: u32,
    /// Where it was pressed, in window pixels.
    pub x: f32,
    pub y: f32,
}

/// What counts as a click and as a double one. Distances are in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClickRules {
    /// A press that moved further than this is a drag.
    pub slop: f32,
    /// The most time between the two presses of a double click.
    pub double_time: Duration,
    /// How far the second press may be from the first, across and down.
    pub double_distance: (f32, f32),
}

impl ClickRules {
    /// For a mouse, in a window with this `scale_factor`. On Windows, the double click's time
    /// and distance are the user's settings.
    pub fn mouse(scale_factor: f32) -> Self {
        let distance = 4.0 * scale_factor;
        #[cfg(windows)]
        let (double_time, double_distance) = windows_double_click();
        #[cfg(not(windows))]
        let (double_time, double_distance) = (Duration::from_millis(500), (distance, distance));
        Self {
            slop: distance,
            double_time,
            double_distance,
        }
    }

    /// For a finger, on a screen with this `scale_factor`.
    pub fn touch(scale_factor: f32) -> Self {
        let distance = 24.0 * scale_factor;
        Self {
            slop: 8.0 * scale_factor,
            double_time: Duration::from_millis(400),
            double_distance: (distance, distance),
        }
    }
}

/// The user's double click settings: its time, and how far to each side of the first press the
/// second may be.
#[cfg(windows)]
fn windows_double_click() -> (Duration, (f32, f32)) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXDOUBLECLK, SM_CYDOUBLECLK,
    };
    unsafe {
        (
            Duration::from_millis(GetDoubleClickTime().into()),
            // The sizes of a rectangle around the first press.
            (
                GetSystemMetrics(SM_CXDOUBLECLK) as f32 / 2.0,
                GetSystemMetrics(SM_CYDOUBLECLK) as f32 / 2.0,
            ),
        )
    }
}

/// A button that is down.
#[derive(Clone, Copy, Debug)]
struct Press {
    click: Click,
    time: Instant,
    slop: f32,
    /// It moved too far to be a click, even if it came back.
    dragged: bool,
}

/// Finds the clicks in presses, moves and releases.
#[derive(Debug, Default)]
pub struct Clicks {
    presses: Vec<Press>,
    /// The last press, if it was a single click and no other came after it.
    last: Option<Press>,
}

impl Clicks {
    /// `button` went down at `(x, y)`.
    pub fn press(&mut self, button: MouseButton, x: f32, y: f32, now: Instant, rules: &ClickRules) {
        // Pressed again without a release: that was lost.
        self.presses.retain(|p| p.click.button != button);
        let double = self.last.take().is_some_and(|last| {
            last.click.button == button
                && self.presses.is_empty()
                && now.saturating_duration_since(last.time) <= rules.double_time
                && (x - last.click.x).abs() <= rules.double_distance.0
                && (y - last.click.y).abs() <= rules.double_distance.1
        });
        let count = if double { 2 } else { 1 };
        self.presses.push(Press {
            click: Click {
                button,
                count,
                x,
                y,
            },
            time: now,
            slop: rules.slop,
            dragged: false,
        });
    }

    /// The pointer moved to `(x, y)`.
    pub fn moved(&mut self, x: f32, y: f32) {
        for press in &mut self.presses {
            press.dragged |= (x - press.click.x).hypot(y - press.click.y) > press.slop;
        }
    }

    /// `button` was released: the click it makes, if it does.
    pub fn release(&mut self, button: MouseButton) -> Option<Click> {
        let index = self.presses.iter().position(|p| p.click.button == button)?;
        let press = self.presses.remove(index);
        if press.dragged {
            return None;
        }
        self.last = (press.click.count == 1 && self.presses.is_empty()).then_some(press);
        Some(press.click)
    }

    /// The presses are cancelled: they make no clicks, nor halves of a double one.
    pub fn cancel(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use MouseButton::{Left, Right};

    const RULES: ClickRules = ClickRules {
        slop: 4.0,
        double_time: Duration::from_millis(500),
        double_distance: (2.0, 3.0),
    };

    /// Presses and releases with the times given in milliseconds.
    struct Mouse {
        clicks: Clicks,
        start: Instant,
    }

    impl Mouse {
        fn new() -> Self {
            Self {
                clicks: Clicks::default(),
                start: Instant::now(),
            }
        }

        fn press(&mut self, button: MouseButton, ms: u64, x: f32, y: f32) {
            let now = self.start + Duration::from_millis(ms);
            self.clicks.press(button, x, y, now, &RULES);
        }

        /// The count of the click that a press and release make; 0 if they make none.
        fn click(&mut self, button: MouseButton, ms: u64, x: f32, y: f32) -> u32 {
            self.press(button, ms, x, y);
            self.clicks.release(button).map_or(0, |c| c.count)
        }
    }

    #[test]
    fn a_click_is_told_where_it_was_pressed() {
        let mut mouse = Mouse::new();
        mouse.press(Right, 0, 10.0, 20.0);
        mouse.clicks.moved(13.0, 20.0);
        let click = Click {
            button: Right,
            count: 1,
            x: 10.0,
            y: 20.0,
        };
        assert_eq!(mouse.clicks.release(Right), Some(click));
        assert_eq!(mouse.clicks.release(Right), None);
    }

    #[test]
    fn the_second_of_two_quick_clicks_is_double_and_the_third_is_not() {
        let mut mouse = Mouse::new();
        let counts = [0, 200, 400, 600].map(|ms| mouse.click(Left, ms, 10.0, 10.0));
        assert_eq!(counts, [1, 2, 1, 2]);
    }

    #[test]
    fn clicks_too_late_or_too_far_apart_are_single() {
        for (ms, x, y, count) in [
            (500, 10.0, 10.0, 2),
            (501, 10.0, 10.0, 1),
            (100, 12.0, 13.0, 2),
            (100, 12.5, 10.0, 1),
            (100, 10.0, 6.5, 1),
        ] {
            let mut mouse = Mouse::new();
            mouse.click(Left, 0, 10.0, 10.0);
            assert_eq!(mouse.click(Left, ms, x, y), count, "{ms} ms, {x}, {y}");
        }
        // One that was too late can be the first of two.
        let mut mouse = Mouse::new();
        let counts = [0, 600, 800].map(|ms| mouse.click(Left, ms, 10.0, 10.0));
        assert_eq!(counts, [1, 1, 2]);
    }

    #[test]
    fn a_drag_is_no_click_even_if_it_comes_back() {
        let mut mouse = Mouse::new();
        mouse.click(Left, 0, 10.0, 10.0);
        mouse.press(Left, 100, 10.0, 10.0);
        mouse.clicks.moved(15.0, 10.0);
        mouse.clicks.moved(10.0, 10.0);
        assert_eq!(mouse.clicks.release(Left), None);
        // Nor is it the first of two.
        assert_eq!(mouse.click(Left, 200, 10.0, 10.0), 1);
    }

    #[test]
    fn another_button_between_two_clicks_makes_them_single() {
        let mut mouse = Mouse::new();
        let counts = [(Left, 0), (Right, 100), (Left, 200)]
            .map(|(button, ms)| mouse.click(button, ms, 10.0, 10.0));
        assert_eq!(counts, [1, 1, 1]);
    }

    #[test]
    fn two_buttons_at_once_click_on_their_own() {
        let mut mouse = Mouse::new();
        mouse.press(Left, 0, 10.0, 10.0);
        mouse.press(Right, 50, 10.0, 10.0);
        assert_eq!(mouse.clicks.release(Left).unwrap().count, 1);
        // With the other still down, it isn't a double one.
        assert_eq!(mouse.click(Left, 100, 10.0, 10.0), 1);
        assert_eq!(mouse.clicks.release(Right).unwrap().button, Right);
    }

    #[test]
    fn a_cancelled_press_is_no_click() {
        let mut mouse = Mouse::new();
        mouse.click(Left, 0, 10.0, 10.0);
        mouse.press(Left, 100, 10.0, 10.0);
        mouse.clicks.cancel();
        assert_eq!(mouse.clicks.release(Left), None);
        assert_eq!(mouse.click(Left, 200, 10.0, 10.0), 1);
    }

    #[test]
    fn the_rules_grow_with_the_scale() {
        assert_eq!(ClickRules::mouse(1.5).slop, 6.0);
        assert_eq!(ClickRules::touch(3.0).slop, 24.0);
        assert!(ClickRules::mouse(1.0).double_time > Duration::ZERO);
        assert!(ClickRules::mouse(1.0).double_distance.0 > 0.0);
    }
}
