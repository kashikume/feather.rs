use anyhow::Result;

use crate::rect::Rect;
use crate::scroll::{scrolling_builder, scrolling_widget, DragScroll, Scroll};
use crate::scrollbar::Scrollbar;
use crate::widget::{EventContext, LayoutContext, Widget, WidgetBase, WidgetId};

/// A view of a widget that may be larger than it, moved by finger, wheel and scrollbars.
///
/// The widget is as large as it prefers to be (`WidgetBase::width` and `height`, with its
/// margins), and at least as large as the view; in a direction the area doesn't scroll, exactly as
/// large as the view. It is cut at the view's edges, for the mouse too.
///
/// The whole widget is laid out whenever something changes, also what is out of view. For a long
/// list use `ScrollGrid`.
///
/// Everything about the position and the moving is in its `Scroll`. To let it fling, call
/// `Hud::advance` every frame.
pub struct ScrollArea {
    base: WidgetBase,
    scroll: Scroll,
    /// Which ways it scrolls: across, down.
    axes: (bool, bool),
    content: Option<WidgetId>,
}

impl ScrollArea {
    /// Scrolls up and down.
    pub fn vertical(content: impl Into<WidgetId>) -> Self {
        Self::new(content.into(), false, true)
    }

    /// Scrolls left and right.
    pub fn horizontal(content: impl Into<WidgetId>) -> Self {
        Self::new(content.into(), true, false)
    }

    /// Scrolls both ways.
    pub fn both(content: impl Into<WidgetId>) -> Self {
        Self::new(content.into(), true, true)
    }

    fn new(content: WidgetId, horizontal: bool, vertical: bool) -> Self {
        Self {
            base: WidgetBase::new(),
            scroll: Scroll::new(horizontal, vertical),
            axes: (horizontal, vertical),
            content: Some(content),
        }
    }

    scrolling_builder!();

    /// The scrollbar at the bottom edge (`Scroll::set_horizontal_bar`).
    pub fn horizontal_bar(mut self, bar: Scrollbar) -> Self {
        self.scroll.set_horizontal_bar(Some(bar));
        self
    }

    pub fn content(&self) -> Option<WidgetId> {
        self.content
    }

    /// Shows another widget. The position stays, as far as it is in range.
    pub fn set_content(&mut self, content: Option<WidgetId>) {
        self.content = content;
    }
}

impl Widget for ScrollArea {
    scrolling_widget!();

    fn children(&self) -> Vec<WidgetId> {
        self.content.into_iter().collect()
    }

    fn arrange(&mut self, cx: &mut LayoutContext) -> Result<Vec<(WidgetId, Rect)>> {
        let content = self.content.and_then(|id| cx.widget(id));
        let (width, height) = match content {
            Some(w) if w.takes_space() => (w.base().outer_width(), w.base().outer_height()),
            _ => (0.0, 0.0),
        };
        let axes = self.axes;
        let size = |view_width: f32, view_height: f32| {
            let along = |scrolls: bool, size: f32, view: f32| {
                if scrolls {
                    size.max(view)
                } else {
                    view
                }
            };
            (
                along(axes.0, width, view_width),
                along(axes.1, height, view_height),
            )
        };
        let rect = self.base.rect();
        self.scroll.fit(rect, size);
        self.scroll.settle(rect, cx)?;
        let view = self.scroll.view();
        let (width, height) = size(view.width(), view.height());
        let (x, y) = self.scroll.position();
        let place = Rect::from_size(view.left - x, view.top - y, width, height);
        Ok(self.content.map(|id| (id, place)).into_iter().collect())
    }
}
