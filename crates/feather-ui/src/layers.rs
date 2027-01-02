//! What is above the root: popups and modal dialogs.

use anyhow::{bail, Result};

use crate::hud::Hud;
use crate::menus::MenuPlace;
use crate::rect::Rect;
use crate::widget::{quad_transform, UiEvent, WidgetId};

/// How far each layer is in front of the one below. What belongs to it, with the frame around the
/// focused widget, has depths of less than half of it.
const LAYER_Z: f32 = 20.0;
/// What a dialog dims the layers below with is this far behind the dialog.
const DIM_Z: f32 = -9.0;
/// A popup larger than the room for it by less than this (UI units) fits: a rounding error.
pub(crate) const FITS: f32 = 0.01;

/// A handle to an open popup or dialog. None is ever used again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LayerId(u32);

/// Where a popup opens. It is moved, or goes to the other side, where there is no room.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PopupPlace {
    /// With its top left corner at a point, in UI units (window pixels divided by `Hud::scale`).
    At(f32, f32),
    /// Under a widget, from its left edge on. The popup belongs to the widget, here and below: it goes
    /// where that goes, and closes when that is out of view, hidden or removed.
    Below(WidgetId),
    /// Over a widget, from its left edge on.
    Above(WidgetId),
    /// To the right of a widget, from its top edge down, as a submenu.
    RightOf(WidgetId),
    LeftOf(WidgetId),
}

impl PopupPlace {
    pub(crate) fn widget(self) -> Option<WidgetId> {
        match self {
            Self::At(..) => None,
            Self::Below(id) | Self::Above(id) | Self::RightOf(id) | Self::LeftOf(id) => Some(id),
        }
    }

    /// Where something of a size goes in `area`; `beside` is the widget's rectangle, or the point.
    pub(crate) fn place(self, beside: Rect, (width, height): (f32, f32), area: Rect) -> Rect {
        let (x, y) = (
            (beside.left, beside.right, width, area.left, area.right),
            (beside.top, beside.bottom, height, area.top, area.bottom),
        );
        // Beyond the end or before the start of the widget.
        let after = |(start, end, size, min, max)| span(end, start - size, size, min, max);
        let before = |(start, end, size, min, max)| span(start - size, end, size, min, max);
        // From the widget's start on.
        let along = |(start, _, size, min, max)| span(start, start, size, min, max);
        let (left, top) = match self {
            Self::At(..) => (after(x), after(y)),
            Self::Below(_) => (along(x), after(y)),
            Self::Above(_) => (along(x), before(y)),
            Self::RightOf(_) => (after(x), along(y)),
            Self::LeftOf(_) => (before(x), along(y)),
        };
        Rect::from_size(left, top, width, height)
    }
}

/// Where something of `size` begins in `min..max`: at `wanted`, else at `other`, else as near to
/// `wanted` as it is inside.
fn span(wanted: f32, other: f32, size: f32, min: f32, max: f32) -> f32 {
    let fits = |start: f32| start >= min - FITS && start + size <= max + FITS;
    if !fits(wanted) && fits(other) {
        other
    } else {
        wanted.min(max - size).max(min)
    }
}

/// Who closed a layer (`UiEvent::LayerClosed`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClosedBy {
    /// Esc, `Hud::close_top` or a click outside.
    User,
    /// `Hud::close_layer`, or the popup's widget is gone, or the layer's own was removed.
    App,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Kind {
    Popup(PopupPlace),
    /// A level of a menu, which is a popup too.
    Menu(MenuPlace),
    Dialog {
        /// The node of what dims the layers below.
        dim: Option<usize>,
    },
}

/// An open popup or dialog.
#[derive(Debug)]
pub(crate) struct Layer {
    pub(crate) id: LayerId,
    content: WidgetId,
    kind: Kind,
    /// Who had the focus when it opened, and gets it back.
    focus_before: Option<WidgetId>,
    /// The user can't close it, only ask to.
    asks: bool,
    /// As of the last layout, its widget is gone.
    lost: bool,
    /// The app doesn't know of it: no event tells that it closed.
    pub(crate) quiet: bool,
}

impl Layer {
    fn is_popup(&self) -> bool {
        !matches!(self.kind, Kind::Dialog { .. })
    }
}

