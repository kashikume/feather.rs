//! What scrolling areas have in common: a view, a position, scrollbars, and how they are moved.
//!
//! The hud does the rest (`hud.rs`): it decides whether a press becomes a scroll, and moves the
//! areas by finger, by wheel and, after a finger let go, by themselves.

use std::collections::VecDeque;

use anyhow::Result;
use feather::featherapp::PointerKind;

use crate::rect::Rect;
use crate::scrollbar::Scrollbar;
use crate::widget::{position_transform, EventContext, LayoutContext, Visibility, Widget};

/// Content larger than its view by less than this (UI units) fits: a rounding error.
const FITS: f32 = 0.01;
/// How fast a finger lets go is taken from this last part of its way, in seconds.
const SPEED_TIME: f64 = 0.08;
/// A frame that comes later than this after the one before, in seconds, comes after a rest.
const LONGEST_FRAME: f64 = 0.1;
/// How long before the first frame after a rest the press that ended it is taken to have been.
const USUAL_FRAME: f64 = 1.0 / 60.0;
/// A finger that was this slow for this long (seconds) before it let go stood still.
const STILL_TIME: f64 = 0.04;
/// The slowest speed a fling begins with, and the one it ends at, in UI units a second.
const MIN_START_SPEED: f32 = 50.0;
const END_SPEED: f32 = 20.0;
const MAX_SPEED: f32 = 10_000.0;

/// Which pointer scrolls an area by dragging its content.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DragScroll {
    /// A finger. A mouse has the wheel and the scrollbar, and what it drags is for other things.
    #[default]
    Touch,
    /// A finger and a mouse.
    Always,
    /// None: only the wheel and the scrollbars.
    Never,
}

/// Across or down, as an index into what is kept for both.
pub(crate) const X: usize = 0;
pub(crate) const Y: usize = 1;

/// A scrollbar of an area: not a widget of the hud, but a part of the area.
struct Bar {
    bar: Scrollbar,
    /// The node its own are under, once laid out.
    node: Option<usize>,
    shown: bool,
}

/// An area moving on after the finger let go: ever slower, by a formula of the time alone, so it
/// goes as far at any frame rate.
#[derive(Clone, Copy, Debug)]
struct Fling {
    /// When it began, and its speed then, in UI units a second.
    start: f64,
    speed: [f32; 2],
    /// The time in which it gets slower by a factor of e.
    time_constant: f64,
    /// How long it lasts, and up to which time it was followed, both in seconds from `start`.
    duration: f64,
    followed: f64,
}

impl Fling {
    /// How far it goes between two times, as a part of its speed.
    fn way(&self, from: f64, to: f64) -> f32 {
        let gone = |t: f64| -(-t / self.time_constant).exp_m1();
        (self.time_constant * (gone(to) - gone(from))) as f32
    }
}

/// The scrolling part of a widget that shows a part of something larger (`ScrollArea`,
/// `ScrollGrid`, or an app's own, see `Widget::as_scroll`): where it is, and how it is moved.
///
/// The position is how far the content is moved left and up, in UI units: `(0, 0)` shows its top
/// left corner, `max_position` its bottom right one.
pub struct Scroll {
    /// Which ways it scrolls: across, down.
    axes: [bool; 2],
    position: [f32; 2],
    max: [f32; 2],
    view: Rect,
    bars: [Option<Bar>; 2],
    drag: DragScroll,
    drag_distance: f32,
    fling_time: f32,
    wheel_step: f32,
    fling: Option<Fling>,
    /// What to bring into view at the next layout, in the content's units.
    show: Option<Rect>,
    /// The position the app knows, and whether it set the one there is now.
    known: [f32; 2],
    set_by_app: bool,
    /// Whether the app hears when it moves.
    reports: bool,
}

impl Scroll {
    /// For an area that scrolls across, down or both.
    pub fn new(horizontal: bool, vertical: bool) -> Self {
        Self {
            axes: [horizontal, vertical],
            position: [0.0; 2],
            max: [0.0; 2],
            view: Rect::default(),
            bars: [None, None],
            drag: DragScroll::default(),
            drag_distance: 12.0,
            fling_time: 0.4,
            wheel_step: 60.0,
            fling: None,
            show: None,
            known: [0.0; 2],
            set_by_app: false,
            reports: true,
        }
    }

