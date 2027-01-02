//! What an app is told of the screen its window is on (`FeatherApp::on_display_changed`): how
//! large a density-independent pixel is, which part of the window nothing covers, and whether the
//! window covers the screen.
//!
//! Nothing here uses a platform's types, so it is built and tested on every platform. Android's
//! values come through `androiddisplay.rs`.

/// How far something reaches into the window from each of its edges, in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Insets {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

/// The screen the window is on (`FeatherApp::on_display_changed`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Display {
    /// Window pixels per density-independent pixel (dp): 1.0 at 96 dpi on Windows (100 %
    /// scaling) and at 160 dpi on Android. A touch target of 48 dp is `48.0 * scale_factor`
    /// pixels wide.
    pub scale_factor: f32,
    /// How far the camera cutout, the screen's rounded corners and the system bars that are
    /// shown reach into the window, in the pixels of `FeatherApp::on_resized`: what is kept
    /// inside is seen whole. The rectangle's own corners are inside the rounded ones too. All
    /// zero on Windows.
    pub safe_area: Insets,
    /// Whether the window covers its screen, without a frame: by `app::set_full_screen`, or
    /// Alt+Enter on Windows. Not when it is only maximized. On Android, whether the app has
    /// the screen for itself: not in a window, as in DeX, nor in a split screen.
    pub full_screen: bool,
}

impl Default for Display {
    fn default() -> Self {
        Self {
            scale_factor: 1.0,
            safe_area: Insets::default(),
            full_screen: cfg!(target_os = "android"),
        }
    }
}

/// The radii of the window's rounded corners, in pixels; 0 for a square one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CornerRadii {
    pub top_left: u32,
    pub top_right: u32,
    pub bottom_right: u32,
    pub bottom_left: u32,
}

impl Insets {
    /// These insets (a cutout's, the bars') made larger where needed, so that the corners of the
    /// rectangle they leave are inside the rounded corners `radii` too.
    ///
    /// A corner nothing else has moved goes in by about 0.29 of the radius from both edges, where
    /// the diagonal meets the arc. Where one edge is farther in already, the other has to move
    /// less, or not at all.
    pub fn clear_corners(self, radii: CornerRadii) -> Self {
        let Self {
            mut left,
            mut top,
            mut right,
            mut bottom,
        } = self;
        let mut corners = [
            (radii.top_left, false, false),
            (radii.top_right, true, false),
            (radii.bottom_right, true, true),
            (radii.bottom_left, false, true),
        ];
        // The largest first: what it moves helps the smaller ones beside it, which then need
        // less. The other way round, an edge could end up farther in than any corner needs.
        corners.sort_by_key(|&(radius, ..)| std::cmp::Reverse(radius));
        for (radius, at_right, at_bottom) in corners {
            let x = if at_right { &mut right } else { &mut left };
            let y = if at_bottom { &mut bottom } else { &mut top };
            (*x, *y) = clear_corner(*x, *y, radius);
        }
        Self {
            left,
            top,
            right,
            bottom,
        }
    }
}

/// Where the corner of a rectangle has to be, so that a rounded corner of `radius` doesn't cut it:
/// its distances from the two edges, which are `x` and `y` without the rounding.
fn clear_corner(x: u32, y: u32, radius: u32) -> (u32, u32) {
    // The distance from one edge at which the arc is met, `along` the other.
    let arc = |along: u32| {
        let (r, d) = (f64::from(radius), f64::from(radius - along));
        (r - (r * r - d * d).sqrt()).ceil() as u32
    };
    if x >= radius || y >= radius || y >= arc(x) {
        return (x, y);
    }
    let diagonal = (f64::from(radius) * (1.0 - std::f64::consts::FRAC_1_SQRT_2)).ceil() as u32;
    if x > diagonal {
        (x, arc(x))
    } else if y > diagonal {
        (arc(y), y)
    } else {
        (diagonal, diagonal)
    }
}

/// Notices when what the app was told is no longer so.
#[derive(Debug, Default)]
pub(crate) struct DisplayWatch {
    told: Option<Display>,
}