/// Popups and dialogs: layers above the root.
impl Hud {
    /// Opens a popup that shows `content`, usually a layout, above everything else. It is as large as
    /// that prefers to be, and smaller, and then cut, only if it is larger than the window or the area of
    /// `set_layer_area`.
    ///
    /// A click outside closes it and does nothing else. While it is open, what is behind gets no mouse
    /// input and no focus; but a popup opened from another one leaves that one usable, and a click there
    /// closes the new one. Keys the popup doesn't use are still the app's shortcuts.
    ///
    /// It belongs to the layer its widget is in: popups open above that one close. At a point, it
    /// belongs to the top layer.
    ///
    /// The app is told when it closes (`UiEvent::LayerClosed`). `content` then is still in the hud, to be
    /// opened again or removed.
    pub fn open_popup(
        &mut self,
        content: impl Into<WidgetId>,
        place: PopupPlace,
    ) -> Result<LayerId> {
        let content = self.check_content(content.into())?;
        if let Some(beside) = place.widget() {
            self.close_above(beside)?;
        }
        self.open(content, Kind::Popup(place))
    }

    /// Closes the popups above the layer `beside` is in, for one that belongs to it.
    pub(crate) fn close_above(&mut self, beside: WidgetId) -> Result<()> {
        self.update()?;
        let Some(widget) = self.store.get(beside) else {
            bail!("the popup's widget {beside:?} isn't in the hud");
        };
        let below = widget.base().layer();
        while let Some(top) = self.layers.last() {
            if Some(top.id) == below || !top.is_popup() {
                break;
            }
            self.close_at(self.layers.len() - 1, ClosedBy::App)?;
        }
        Ok(())
    }

    /// Opens a modal dialog that shows `content` in the middle of the window, or of the area of
    /// `set_layer_area`, above everything else. What is behind is covered with `dim`, a material that
    /// lets it through.
    ///
    /// While it is open the hud takes all input: nothing behind it gets any, and no key is a shortcut of
    /// the app's. A click outside doesn't close it, Esc does (`set_ask_to_close`). `set_focus` says which
    /// of its widgets has the focus first; without it none has.
    pub fn open_dialog(
        &mut self,
        content: impl Into<WidgetId>,
        dim: Option<usize>,
    ) -> Result<LayerId> {
        let content = self.check_content(content.into())?;
        let dim = match dim {
            Some(material) => {
                let root = self.root_node();
                let node = self.scene.create_node(Some("UI dim".to_string()), root)?;
                let n = self.scene.get_node_mut(node).unwrap();
                n.set_transparent(true);
                n.set_mesh(self.square);
                self.scene.node_set_material(node, material)?;
                Some(node)
            }
            None => None,
        };
        self.open(content, Kind::Dialog { dim })
    }

    fn check_content(&self, content: WidgetId) -> Result<WidgetId> {
        if self.store.get(content).is_none() {
            bail!("the layer's content {content:?} isn't in the hud");
        }
        if self.roots().contains(&content) {
            bail!("the layer's content {content:?} is shown already");
        }
        Ok(content)
    }

    pub(crate) fn open(&mut self, content: WidgetId, kind: Kind) -> Result<LayerId> {
        self.interrupt()?;
        let focus_before = self.focus.widget;
        self.give_focus(None)?;
        let id = LayerId(self.layers_opened);
        self.layers_opened += 1;
        self.layers.push(Layer {
            id,
            content,
            kind,
            focus_before,
            asks: false,
            lost: false,
            quiet: false,
        });
        self.dirty = true;
        Ok(id)
    }

    /// Closes a layer and the popups that belong to it; a dialog above it stays. Does nothing if it is
    /// closed already.
    pub fn close_layer(&mut self, layer: LayerId) -> Result<()> {
        match self.layers.iter().position(|l| l.id == layer) {
            Some(at) => self.close_at(at, ClosedBy::App),
            None => Ok(()),
        }
    }

    /// The user wants the top layer closed: what Esc does, and what an app calls for back on Android.
    /// Returns whether there was one; if not, back is the app's. Closes it, unless the app wants to be
    /// asked (`set_ask_to_close`). In a menu it goes back one level.
    pub fn close_top(&mut self) -> Result<bool> {
        let Some(top) = self.layers.len().checked_sub(1) else {
            return Ok(false);
        };
        if self.panel_back()? {
            return Ok(true);
        }
        self.close_down_to(top)?;
        Ok(true)
    }

    /// With `ask`, the user can't close the layer: what would close it (`close_top`, Esc, a click outside
    /// a popup) only reports `UiEvent::CloseAsked`. The app closes it, or not, or does what "Cancel" does.
    pub fn set_ask_to_close(&mut self, layer: LayerId, ask: bool) {
        if let Some(layer) = self.layers.iter_mut().find(|l| l.id == layer) {
            layer.asks = ask;
        }
    }

    /// Where popups and dialogs may be, in UI units: dialogs are in its middle, popups inside. For
    /// keeping clear of the on-screen keyboard and of what is outside the safe area. To be set again when the
    /// window's size changes. `None`, as at the beginning: the whole window.
    pub fn set_layer_area(&mut self, area: Option<Rect>) {
        if area != self.layer_area {
            self.layer_area = area;
            self.dirty = true;
        }
    }