    /// How far the content is moved left and up.
    pub fn position(&self) -> (f32, f32) {
        (self.position[X], self.position[Y])
    }

    /// The largest position, as of the last layout: zero in a direction where everything fits.
    pub fn max_position(&self) -> (f32, f32) {
        (self.max[X], self.max[Y])
    }

    /// Moves to a position; the next layout keeps it in range, so it can be set before the first
    /// one. Ends a fling. Not reported as an event.
    pub fn set_position(&mut self, x: f32, y: f32) {
        self.fling = None;
        self.show = None;
        self.position = [x, y];
        self.set_by_app = true;
    }

    /// Scrolls at the next layout just so far that `rect`, in UI units from the content's top left
    /// corner, is in view; if it is larger than the view, its top left part. Ends a fling. Not
    /// reported as an event.
    pub fn show(&mut self, rect: Rect) {
        self.fling = None;
        self.show = Some(rect);
    }

    /// The part of the area its content is seen in (all but the scrollbars), in the hud's units,
    /// as of the last layout.
    pub fn view(&self) -> Rect {
        self.view
    }

    /// Whether the area moves by itself, after a finger let go.
    pub fn is_flinging(&self) -> bool {
        self.fling.is_some()
    }

    /// Whether there is anything to scroll to.
    pub fn can_scroll(&self) -> bool {
        self.max[X] > 0.0 || self.max[Y] > 0.0
    }

    /// Which pointer scrolls by dragging (default: a finger only).
    pub fn set_drag(&mut self, drag: DragScroll) {
        self.drag = drag;
    }

    /// How far a finger must move, in UI units, before a press becomes a scroll (default 12).
    pub fn set_drag_distance(&mut self, distance: f32) {
        self.drag_distance = distance.max(0.0);
    }

    /// How long the area goes on after a finger let go: the time, in seconds, in which it gets
    /// slower by a factor of e (default 0.4). It goes as far as it would at its first speed in
    /// this time. With zero it stops at once.
    pub fn set_fling_time(&mut self, seconds: f32) {
        self.fling_time = seconds.max(0.0);
    }

    /// How far a line of the wheel scrolls, in UI units (default 60).
    pub fn set_wheel_step(&mut self, step: f32) {
        self.wheel_step = step;
    }

    /// The scrollbar at the right edge; `None`: none. Its size across is the one it was given
    /// (`Widget::with_size`), its range and value are the area's. It takes space only when there
    /// is something to scroll (`Visibility::Automatic`).
    pub fn set_vertical_bar(&mut self, bar: Option<Scrollbar>) {
        self.set_bar(Y, bar);
    }

    /// The scrollbar at the bottom edge; see `set_vertical_bar`.
    pub fn set_horizontal_bar(&mut self, bar: Option<Scrollbar>) {
        self.set_bar(X, bar);
    }

    /// Only before the first layout, as the bar's nodes stay with it.
    fn set_bar(&mut self, axis: usize, bar: Option<Scrollbar>) {
        self.bars[axis] = bar.map(|bar| Bar {
            bar,
            node: None,
            shown: false,
        });
    }

    pub fn vertical_bar(&self) -> Option<&Scrollbar> {
        self.bars[Y].as_ref().map(|b| &b.bar)
    }

    pub fn horizontal_bar(&self) -> Option<&Scrollbar> {
        self.bars[X].as_ref().map(|b| &b.bar)
    }

    /// Whether dragging with `kind` scrolls.
    pub(crate) fn drags(&self, kind: PointerKind) -> bool {
        match self.drag {
            DragScroll::Touch => kind == PointerKind::Touch,
            DragScroll::Always => true,
            DragScroll::Never => false,
        }
    }

    pub(crate) fn drag_distance(&self) -> f32 {
        self.drag_distance
    }

    /// Whether there is anything to scroll to along `axis`.
    pub(crate) fn has_room(&self, axis: usize) -> bool {
        self.max[axis] > 0.0
    }

    /// Whether the position can change by something with `delta`'s sign.
    pub(crate) fn can_move(&self, axis: usize, delta: f32) -> bool {
        (delta < 0.0 && self.position[axis] > 0.0)
            || (delta > 0.0 && self.position[axis] < self.max[axis])
    }

