//! What only the activity knows of the screen on Android: the part of the window nothing covers
//! (`Display::safe_area`), its density once that has changed, and whether the app is in a window
//! (`Display::full_screen`).
//!
//! winit 0.30 doesn't pass on that the window's insets changed, and its scale factor stays what it
//! was at the start: GameActivity's native code reads the density from the asset manager the
//! activity had then, and Android gives the activity another one when the density changes. Of being
//! in a window, as in DeX, or in a split screen it tells nothing. So the activity hands all of it to
//! the functions here (through native methods, on its own thread), which keep it and wake the
//! engine's loop; the loop tells the app. It may come before the engine exists, or after its first
//! frame.
//!
//! Nothing here uses Android's types, so it is built on every platform; elsewhere nobody calls
//! these functions, and nothing is known.

use std::sync::Mutex;

use crate::display::{CornerRadii, Insets};

/// The density at which a density-independent pixel is a pixel (`DisplayMetrics.DENSITY_DEFAULT`).
const DENSITY_DEFAULT: f32 = 160.0;

/// What the activity said last.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Known {
    /// The rounded corners included.
    safe_area: Insets,
    scale_factor: Option<f32>,
    multi_window: bool,
}

static KNOWN: Mutex<Known> = Mutex::new(Known {
    safe_area: Insets {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    },
    scale_factor: None,
    multi_window: false,
});

/// Takes the window's insets from the activity, in pixels: on each edge (left, top, right, bottom)
/// the larger of the display cutout's and the visible system bars', and the radii of the rounded
/// corners (top left, top right, bottom right, bottom left), 0 for none. Can be called from any
/// thread, at any time, also with the values of the last call.
pub fn set_insets(edges: [i32; 4], radii: [i32; 4]) {
    let [left, top, right, bottom] = edges.map(|v| v.max(0) as u32);
    let [top_left, top_right, bottom_right, bottom_left] = radii.map(|v| v.max(0) as u32);
    let insets = Insets {
        left,
        top,
        right,
        bottom,
    };
    let safe_area = insets.clear_corners(CornerRadii {
        top_left,
        top_right,
        bottom_right,
        bottom_left,
    });
    log::debug!("Insets {edges:?}, corner radii {radii:?}: {safe_area:?}");
    change(|known| known.safe_area = safe_area);
}

/// Takes the screen's density from the activity, when its configuration changed
/// (`Configuration.densityDpi`). Can be called from any thread. An unknown one (0) is ignored.
pub fn set_density(dpi: i32) {
    if dpi > 0 {
        change(|known| known.scale_factor = Some(dpi as f32 / DENSITY_DEFAULT));
    }
}

/// Takes from the activity whether it shares the screen: in a window, as in DeX, or in a split
/// screen (`Activity.isInMultiWindowMode`), at the start and when it changes. Can be called from any
/// thread. Until it is, the app is taken to be in full screen.
pub fn set_multi_window(on: bool) {
    change(|known| known.multi_window = on);
}

/// Changes what is known, and wakes the loop if it is something else then.
fn change(change: impl FnOnce(&mut Known)) {
    let changed = {
        let mut known = KNOWN.lock().unwrap();
        let before = *known;
        change(&mut known);
        *known != before
    };
    if changed {
        crate::app::wake_loop();
    }
}

/// The latest insets, the rounded corners included.
pub(crate) fn safe_area() -> Insets {
    KNOWN.lock().unwrap().safe_area
}

/// The latest scale factor, if the activity has told one; until then winit's is right.
pub(crate) fn scale_factor() -> Option<f32> {
    KNOWN.lock().unwrap().scale_factor
}

/// Whether the app has the whole screen, as far as the activity has told.
pub(crate) fn full_screen() -> bool {
    !KNOWN.lock().unwrap().multi_window
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_in_a_window_is_not_in_full_screen() {
        // An activity that doesn't tell.
        assert!(full_screen());
        set_multi_window(true);
        assert!(!full_screen());
        set_multi_window(false);
        assert!(full_screen());
    }
}