    /// The popup or dialog above all others.
    pub fn top_layer(&self) -> Option<LayerId> {
        self.layers.last().map(|l| l.id)
    }

    pub fn is_layer_open(&self, layer: LayerId) -> bool {
        self.layers.iter().any(|l| l.id == layer)
    }

    /// Whether a modal dialog is open: then all input is the hud's.
    pub fn is_dialog_open(&self) -> bool {
        self.layers.iter().any(|l| !l.is_popup())
    }

    /// The user closes the layers from the top one down to the one at `to`, as far as they let
    /// themselves be closed. Returns whether all did.
    fn close_down_to(&mut self, to: usize) -> Result<bool> {
        let asks = self.layers.iter().rposition(|l| l.asks);
        let asks = asks.filter(|&at| at >= to);
        let first = asks.map_or(to, |at| at + 1);
        if first < self.layers.len() {
            self.close_at(first, ClosedBy::User)?;
        }
        if let Some(at) = asks {
            let layer = self.layers[at].id;
            self.report(UiEvent::CloseAsked { layer });
        }
        Ok(asks.is_none())
    }

    /// Closes the layer at `at` and the popups right above it.
    pub(crate) fn close_at(&mut self, at: usize, by: ClosedBy) -> Result<()> {
        self.interrupt()?;
        let above = self.layers[at + 1..].iter().position(|l| !l.is_popup());
        let end = above.map_or(self.layers.len(), |n| at + 1 + n);
        let closed: Vec<Layer> = self.layers.drain(at..end).collect();
        for layer in closed.iter().rev() {
            if let Kind::Dialog { dim: Some(node) } = layer.kind {
                self.scene.remove_node(node)?;
            }
            if !layer.quiet {
                self.report(UiEvent::LayerClosed {
                    layer: layer.id,
                    by,
                });
            }
        }
        let back = closed[0].focus_before;
        match self.layers.get_mut(at) {
            Some(above) => above.focus_before = back,
            None => {
                let back = back.filter(|&id| self.can_focus(id));
                self.give_focus(back)?;
            }
        }
        self.dirty = true;
        let closed: Vec<LayerId> = closed.iter().map(|l| l.id).collect();
        self.menu_layers_closed(&closed)
    }

    /// Closes the layer that shows `content`, which is about to be removed.
    pub(crate) fn close_content(&mut self, content: WidgetId) -> Result<()> {
        match self.layers.iter().position(|l| l.content == content) {
            Some(at) => self.close_at(at, ClosedBy::App),
            None => Ok(()),
        }
    }

    /// After a layout: closes a popup whose widget is gone. Returns whether there was one.
    pub(crate) fn close_lost(&mut self) -> Result<bool> {
        let lost = self.layers.iter().position(|l| l.lost);
        if let Some(at) = lost {
            self.close_at(at, ClosedBy::App)?;
        }
        Ok(lost.is_some())
    }

    /// The root and what is open above it, from the bottom up.
    pub(crate) fn roots(&self) -> Vec<WidgetId> {
        let layers = self.layers.iter().map(|l| l.content);
        self.root.into_iter().chain(layers).collect()
    }

    /// What is on top and gets the keyboard.
    pub(crate) fn top_root(&self) -> Option<WidgetId> {
        self.layers.last().map(|l| l.content).or(self.root)
    }

    /// The lowest layer that gets input: the top one, or the first of the popups there.
    fn first_usable(&self) -> usize {
        let last = self.layers.len().saturating_sub(1);
        let other = self.layers.iter().rposition(|l| !l.is_popup());
        other.map_or(0, |at| (at + 1).min(last))
    }

    /// Those that get input from the mouse, from the bottom up.
    pub(crate) fn usable_roots(&self) -> Vec<WidgetId> {
        if self.layers.is_empty() {
            return self.root.into_iter().collect();
        }
        let usable = &self.layers[self.first_usable()..];
        usable.iter().map(|l| l.content).collect()
    }

    /// The one of those that is hit at `(x, y)` (UI units): the upper one, where there are several.
    pub(crate) fn root_at(&self, x: f32, y: f32) -> Option<WidgetId> {
        match self.layers.last() {
            Some(top) if top.is_popup() => self.popup_at(x, y).map(|at| self.layers[at].content),
            _ => self.top_root(),
        }
    }

    /// The popup at `(x, y)`, of those that get input.
    fn popup_at(&self, x: f32, y: f32) -> Option<usize> {
        let is_at = |layer: &Layer| {
            let base = self.store.get(layer.content).map(|w| w.base());
            base.is_some_and(|b| b.shown() && b.shows(x, y) && b.rect().contains(x, y))
        };
        let at = self.layers[self.first_usable()..].iter().rposition(is_at);
        at.map(|at| self.first_usable() + at)
    }