    /// Whether `(x, y)` is on one of the scrollbars.
    pub(crate) fn is_on_bar(&self, x: f32, y: f32) -> bool {
        self.bar_at(x, y).is_some()
    }

    fn bar_at(&self, x: f32, y: f32) -> Option<usize> {
        [X, Y].into_iter().find(|&axis| {
            let bar = self.bars[axis].as_ref();
            bar.is_some_and(|b| b.shown && b.bar.base().rect().contains(x, y))
        })
    }

    /// Changes the position by `delta`, as far as there is room.
    pub(crate) fn move_by(&mut self, delta: [f32; 2]) {
        for (axis, delta) in delta.into_iter().enumerate() {
            self.move_to(axis, self.position[axis] + delta);
        }
    }

    fn move_to(&mut self, axis: usize, position: f32) {
        self.position[axis] = position.clamp(0.0, self.max[axis]);
    }

    /// Moves down or up to `y`, so that what is in view stays there though the content changed. Not
    /// by less than what counts as a rounding error.
    pub(crate) fn keep_at(&mut self, y: f32) {
        if (self.position[Y] - y).abs() > FITS {
            self.position[Y] = y;
        }
    }

    /// How far to move so that `rect` (in the hud's units, as of the last layout) is in view; zero if
    /// it is.
    pub(crate) fn way_to(&self, rect: Rect) -> [f32; 2] {
        let spans = [
            (rect.left - self.view.left, rect.width(), self.view.width()),
            (rect.top - self.view.top, rect.height(), self.view.height()),
        ];
        [X, Y].map(|axis| {
            let (start, size, view) = spans[axis];
            let position = self.position[axis];
            let start = start + position;
            let to = showing(position, start, start + size, view).clamp(0.0, self.max[axis]);
            let way = to - position;
            if way.abs() > FITS {
                way
            } else {
                0.0
            }
        })
    }

    /// How far a turn of the wheel with the pointer at `(x, y)` moves, across and down. With
    /// `sideways`, a wheel that turns up and down scrolls an area that only goes across.
    pub(crate) fn wheel(&self, lines: [f32; 2], x: f32, y: f32, sideways: bool) -> [f32; 2] {
        let mut lines = lines;
        let across = self.bar_at(x, y) == Some(X) || (sideways && !self.has_room(Y));
        if across && lines[X] == 0.0 {
            lines.swap(X, Y);
        }
        lines.map(|l| l * self.wheel_step)
    }

    pub(crate) fn stop(&mut self) {
        self.fling = None;
    }

    /// A finger let go at `release`, after it was at `samples`; the content goes on with it.
    pub(crate) fn start_fling(&mut self, samples: &Samples, release: [f32; 2]) {
        self.fling = None;
        let Some((mut speed, mut start)) = samples.speed(release) else {
            return;
        };
        // The content moves with the finger, so the position goes the other way.
        for (axis, speed) in speed.iter_mut().enumerate() {
            *speed = if self.can_move(axis, -*speed) {
                -*speed
            } else {
                0.0
            };
        }
        let fast = speed[X].hypot(speed[Y]);
        if self.fling_time <= 0.0 || fast < MIN_START_SPEED {
            return;
        }
        if fast > MAX_SPEED {
            speed = speed.map(|s| s * MAX_SPEED / fast);
        }
        let fast = fast.min(MAX_SPEED);
        // The way since the last frame is gone already.
        if let Some((_, last)) = samples.last() {
            let gone = [X, Y].map(|a| (last[a] - release[a]) * speed[a] / fast);
            start += ((gone[X] + gone[Y]) / fast).clamp(0.0, STILL_TIME as f32) as f64;
        }
        let time_constant = self.fling_time as f64;
        self.fling = Some(Fling {
            start,
            speed,
            time_constant,
            duration: time_constant * (fast / END_SPEED).ln() as f64,
            followed: 0.0,
        });
    }

    /// Follows the fling to `time`. It ends when it is slow or at the content's end.
    pub(crate) fn follow_fling(&mut self, time: f64) {
        let Some(mut fling) = self.fling else {
            return;
        };
        let now = (time - fling.start).clamp(fling.followed, fling.duration);
        let way = fling.way(fling.followed, now);
        fling.followed = now;
        self.move_by(fling.speed.map(|s| s * way));
        for axis in [X, Y] {
            if !self.can_move(axis, fling.speed[axis]) {
                fling.speed[axis] = 0.0;
            }
        }
        let ended = now >= fling.duration || fling.speed == [0.0; 2];
        self.fling = (!ended).then_some(fling);
    }