impl DisplayWatch {
    /// Whether the app has to be told of `now`: the first time, and when a value changed. It
    /// counts as told then.
    pub fn changed(&mut self, now: Display) -> bool {
        self.told.replace(now) != Some(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn insets(left: u32, top: u32, right: u32, bottom: u32) -> Insets {
        Insets {
            left,
            top,
            right,
            bottom,
        }
    }

    fn radii(top_left: u32, top_right: u32, bottom_right: u32, bottom_left: u32) -> CornerRadii {
        CornerRadii {
            top_left,
            top_right,
            bottom_right,
            bottom_left,
        }
    }

    /// Whether the corner at `x`, `y` from the edges is inside the arc of `radius`.
    fn is_clear(x: u32, y: u32, radius: u32) -> bool {
        let (x, y, r) = (i64::from(x), i64::from(y), i64::from(radius));
        x >= r || y >= r || (r - x).pow(2) + (r - y).pow(2) <= r * r
    }

    fn all_clear(i: Insets, r: CornerRadii) -> bool {
        is_clear(i.left, i.top, r.top_left)
            && is_clear(i.right, i.top, r.top_right)
            && is_clear(i.right, i.bottom, r.bottom_right)
            && is_clear(i.left, i.bottom, r.bottom_left)
    }

    #[test]
    fn square_corners_change_nothing() {
        for i in [insets(0, 0, 0, 0), insets(90, 0, 0, 24)] {
            assert_eq!(i.clear_corners(CornerRadii::default()), i);
        }
    }

    #[test]
    fn equal_corners_move_every_edge_by_less_than_a_third_of_the_radius() {
        let safe = Insets::default().clear_corners(radii(100, 100, 100, 100));
        assert_eq!(safe, insets(30, 30, 30, 30));
    }

    #[test]
    fn different_corners_move_only_their_edges() {
        let only_one = Insets::default().clear_corners(radii(100, 0, 0, 0));
        assert_eq!(only_one, insets(30, 30, 0, 0));
        // The bottom left corner needs less at the bottom, as the top left one moved the left.
        // At 30 from the left its arc of 50 is 5 from the bottom: 50 - sqrt(50^2 - 20^2) = 4.2.
        let two = Insets::default().clear_corners(radii(100, 0, 0, 50));
        assert_eq!(two, insets(30, 30, 0, 5));
        // Whichever of them comes first.
        let two = Insets::default().clear_corners(radii(50, 0, 0, 100));
        assert_eq!(two, insets(30, 5, 0, 30));
    }

    #[test]
    fn a_cutout_on_one_side_helps_its_corners() {
        // Past the whole radius: the corners at the right alone move the top and the bottom.
        let corners = radii(100, 100, 100, 100);
        assert_eq!(
            insets(120, 0, 0, 0).clear_corners(corners),
            insets(120, 30, 30, 30)
        );
        // Without corners at the right, the top and the bottom stay,
        assert_eq!(
            insets(120, 0, 0, 0).clear_corners(radii(100, 0, 0, 100)),
            insets(120, 0, 0, 0)
        );
        // or move by less: 100 - sqrt(100^2 - 80^2) = 40 is beyond the diagonal, at 40 it is 20.
        assert_eq!(
            insets(40, 0, 0, 0).clear_corners(radii(100, 0, 0, 100)),
            insets(40, 20, 0, 20)
        );
        // The same at the top.
        assert_eq!(
            insets(0, 40, 0, 0).clear_corners(radii(100, 100, 0, 0)),
            insets(20, 40, 20, 0)
        );
    }

    #[test]
    fn corners_are_cleared_and_no_edge_goes_back_or_too_far() {
        let sizes = [0, 1, 7, 40, 99, 115, 300];
        for (k, left) in sizes.into_iter().enumerate() {
            for top in sizes {
                for a in sizes {
                    for b in sizes {
                        let before = insets(left, top, sizes[(k + 3) % 7], 0);
                        let corners = radii(a, b, sizes[(k + 1) % 7], a / 2);
                        let after = before.clear_corners(corners);
                        assert!(
                            all_clear(after, corners),
                            "{before:?} {corners:?}: {after:?}"
                        );
                        let edges = [
                            (before.left, after.left, a),
                            (before.top, after.top, a.max(b)),
                            (before.right, after.right, b.max(corners.bottom_right)),
                            (before.bottom, after.bottom, corners.bottom_right.max(a / 2)),
                        ];
                        for (before, after, radius) in edges {
                            let most = (f64::from(radius) * 0.2929).ceil() as u32;
                            assert!(after >= before && after <= before.max(most));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn an_unchanged_display_is_told_once() {
        let mut watch = DisplayWatch::default();
        let display = Display::default();
        assert!(watch.changed(display));
        assert!(!watch.changed(display));
        let scaled = Display {
            scale_factor: 1.5,
            ..display
        };
        assert!(watch.changed(scaled));
        assert!(!watch.changed(scaled));
        // The cutout moves to the other side, at the same scale.
        for safe_area in [insets(90, 0, 0, 0), insets(0, 0, 90, 0)] {
            let turned = Display {
                safe_area,
                ..scaled
            };
            assert!(watch.changed(turned));
            assert!(!watch.changed(turned));
        }
        assert!(watch.changed(display));
        let full_screen = Display {
            full_screen: !display.full_screen,
            ..display
        };
        assert!(watch.changed(full_screen));
        assert!(!watch.changed(full_screen));
    }
}