    /// A press at `(x, y)` closes the popups it is outside of. Returns whether that is all it does.
    pub(crate) fn press_closes(&mut self, x: f32, y: f32) -> Result<bool> {
        if !self.layers.last().is_some_and(|top| top.is_popup()) {
            return Ok(false);
        }
        let at = self.popup_at(x, y);
        let on_bar = self.press_bar(x, y)?;
        if let Some(done) = on_bar {
            return Ok(done);
        }
        let Some(at) = at else {
            self.close_down_to(self.first_usable())?;
            return Ok(true);
        };
        if at + 1 == self.layers.len() || self.is_on_open_row(self.layers[at].content, x, y) {
            return Ok(false);
        }
        let closed = self.close_down_to(at + 1)?;
        self.update()?;
        Ok(!closed)
    }

    /// Layers open or close: what the pointer has begun ends without a click, and nothing goes on
    /// moving. The press stays the UI's until its release.
    fn interrupt(&mut self) -> Result<()> {
        if let Some(widget) = self.press.as_mut().and_then(|press| press.end()) {
            self.with_event(widget, |w, cx| w.mouse_cancel(cx))?;
        }
        self.stop_flings();
        self.unlight()
    }

    /// Calls `arrange` for each layer, from the bottom up, with its content, where that goes, what it is
    /// cut to if it is too large, and its depth. The root has been laid out before.
    pub(crate) fn place_layers(
        &mut self,
        mut arrange: impl FnMut(&mut Self, WidgetId, Rect, Option<Rect>, (LayerId, f32)) -> Result<()>,
    ) -> Result<()> {
        let (width, height) = self.size();
        let window = Rect::new(0.0, 0.0, width, height);
        let area = self.layer_area.map_or(window, |a| a.intersection(&window));
        for at in 0..self.layers.len() {
            let Layer {
                id, content, kind, ..
            } = self.layers[at];
            let z = (at + 1) as f32 * LAYER_Z;
            if let Kind::Dialog { dim: Some(node) } = kind {
                if let Some(node) = self.scene.get_node_mut(node) {
                    node.set_transform(quad_transform(window, z + DIM_Z));
                }
            }
            if let Kind::Menu(place) = kind {
                match self.place_menu(place, content, area, window) {
                    Some(space) => arrange(self, content, space, None, (id, z))?,
                    None => self.layers[at].lost = width > 0.0 && height > 0.0,
                }
                continue;
            }
            let beside = match kind {
                Kind::Popup(PopupPlace::At(x, y)) => Some(Rect::new(x, y, x, y)),
                Kind::Popup(place) => {
                    let beside = place.widget().and_then(|id| self.seen_part(id));
                    if beside.is_none() && width > 0.0 && height > 0.0 {
                        self.layers[at].lost = true;
                    }
                    beside
                }
                Kind::Menu(_) | Kind::Dialog { .. } => Some(area),
            };
            let Some(beside) = beside else {
                continue;
            };
            let Some((wanted_width, wanted_height)) =
                self.wanted_size(content, area.width().max(0.0))?
            else {
                continue;
            };
            let size = (
                wanted_width.min(area.width()).max(0.0),
                wanted_height.min(area.height()).max(0.0),
            );
            let space = match kind {
                Kind::Popup(place) => place.place(beside, size, area),
                Kind::Menu(_) | Kind::Dialog { .. } => Rect::from_size(
                    area.left + (area.width() - size.0) / 2.0,
                    area.top + (area.height() - size.1) / 2.0,
                    size.0,
                    size.1,
                ),
            };
            let cut = wanted_width > size.0 + FITS || wanted_height > size.1 + FITS;
            arrange(self, content, space, cut.then_some(space), (id, z))?;
        }
        Ok(())
    }

    /// The rectangle of a widget that is at least partly in view.
    pub(crate) fn seen_part(&self, id: WidgetId) -> Option<Rect> {
        let base = self.store.get(id)?.base();
        let seen = |clip: Rect| {
            let part = clip.intersection(&base.rect());
            part.width() > 0.0 && part.height() > 0.0
        };
        (base.shown() && base.clip().is_none_or(seen)).then(|| base.rect())
    }

    /// How deep the nodes of the layer a widget is in are.
    pub(crate) fn layer_z(&self, layer: Option<LayerId>) -> f32 {
        let at = self.layers.iter().position(|l| Some(l.id) == layer);
        at.map_or(0.0, |at| (at + 1) as f32 * LAYER_Z)
    }
}