    /// Whether the app hears of positions (default: yes). Not for an area it doesn't know of.
    pub(crate) fn set_reports(&mut self, reports: bool) {
        self.reports = reports;
    }

    pub(crate) fn reports(&self) -> bool {
        self.reports
    }

    /// The new position, if the app should hear of it.
    pub(crate) fn take_moved(&mut self) -> Option<(f32, f32)> {
        let moved = self.position != self.known;
        self.known = self.position;
        (moved && !self.set_by_app).then_some(self.position())
    }

    /// First step of a layout: finds the view in `rect` and the range, for content as large as
    /// `size` says for a view's width and height. A scrollbar makes the view smaller, which may
    /// make the other one necessary, or the content higher; it never makes one unnecessary.
    pub fn fit(&mut self, rect: Rect, size: impl Fn(f32, f32) -> (f32, f32)) {
        let mut shown = [X, Y].map(|axis| {
            let visibility = self.bars[axis].as_ref().map(|b| b.bar.base().visibility());
            matches!(
                visibility,
                Some(Visibility::Visible | Visibility::Invisible)
            )
        });
        loop {
            let mut view = rect;
            if let (true, Some(bar)) = (shown[Y], &self.bars[Y]) {
                view.right = (rect.right - bar.bar.base().width()).max(rect.left);
            }
            if let (true, Some(bar)) = (shown[X], &self.bars[X]) {
                view.bottom = (rect.bottom - bar.bar.base().height()).max(rect.top);
            }
            let (width, height) = size(view.width(), view.height());
            let over = [width - view.width(), height - view.height()];
            self.view = view;
            self.max = [X, Y].map(|axis| {
                if self.axes[axis] && over[axis] > FITS {
                    over[axis]
                } else {
                    0.0
                }
            });
            let needed = [X, Y].map(|axis| {
                let bar = self.bars[axis].as_ref().map(|b| b.bar.base().visibility());
                shown[axis] || self.max[axis] > 0.0 && bar.is_some_and(|v| v != Visibility::Gone)
            });
            if needed == shown {
                break;
            }
            shown = needed;
        }
        for (bar, shown) in self.bars.iter_mut().zip(shown) {
            if let Some(bar) = bar {
                bar.shown = shown;
            }
        }
    }

    /// Second step of a layout: brings what was asked for into view, keeps the position in range
    /// and places the scrollbars. `rect` is the area's.
    pub fn settle(&mut self, rect: Rect, cx: &mut LayoutContext) -> Result<()> {
        if let Some(show) = self.show.take() {
            let spans = [
                (show.left, show.right, self.view.width()),
                (show.top, show.bottom, self.view.height()),
            ];
            for (position, (start, end, view)) in self.position.iter_mut().zip(spans) {
                *position = showing(*position, start, end, view);
            }
            self.set_by_app = true;
        }
        self.move_by([0.0; 2]);

        let view = self.view;
        for axis in [X, Y] {
            let (max, position) = (self.max[axis], self.position[axis]);
            let Some(bar) = &mut self.bars[axis] else {
                continue;
            };
            let (place, page) = if axis == X {
                let place = Rect::new(view.left, view.bottom, view.right, rect.bottom);
                (place, view.width())
            } else {
                let place = Rect::new(view.right, view.top, rect.right, view.bottom);
                (place, view.height())
            };
            bar.bar.base_mut().set_rect(place);
            bar.bar.set_range(0.0, max as f64);
            bar.bar.set_page(page as f64);
            bar.bar.set_value(position as f64);
            let node = match bar.node {
                Some(node) => node,
                None => {
                    let anchor = cx.anchor();
                    *bar.node.insert(cx.scene().create_node(None, anchor)?)
                }
            };
            let drawn = bar.shown && bar.bar.base().default_is_visible();
            cx.scene()
                .get_node_mut(node)
                .expect("the bar's node is under the area's")
                .set_visible(drawn);
            bar.shown = drawn;
            if drawn {
                let (x, y) = (place.left - rect.left, place.top - rect.top);
                cx.set_transform(node, position_transform(x, y, 0.0))?;
                let mut part = LayoutContext {
                    scene: cx.scene,
                    anchor: node,
                    square: cx.square,
                    store: cx.store,
                    asked: Default::default(),
                };
                bar.bar.arrange(&mut part)?;
            }
        }
        Ok(())
    }

    /// Calls `f` with the bar along `axis`, and moves to where it was moved.
    fn with_bar(
        &mut self,
        axis: usize,
        cx: &mut EventContext,
        f: impl FnOnce(&mut Scrollbar, &mut EventContext) -> Result<()>,
    ) -> Result<()> {
        let Some(Bar {
            bar,
            node: Some(node),
            ..
        }) = &mut self.bars[axis]
        else {
            return Ok(());
        };
        // The bar tells of its value; the area tells of its position instead.
        let mut events = Vec::new();
        let mut part = EventContext {
            scene: &mut *cx.scene,
            anchor: *node,
            id: cx.id,
            rect: bar.base().rect(),
            clip: cx.clip,
            events: &mut events,
            relayout: &mut *cx.relayout,
            keep_press: &mut *cx.keep_press,
        };
        f(bar, &mut part)?;
        if !events.is_empty() {
            let value = bar.value() as f32;
            self.fling = None;
            self.move_to(axis, value);
        }
        Ok(())
    }

    /// A scrolling widget passes its mouse calls on to these: they work the scrollbars. (The
    /// content is dragged by the hud.)
    pub fn mouse_move(&mut self, x: f32, y: f32, cx: &mut EventContext) -> Result<()> {
        for axis in [X, Y] {
            self.with_bar(axis, cx, |bar, cx| bar.mouse_move(x, y, cx))?;
        }
        Ok(())
    }

    pub fn mouse_down(&mut self, x: f32, y: f32, cx: &mut EventContext) -> Result<bool> {
        let Some(axis) = self.bar_at(x, y) else {
            return Ok(false);
        };
        self.fling = None;
        self.with_bar(axis, cx, |bar, cx| bar.mouse_down(x, y, cx).map(|_| ()))?;
        Ok(true)
    }

    pub fn mouse_drag(&mut self, x: f32, y: f32, cx: &mut EventContext) -> Result<()> {
        for axis in [X, Y] {
            self.with_bar(axis, cx, |bar, cx| bar.mouse_drag(x, y, cx))?;
        }
        Ok(())
    }

    pub fn mouse_up(&mut self, x: f32, y: f32, cx: &mut EventContext) -> Result<()> {
        for axis in [X, Y] {
            self.with_bar(axis, cx, |bar, cx| bar.mouse_up(x, y, cx))?;
        }
        Ok(())
    }

    pub fn mouse_cancel(&mut self, cx: &mut EventContext) -> Result<()> {
        for axis in [X, Y] {
            self.with_bar(axis, cx, |bar, cx| bar.mouse_cancel(cx))?;
        }
        Ok(())
    }

    /// Called by the hud once the layout is done: what the app set is in range now.
    pub(crate) fn laid_out(&mut self) {
        self.set_by_app = false;
    }
}

/// The position nearest to `position` that shows `start..end` in a view of size `view`; its beginning
/// if it doesn't fit.
fn showing(position: f32, start: f32, end: f32, view: f32) -> f32 {
    position.max(end - view).min(start)
}

/// Where a finger was at the last frames' times, to know how fast it lets go. Moves come between
/// frames, without a time; the frames' times are as even as the display.
#[derive(Debug, Default)]
pub(crate) struct Samples(VecDeque<(f64, [f32; 2])>);

impl Samples {
    pub(crate) fn add(&mut self, time: f64, at: [f32; 2]) {
        self.0.push_back((time, at));
        // One from before the time looked at has to stay, to know where the finger was then.
        while self.0.len() > 2 && self.0[1].0 < time - SPEED_TIME {
            self.0.pop_front();
        }
    }

    /// For the first frame after a press, at `time`: a press has the time of the frame before it,
    /// which may be long ago if nothing was drawn meanwhile (`FeatherApp::next_frame`). Then it was
    /// about a refresh ago.
    pub(crate) fn begin_near(&mut self, time: f64) {
        if let [only] = self.0.make_contiguous() {
            if time - only.0 > LONGEST_FRAME {
                only.0 = time - USUAL_FRAME;
            }
        }
    }

    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }

    fn last(&self) -> Option<(f64, [f32; 2])> {
        self.0.back().copied()
    }

    /// Where the finger was at `time`, between two samples; the first one's time and place if it
    /// wasn't down yet.
    fn at(&self, time: f64) -> Option<(f64, [f32; 2])> {
        let after = self.0.iter().position(|s| s.0 >= time)?;
        let (t1, p1) = self.0[after];
        if after == 0 {
            return Some((t1, p1));
        }
        let (t0, p0) = self.0[after - 1];
        let part = ((time - t0) / (t1 - t0)) as f32;
        Some((time, [X, Y].map(|a| p0[a] + (p1[a] - p0[a]) * part)))
    }

    /// The speed of a finger that lets go at `release`, and the time it is from. `None` if it
    /// stood still, or wasn't down for a frame.
    fn speed(&self, release: [f32; 2]) -> Option<([f32; 2], f64)> {
        let (end, last) = self.last()?;
        let over = |time: f64, to: [f32; 2]| {
            let (start, from) = self.at(end - time)?;
            let time = (end - start) as f32;
            (time > 0.0).then(|| [X, Y].map(|a| (to[a] - from[a]) / time))
        };
        let recent = over(STILL_TIME, release)?;
        if recent[X].hypot(recent[Y]) < MIN_START_SPEED {
            return None;
        }
        Some((over(SPEED_TIME, last)?, end))
    }
}

/// The `Widget` methods every scrolling widget has, with its fields `base` and `scroll`.
macro_rules! scrolling_widget {
    () => {
        fn base(&self) -> &WidgetBase {
            &self.base
        }

        fn base_mut(&mut self) -> &mut WidgetBase {
            &mut self.base
        }

        fn as_scroll(&self) -> Option<&Scroll> {
            Some(&self.scroll)
        }

        fn as_scroll_mut(&mut self) -> Option<&mut Scroll> {
            Some(&mut self.scroll)
        }

        fn mouse_move(&mut self, x: f32, y: f32, cx: &mut EventContext) -> Result<()> {
            self.scroll.mouse_move(x, y, cx)
        }

        fn mouse_down(&mut self, x: f32, y: f32, cx: &mut EventContext) -> Result<bool> {
            self.scroll.mouse_down(x, y, cx)
        }

        fn mouse_drag(&mut self, x: f32, y: f32, cx: &mut EventContext) -> Result<()> {
            self.scroll.mouse_drag(x, y, cx)
        }

        fn mouse_up(&mut self, x: f32, y: f32, cx: &mut EventContext) -> Result<()> {
            self.scroll.mouse_up(x, y, cx)
        }

        fn mouse_cancel(&mut self, cx: &mut EventContext) -> Result<()> {
            self.scroll.mouse_cancel(cx)
        }
    };
}
pub(crate) use scrolling_widget;

/// The `Scroll` settings as builder methods, and access to it, for a widget with a field
/// `scroll`.
macro_rules! scrolling_builder {
    () => {
        /// Where it is and how it is moved.
        pub fn scroll(&self) -> &Scroll {
            &self.scroll
        }

        pub fn scroll_mut(&mut self) -> &mut Scroll {
            &mut self.scroll
        }

        /// The scrollbar at the right edge (`Scroll::set_vertical_bar`).
        pub fn vertical_bar(mut self, bar: Scrollbar) -> Self {
            self.scroll.set_vertical_bar(Some(bar));
            self
        }

        /// Which pointer scrolls by dragging (`Scroll::set_drag`).
        pub fn drag(mut self, drag: DragScroll) -> Self {
            self.scroll.set_drag(drag);
            self
        }

        /// How far a finger moves before it scrolls (`Scroll::set_drag_distance`).
        pub fn drag_distance(mut self, distance: f32) -> Self {
            self.scroll.set_drag_distance(distance);
            self
        }

        /// How far a line of the wheel scrolls (`Scroll::set_wheel_step`).
        pub fn wheel_step(mut self, step: f32) -> Self {
            self.scroll.set_wheel_step(step);
            self
        }
    };
}
pub(crate) use scrolling_builder;
