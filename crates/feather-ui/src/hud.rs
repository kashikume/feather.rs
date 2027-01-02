//! The hud: a scene of its own holding a tree of widgets, laid out in the window and fed the
//! mouse. The keyboard's part of it is in `focus.rs`.

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashSet;

use anyhow::Result;
use feather::camera::{Camera, ScreenOrigin, ScreenUnits};
use feather::clip::ClipRect;
use feather::featherapp::PointerKind;
use feather::math::Vec2;
use feather::meshbuilderplane::MeshBuilderPlane;
use feather::scene::Scene;

use crate::focus::Focus;
use crate::layers::{Layer, LayerId};
use crate::menus::Menus;
use crate::rect::Rect;
use crate::scroll::{Samples, Scroll, X, Y};
use crate::scrollgrid::ScrollGrid;
use crate::widget::{position_transform, EventContext, LayoutContext, UiEvent, Widget, WidgetId};

/// A widget in the store, with its anchor node. `widget` is `None` only while the hud has
/// taken it out to call it.
struct Slot {
    widget: Option<Box<dyn Widget>>,
    node: usize,
    /// The one in the widget's handles.
    serial: u32,
}

/// The hud's widgets, by handle.
#[derive(Default)]
pub(crate) struct Store {
    slots: Vec<Option<Slot>>,
    free: Vec<usize>,
    /// How many widgets were ever added.
    added: u32,
}

impl Store {
    fn add(&mut self, widget: Box<dyn Widget>, node: usize) -> WidgetId {
        let serial = self.added;
        self.added = self.added.wrapping_add(1);
        let slot = Some(Slot {
            widget: Some(widget),
            node,
            serial,
        });
        let index = match self.free.pop() {
            Some(index) => {
                self.slots[index] = slot;
                index
            }
            None => {
                self.slots.push(slot);
                self.slots.len() - 1
            }
        };
        WidgetId::new(index, serial)
    }

    fn slot(&self, id: WidgetId) -> Option<&Slot> {
        let slot = self.slots.get(id.index())?.as_ref()?;
        (slot.serial == id.serial()).then_some(slot)
    }

    fn slot_mut(&mut self, id: WidgetId) -> Option<&mut Slot> {
        let slot = self.slots.get_mut(id.index())?.as_mut()?;
        (slot.serial == id.serial()).then_some(slot)
    }

    fn remove(&mut self, id: WidgetId) -> Option<Slot> {
        self.slot(id)?;
        let slot = self.slots[id.index()].take()?;
        self.free.push(id.index());
        Some(slot)
    }

    pub(crate) fn get(&self, id: WidgetId) -> Option<&dyn Widget> {
        self.slot(id)?.widget.as_deref()
    }

    pub(crate) fn get_mut(&mut self, id: WidgetId) -> Option<&mut dyn Widget> {
        self.slot_mut(id)?.widget.as_deref_mut()
    }

    fn node(&self, id: WidgetId) -> Option<usize> {
        Some(self.slot(id)?.node)
    }

    /// Takes the widget out, with its node, so it can be called while the others are read.
    fn take(&mut self, id: WidgetId) -> Option<(Box<dyn Widget>, usize)> {
        let slot = self.slot_mut(id)?;
        Some((slot.widget.take()?, slot.node))
    }

    fn put_back(&mut self, id: WidgetId, widget: Box<dyn Widget>) {
        if let Some(slot) = self.slot_mut(id) {
            slot.widget = Some(widget);
        }
    }

    /// Before a layout: no widget has a place. Returns their nodes.
    fn forget_places(&mut self) -> Vec<usize> {
        let forget = |slot: &mut Slot| {
            if let Some(widget) = &mut slot.widget {
                widget.base_mut().set_shown(false);
            }
            slot.node
        };
        self.slots.iter_mut().flatten().map(forget).collect()
    }

    pub(crate) fn is_shown(&self, id: WidgetId) -> bool {
        self.get(id).is_some_and(|w| w.base().shown())
    }

    pub(crate) fn scroll(&self, id: WidgetId) -> Option<&Scroll> {
        self.get(id)?.as_scroll()
    }
}

/// A press the UI took, from the button going down until it goes up.
#[derive(Default)]
pub(crate) struct Press {
    /// The widget that has it: `None` when a scrolling area took it over, or it was cancelled.
    widget: Option<WidgetId>,
    /// The scrolling areas it can become a scroll of, the innermost first.
    areas: Vec<WidgetId>,
    /// The area being scrolled by it.
    scrolling: Option<WidgetId>,
    /// Where it began and where the pointer is, in UI units.
    start: [f32; 2],
    last: [f32; 2],
    samples: Samples,
    /// It is a click once it ends, if it doesn't scroll until then: only then it moves the keyboard
    /// focus. A mouse's that can't scroll has done so at once.
    clicks_at_end: bool,
}

impl Press {
    /// Nothing comes of it any more, but it stays the UI's until its release. Returns the widget that had
    /// it.
    pub(crate) fn end(&mut self) -> Option<WidgetId> {
        self.scrolling = None;
        self.areas.clear();
        self.clicks_at_end = false;
        self.widget.take()
    }
}

/// What `Hud::arrange` is at.
#[derive(Default)]
struct Placing {
    /// The widgets placed already.
    seen: HashSet<WidgetId>,
    /// The popup or dialog being laid out, and how deep its nodes are.
    layer: Option<LayerId>,
    z: f32,
}

/// A UI drawn over the app's scenes, in a scene of its own (`scene`), which the app draws
/// after them (`FeatherApp::get_scene_to_render`).
///
/// The hud owns its widgets; the app keeps handles to them (`add`, `get`, `get_mut`). One of
/// them is the root (`set_root`), usually a layout, laid out over the whole window; the
/// widgets it places are laid out in turn. Widgets out of the root's tree are not drawn.
///
/// The hud's scene gets a camera of its own, made active, showing the window with the origin
/// at the top left corner, and a root node holding a node per widget. The app puts in it what
/// the widgets draw with: shaders, atlases, materials (e.g. by loading a scene file).
///
/// The app tells the hud the window's size (`set_window_size`) and gives it the mouse
/// (`mouse_move`, `mouse_down`, `mouse_up`, `mouse_wheel`, `mouse_left`, in window pixels);
/// those return whether the UI took the event, so the app knows whether to handle it too. Then
/// it reads what happened (`take_events`). It calls `advance` once per frame, before drawing,
/// to move what moves by itself and lay the widgets out again if anything changed (`update` does
/// only the latter: enough for a hud without scrolling areas).
///
/// So it is with the keyboard: `key_pressed`, `key_repeated` and `key_released` return whether the UI
/// took the key, and `text_input` takes what the user types. One widget has the keyboard focus
/// (`set_focus`), shown by a frame (`set_focus_ring`).
///
/// In a scrolling area (`ScrollArea`, `ScrollGrid`), a press by finger goes to the widget under it
/// as anywhere else. Once the finger has moved further than the area's `Scroll::set_drag_distance`,
/// the hud cancels the widget's press and scrolls instead. Of areas in each other, the innermost
/// that can move that way does; so it is for the wheel. The app tells the hud whether the pointer
/// is a finger (`set_pointer_kind`).
///
/// Above the root there may be popups and modal dialogs (`open_popup`, `open_dialog`). While one is
/// open, what is behind it gets no input, and the mouse methods return `true`.
///
/// UI units are window pixels divided by the scale (`set_scale`).
pub struct Hud {
    pub(crate) scene: Scene,
    root_node: usize,
    camera: usize,
    pub(crate) square: usize,
    pub(crate) store: Store,
    pub(crate) root: Option<WidgetId>,
    scale: f32,
    window: (u32, u32),
    pub(crate) dirty: bool,
    pub(crate) press: Option<Press>,
    /// Set by a widget taking a press that no area may take over (`EventContext::keep_press`).
    keep_press: bool,
    /// Where the pointer is, in window pixels, as far as the hud knows.
    pointer: Option<(f32, f32)>,
    pointer_kind: PointerKind,
    /// The widgets last told that the pointer is somewhere, which may be lit.
    told: Vec<WidgetId>,
    /// The time of the last `advance`.
    time: Option<f64>,
    /// The areas that move by themselves.
    flinging: Vec<WidgetId>,
    events: Vec<UiEvent>,
    /// The keyboard's.
    pub(crate) focus: Focus,
    /// The open popups and dialogs, the top one last, and how many were ever opened.
    pub(crate) layers: Vec<Layer>,
    pub(crate) layers_opened: u32,
    /// Where they may be.
    pub(crate) layer_area: Option<Rect>,
    pub(crate) menus: Menus,
}

impl Hud {
    /// A hud drawing in `scene`, with no widgets yet. Adds to the scene a root node
    /// (`UI root`), the square mesh widgets draw rectangles with (`UI square`) and the camera
    /// (`UI camera`), which becomes the scene's active camera.
    pub fn new(mut scene: Scene) -> Result<Self> {
        let root_node = scene.create_root_node(Some("UI root".to_string()));
        let square = MeshBuilderPlane::new((0.0, 1.0), (0.0, 1.0), (1, 1))
            .build(&mut scene, Some("UI square".to_string()))?;
        let camera = scene.add_camera(
            Camera::orthographic(ScreenOrigin::TopLeft, ScreenUnits::Pixels).with_name("UI camera"),
        );
        scene.set_active_camera(camera)?;
        Ok(Self {
            scene,
            root_node,
            camera,
            square,
            store: Store::default(),
            root: None,
            scale: 1.0,
            window: (0, 0),
            dirty: true,
            press: None,
            keep_press: false,
            pointer: None,
            pointer_kind: PointerKind::INITIAL,
            told: Vec::new(),
            time: None,
            flinging: Vec::new(),
            events: Vec::new(),
            focus: Focus::default(),
            layers: Vec::new(),
            layers_opened: 0,
            layer_area: None,
            menus: Menus::default(),
        })
    }

    /// The scene the hud draws in, for the app to draw (`FeatherApp::get_scene_to_render`) and
    /// to add resources to.
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    pub fn scene_mut(&mut self) -> &mut Scene {
        &mut self.scene
    }

    /// The node every widget's node is under.
    pub fn root_node(&self) -> usize {
        self.root_node
    }

    /// Adds a widget, not shown until it is in the root's tree. Returns its handle.
    pub fn add<T: Widget>(&mut self, widget: T) -> Result<WidgetId<T>> {
        let node = self.scene.create_node(None, self.root_node)?;
        self.scene.get_node_mut(node).unwrap().set_visible(false);
        self.dirty = true;
        let id = self.store.add(Box::new(widget), node);
        Ok(WidgetId::new(id.index(), id.serial()))
    }

    /// Removes a widget and its nodes. Widgets it placed (a layout's children) stay, out of the
    /// tree. Handles to it no longer work.
    pub fn remove(&mut self, id: impl Into<WidgetId>) -> Result<()> {
        let id = id.into();
        self.close_content(id)?;
        if self.focus.widget == Some(id) {
            self.give_focus(None)?;
        }
        let Some(slot) = self.store.remove(id) else {
            return Ok(());
        };
        if let Some(press) = &mut self.press {
            press.widget = press.widget.filter(|&w| w != id);
            press.scrolling = press.scrolling.filter(|&w| w != id);
            press.areas.retain(|&w| w != id);
        }
        self.told.retain(|&w| w != id);
        self.flinging.retain(|&w| w != id);
        if self.root == Some(id) {
            self.root = None;
        }
        self.dirty = true;
        self.scene.remove_node(slot.node)
    }

    /// The widget `id`, if it is still in the hud.
    pub fn get<T: Widget>(&self, id: WidgetId<T>) -> Option<&T> {
        let widget: &dyn Any = self.store.get(id.untyped())?;
        widget.downcast_ref()
    }

    /// The widget `id`, to change it. The hud lays the widgets out again at the next `update`, also
    /// when nothing was changed: for what an app sets in every frame, compare first, or use
    /// `set_button_enabled` and the like.
    pub fn get_mut<T: Widget>(&mut self, id: WidgetId<T>) -> Option<&mut T> {
        self.dirty = true;
        let widget: &mut dyn Any = self.store.get_mut(id.untyped())?;
        widget.downcast_mut()
    }

    /// Any widget, whatever its type.
    pub fn widget(&self, id: impl Into<WidgetId>) -> Option<&dyn Widget> {
        self.store.get(id.into())
    }

    /// The node of widget `id`: at the top left corner of its rectangle, hidden when the widget
    /// isn't drawn.
    pub fn node(&self, id: impl Into<WidgetId>) -> Option<usize> {
        self.store.node(id.into())
    }

    /// The widget laid out over the whole window (`None`: nothing is shown).
    pub fn set_root(&mut self, root: Option<WidgetId>) {
        self.root = root;
        self.dirty = true;
    }

    pub fn root(&self) -> Option<WidgetId> {
        self.root
    }

    /// How many window pixels a UI unit is (default 1). E.g. `height / 768` lays the UI out
    /// as if the window were 768 pixels high, so it grows with the window.
    pub fn set_scale(&mut self, scale: f32) {
        if scale > 0.0 && scale != self.scale {
            self.scale = scale;
            self.dirty = true;
        }
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// The size of the window's drawing area, in pixels.
    pub fn set_window_size(&mut self, width: u32, height: u32) {
        if (width, height) != self.window {
            self.window = (width, height);
            self.dirty = true;
        }
    }

    pub fn window_size(&self) -> (u32, u32) {
        self.window
    }

    /// The window's size in UI units.
    pub fn size(&self) -> (f32, f32) {
        (
            self.window.0 as f32 / self.scale,
            self.window.1 as f32 / self.scale,
        )
    }

    /// Whether a mouse or a finger is the pointer (`FeatherApp::on_pointer_kind`, which the app
    /// passes on here). Until told, it is `PointerKind::INITIAL`.
    pub fn set_pointer_kind(&mut self, kind: PointerKind) {
        self.pointer_kind = kind;
    }

    pub(crate) fn pointer_kind(&self) -> PointerKind {
        self.pointer_kind
    }

    /// Lays the widgets out, if anything changed since the last time. What is then under the
    /// pointer hears of it (`Widget::mouse_move`), also when the pointer didn't move.
    pub fn update(&mut self) -> Result<()> {
        self.refresh_menus()?;
        if self.dirty {
            self.layout()?;
            while self.close_lost()? {
                self.layout()?;
            }
            self.forget_unshown()?;
            if self.press.is_none() {
                self.hover()?;
            }
        }
        if self.check_focus()? {
            self.layout()?;
        }
        self.tell_keyboard();
        Ok(())
    }

    /// Whether the next frame would show something else without any input: the widgets have to be
    /// laid out again, a flung area still moves, or a submenu opens in a moment. For `FeatherApp::next_frame`. Animations of the
    /// hud's scene aren't in it: the engine draws while they run.
    pub fn needs_frame(&self) -> bool {
        self.dirty || !self.flinging.is_empty() || self.menu_waits()
    }

    /// `update`, for a frame at `time`: the time of `FeatherApp::on_update`, in seconds. First
    /// moves the scrolling areas a finger has flung. Without this, they stop when it lets go.
    pub fn advance(&mut self, time: f32) -> Result<()> {
        let time = time as f64;
        if self.time.is_some_and(|last| time < last) {
            // Another clock: what is known of the speed is worth nothing.
            self.stop_flings();
            if let Some(press) = &mut self.press {
                press.samples.clear();
            }
        }
        self.time = Some(time);
        if let Some(press) = &mut self.press {
            press.samples.begin_near(time);
            press.samples.add(time, press.last);
        }
        for area in std::mem::take(&mut self.flinging) {
            let flinging = self.with_scroll(area, |scroll| {
                scroll.follow_fling(time);
                scroll.is_flinging()
            })?;
            if flinging == Some(true) {
                self.flinging.push(area);
            }
        }
        self.advance_menu(time)?;
        self.update()
    }

    /// Gives the items of `grid` that are in view, or nearly, the widgets they lack. To be called
    /// every frame after `advance`; it costs nothing when none came into view.
    ///
    /// For every such item, `make` is called with the hud, the item's number and a widget of the
    /// grid that no item needs any more, to be set up for this one (its texts changed, for
    /// instance), if there is one. It returns that widget, or a new one it has added to the hud.
    /// For an item that changed (`ScrollGrid::refresh_item`), the widget is the item's own.
    ///
    /// A widget used again knows nothing of what it showed before: it isn't pressed or lit, and
    /// one that events are waiting for (`take_events`) isn't offered. `item_of` tells which item an
    /// event is about, if asked before the next `fill`.
    pub fn fill(
        &mut self,
        grid: WidgetId<ScrollGrid>,
        mut make: impl FnMut(&mut Hud, usize, Option<WidgetId>) -> Result<WidgetId>,
    ) -> Result<()> {
        self.update()?;
        let Some(missing) = self.get(grid).and_then(|g| g.missing()) else {
            return Ok(());
        };
        let mut spare = self.get(grid).map(|g| g.spare()).unwrap_or_default();
        if !self.events.is_empty() {
            spare.retain(|&widget| !self.has_events_of(widget));
        }
        for (item, own) in missing {
            let reused = own.or_else(|| spare.pop());
            if let (None, Some(widget), Some(grid)) = (own, reused, self.get_mut(grid)) {
                grid.release(widget);
            }
            let widget = make(self, item, reused)?;
            if let Some(grid) = self.get_mut(grid) {
                grid.bind(item, reused, widget);
            }
        }
        if let Some(grid) = self.get_mut(grid) {
            grid.set_filled();
        }
        self.update()
    }

    /// The item of `grid` that `widget` belongs to: the item's widget, or one inside of it.
    pub fn item_of(
        &self,
        grid: WidgetId<ScrollGrid>,
        widget: impl Into<WidgetId>,
    ) -> Option<usize> {
        let (grid, widget) = (self.get(grid)?, widget.into());
        let of = grid
            .widgets()
            .find(|&w| w == widget || self.tree(w).contains(&widget))?;
        grid.item_of(of)
    }

    /// Whether `take_events` has any.
    pub fn has_events(&self) -> bool {
        !self.events.is_empty()
    }

    /// Whether an event of `widget` or one inside of it waits for the app.
    fn has_events_of(&self, widget: WidgetId) -> bool {
        let tree = self.tree(widget);
        self.events.iter().any(|e| {
            let widget = match e {
                UiEvent::Clicked { widget }
                | UiEvent::ValueChanged { widget, .. }
                | UiEvent::Scrolled { widget, .. }
                | UiEvent::ItemActivated { widget, .. }
                | UiEvent::TextChanged { widget }
                | UiEvent::Confirmed { widget } => widget,
                UiEvent::LayerClosed { .. }
                | UiEvent::CloseAsked { .. }
                | UiEvent::MenuChosen { .. } => return false,
            };
            tree.contains(widget)
        })
    }

    /// What happened to the widgets since the last call, oldest first.
    pub fn take_events(&mut self) -> Vec<UiEvent> {
        std::mem::take(&mut self.events)
    }

    /// Reports an event, but not again right after the same one, which the app hasn't taken yet.
    pub(crate) fn report(&mut self, event: UiEvent) {
        if self.events.last() != Some(&event) {
            self.events.push(event);
        }
    }

    /// The pointer moved to `(x, y)` (window pixels). Returns whether a widget has the press
    /// (it gets the move as a drag), or a popup or dialog is open.
    pub fn mouse_move(&mut self, x: f32, y: f32) -> Result<bool> {
        self.update_for_press()?;
        let moved = self.pointer.replace((x, y)) != Some((x, y));
        if self.press.is_some() {
            self.press_moved(x, y)?;
            return Ok(true);
        }
        let (ui_x, ui_y) = self.to_ui(x, y);
        if moved {
            self.menu_pointer_moved(ui_x, ui_y);
        }
        self.hover()?;
        if moved {
            self.hover_bar(ui_x, ui_y)?;
        }
        Ok(!self.layers.is_empty())
    }

    /// `update`, before a press is moved or ends. Not while it scrolls: that needs no places, and
    /// several moves may come in a frame.
    fn update_for_press(&mut self) -> Result<()> {
        if self.press.as_ref().is_some_and(|p| p.scrolling.is_some()) {
            return Ok(());
        }
        self.update()
    }

    /// The pointer went to `(x, y)` (window pixels) during a press: scrolls, or begins to if it has
    /// moved far enough in an area, or else tells the widget that has the press.
    fn press_moved(&mut self, x: f32, y: f32) -> Result<()> {
        let (x, y) = self.to_ui(x, y);
        let Some(press) = &mut self.press else {
            return Ok(());
        };
        let moved = [x - press.last[X], y - press.last[Y]];
        press.last = [x, y];
        let (widget, scrolling) = (press.widget, press.scrolling);
        if let Some(area) = scrolling {
            return self.drag(area, moved);
        }
        if let Some((area, moved)) = self.becomes_scroll() {
            if let Some(press) = &mut self.press {
                press.scrolling = Some(area);
                press.widget = None;
            }
            if let Some(widget) = widget {
                self.with_event(widget, |w, cx| w.mouse_cancel(cx))?;
            }
            self.unlight()?;
            return self.drag(area, moved);
        }
        if let Some(widget) = widget {
            self.with_event(widget, |w, cx| w.mouse_drag(x, y, cx))?;
        }
        Ok(())
    }

    /// The content of `area` goes with the pointer.
    fn drag(&mut self, area: WidgetId, moved: [f32; 2]) -> Result<()> {
        self.with_scroll(area, |s| s.move_by(moved.map(|m| -m)))?;
        Ok(())
    }

    /// The area the press scrolls from now on, and how far its content goes at once: what the
    /// pointer moved beyond the distance it had to, so that the content doesn't jump.
    ///
    /// The direction it moved in most decides: the innermost area that can move that way, else the
    /// innermost that could the other way round. Without any, the other direction does.
    fn becomes_scroll(&self) -> Option<(WidgetId, [f32; 2])> {
        let press = self.press.as_ref()?;
        let moved = [X, Y].map(|a| press.last[a] - press.start[a]);
        let (most, other) = if moved[X].abs() > moved[Y].abs() {
            (X, Y)
        } else {
            (Y, X)
        };
        let length = moved[X].hypot(moved[Y]);
        for (axis, length) in [(most, length), (other, moved[other].abs())] {
            let area = |can: &dyn Fn(&Scroll) -> bool| {
                let scroll = |id: &WidgetId| Some((*id, self.store.scroll(*id)?));
                press.areas.iter().filter_map(scroll).find(|(_, s)| can(s))
            };
            let found =
                area(&|s| s.can_move(axis, -moved[axis])).or_else(|| area(&|s| s.has_room(axis)));
            if let Some((id, scroll)) = found {
                let beyond = length - scroll.drag_distance();
                return (beyond > 0.0).then(|| (id, moved.map(|m| m * beyond / length)));
            }
        }
        None
    }

    /// Tells every visible widget where the pointer is; far away for those clipped away there, and those
    /// that are under a popup there.
    fn hover(&mut self) -> Result<()> {
        let Some((x, y)) = self.pointer else {
            return Ok(());
        };
        let (x, y) = self.to_ui(x, y);
        self.told = self.visible_widgets();
        let layer = match self.layers.last() {
            Some(_) => self.root_at(x, y).map(|root| self.layer_of(root)),
            None => Some(None),
        };
        for id in self.told.clone() {
            let shown = self
                .store
                .get(id)
                .is_some_and(|w| layer == Some(w.base().layer()) && w.base().shows(x, y));
            let (x, y) = if shown {
                (x, y)
            } else {
                (f32::INFINITY, f32::INFINITY)
            };
            self.with_event(id, |w, cx| w.mouse_move(x, y, cx))?;
        }
        self.watch_menu_pointer();
        Ok(())
    }

    /// Tells the widgets that heard of the pointer that it is gone.
    pub(crate) fn unlight(&mut self) -> Result<()> {
        for id in std::mem::take(&mut self.told) {
            self.with_event(id, |w, cx| w.mouse_move(f32::INFINITY, f32::INFINITY, cx))?;
        }
        Ok(())
    }

    /// After a layout: a widget that isn't shown any more isn't under the pointer, and loses the
    /// press. So nothing is left of either when it is shown again, maybe for something else.
    fn forget_unshown(&mut self) -> Result<()> {
        let told = std::mem::take(&mut self.told);
        let (told, gone) = told.into_iter().partition(|&id| self.store.is_shown(id));
        self.told = gone;
        self.unlight()?;
        self.told = told;
        let pressed = self.press.as_ref().and_then(|p| p.widget);
        if let Some(widget) = pressed.filter(|&w| !self.store.is_shown(w)) {
            if let Some(press) = &mut self.press {
                press.widget = None;
            }
            self.with_event(widget, |w, cx| w.mouse_cancel(cx))?;
        }
        // Nor does an area go on moving.
        let flinging = std::mem::take(&mut self.flinging);
        let (flinging, gone) = flinging
            .into_iter()
            .partition(|&id| self.store.is_shown(id));
        self.flinging = gone;
        self.stop_flings();
        self.flinging = flinging;
        Ok(())
    }

    /// The pointer left the window: nothing is under it any more.
    pub fn mouse_left(&mut self) -> Result<()> {
        self.pointer = None;
        self.forget_menu_pointer();
        if self.press.is_none() {
            self.told.clear();
            for id in self.visible_widgets() {
                self.with_event(id, |w, cx| w.mouse_move(f32::INFINITY, f32::INFINITY, cx))?;
            }
        }
        Ok(())
    }

    /// A button was pressed at `(x, y)` (window pixels). Returns whether the UI took it: a widget,
    /// which then gets the moves and the release (`mouse_up`) whatever happens in between, or a
    /// scrolling area, for a finger that may drag its content. (A press by mouse in an area, on
    /// nothing that takes it, is left to the app.)
    ///
    /// On an area that moves by itself, the press only stops it: it isn't one on what is under it.
    ///
    /// A click on a `TextField` gives it the keyboard focus, any other takes the focus away. By mouse
    /// that is when the button goes down, by finger when it lifts without having scrolled.
    ///
    /// A press outside a popup closes it and does nothing else. While a popup or dialog is open, every
    /// press is the UI's.
    pub fn mouse_down(&mut self, x: f32, y: f32) -> Result<bool> {
        self.update()?;
        if self.press.is_some() {
            return Ok(true);
        }
        self.forget_menu_pointer();
        let (x, y) = self.to_ui(x, y);
        let kind = self.pointer_kind;
        let mut press = Press {
            start: [x, y],
            last: [x, y],
            ..Press::default()
        };
        if let Some(time) = self.time {
            press.samples.add(time, press.last);
        }

        if self.press_closes(x, y)? {
            self.press = Some(press);
            return Ok(true);
        }

        if !self.flinging.is_empty() {
            let moving = self.hit(x, y, &mut |w, _| {
                let scroll = w.as_scroll();
                Ok(scroll.is_some_and(|s| s.is_flinging() && !s.is_on_bar(x, y)))
            })?;
            if let Some(path) = moving {
                for &area in &path {
                    self.with_scroll(area, |s| s.stop())?;
                }
                self.flinging.retain(|area| !path.contains(area));
                self.unlight()?;
                let drags = |id: &WidgetId| self.store.scroll(*id).is_some_and(|s| s.drags(kind));
                press.scrolling = path.first().copied().filter(drags);
                self.press = Some(press);
                return Ok(true);
            }
        }

        self.keep_press = false;
        let path = match self.hit(x, y, &mut |w, cx| w.mouse_down(x, y, cx))? {
            Some(path) => {
                press.widget = path.first().copied();
                path
            }
            None => {
                let area = self.hit(x, y, &mut |w, _| {
                    let scroll = w.as_scroll();
                    Ok(scroll.is_some_and(|s| {
                        s.drags(kind) && s.can_scroll() && s.view().contains(x, y)
                    }))
                })?;
                match area {
                    Some(path) => path,
                    None => {
                        self.give_focus(None)?;
                        if self.layers.is_empty() {
                            return Ok(false);
                        }
                        self.press = Some(press);
                        return Ok(true);
                    }
                }
            }
        };
        if !self.keep_press {
            let drags = |id: &WidgetId| self.store.scroll(*id).is_some_and(|s| s.drags(kind));
            press.areas = path.into_iter().filter(drags).collect();
        }
        press.clicks_at_end = kind == PointerKind::Touch || !press.areas.is_empty();
        let clicked = (!press.clicks_at_end).then_some(press.widget);
        self.press = Some(press);
        if let Some(widget) = clicked {
            self.click_focus(widget, x, y)?;
        }
        Ok(true)
    }

    /// The button was released at `(x, y)` (window pixels). Returns whether the UI had the press.
    /// An area the press scrolled goes on by itself, if the finger was moving.
    pub fn mouse_up(&mut self, x: f32, y: f32) -> Result<bool> {
        self.update_for_press()?;
        let Some(press) = &self.press else {
            return Ok(false);
        };
        // The finger may have gone further since its last move.
        let (ui_x, ui_y) = self.to_ui(x, y);
        let scrolls = press.scrolling.is_some() || !press.areas.is_empty();
        if scrolls && press.last != [ui_x, ui_y] {
            self.press_moved(x, y)?;
        }
        let Some(press) = self.press.take() else {
            return Ok(false);
        };
        if let Some(area) = press.scrolling {
            let flinging = self.with_scroll(area, |s| {
                s.start_fling(&press.samples, press.last);
                s.is_flinging()
            })?;
            if flinging == Some(true) {
                self.flinging.push(area);
            }
        } else if let Some(widget) = press.widget {
            // Before the widget tells of its click: what the app does then comes last.
            if press.clicks_at_end && self.is_over(widget, ui_x, ui_y) {
                self.click_focus(Some(widget), ui_x, ui_y)?;
            }
            self.with_event(widget, |w, cx| w.mouse_up(ui_x, ui_y, cx))?;
            self.answer_menu(widget)?;
        }
        if press.clicks_at_end && press.scrolling.is_none() && press.widget.is_none() {
            // On nothing, in an area.
            self.click_focus(None, ui_x, ui_y)?;
        }
        if self.pointer_kind == PointerKind::Touch {
            // A lifted finger is nowhere.
            self.mouse_left()?;
        } else if self.pointer.is_some() {
            self.pointer = Some((x, y));
            self.hover()?;
        }
        Ok(true)
    }

    /// The press is cancelled (`FeatherApp::on_mouse_cancelled`): the widget that had it ends
    /// it without acting on it (no click), and an area it scrolled stays where it is. Returns
    /// whether the UI had the press.
    pub fn mouse_cancel(&mut self) -> Result<bool> {
        self.update_for_press()?;
        let Some(press) = self.press.take() else {
            return Ok(false);
        };
        if let Some(widget) = press.widget {
            self.with_event(widget, |w, cx| w.mouse_cancel(cx))?;
        }
        Ok(true)
    }

    /// The wheel turned with the pointer at `(x, y)` (window pixels); see
    /// `FeatherApp::on_mouse_wheel` for the deltas. Returns whether the UI took it: the
    /// innermost widget under the pointer that wants it, or the innermost scrolling area that can
    /// move that way. An area that is at its end takes it too, without moving, if no other can. While a
    /// popup or dialog is open, the UI takes it in any case.
    pub fn mouse_wheel(&mut self, delta_x: f32, delta_y: f32, x: f32, y: f32) -> Result<bool> {
        self.update()?;
        let (x, y) = self.to_ui(x, y);
        // Turning the wheel away from the user scrolls up.
        let lines = [delta_x, -delta_y];
        for sideways in [false, true] {
            let hit = self.hit(x, y, &mut |w, cx| {
                let Some(scroll) = w.as_scroll_mut() else {
                    return if sideways {
                        Ok(false)
                    } else {
                        w.mouse_wheel(delta_x, delta_y, x, y, cx)
                    };
                };
                let by = scroll.wheel(lines, x, y, sideways);
                let moves = [X, Y].into_iter().any(|a| scroll.can_move(a, by[a]));
                if moves {
                    scroll.stop();
                    scroll.move_by(by);
                }
                Ok(moves)
            })?;
            if hit.is_some() {
                return Ok(true);
            }
        }
        let area = |w: &mut dyn Widget, _: &mut EventContext| {
            Ok(w.as_scroll().is_some_and(|s| s.can_scroll()))
        };
        let hit = self.hit(x, y, &mut { area })?.is_some();
        Ok(hit || !self.layers.is_empty())
    }

    /// Whether the UI has the press (between a `mouse_down` it took and the `mouse_up`).
    pub fn has_capture(&self) -> bool {
        self.press.is_some()
    }

    fn is_over(&self, id: WidgetId, x: f32, y: f32) -> bool {
        let base = self.store.get(id).map(|w| w.base());
        base.is_some_and(|b| b.shown() && b.rect().contains(x, y) && b.shows(x, y))
    }

    pub(crate) fn stop_flings(&mut self) {
        for area in std::mem::take(&mut self.flinging) {
            if let Some(scroll) = self.store.get_mut(area).and_then(|w| w.as_scroll_mut()) {
                scroll.stop();
            }
        }
    }

    fn layer_of(&self, id: WidgetId) -> Option<LayerId> {
        self.store.get(id)?.base().layer()
    }

    fn to_ui(&self, x: f32, y: f32) -> (f32, f32) {
        (x / self.scale, y / self.scale)
    }

    /// Lays the root's tree out over the window, and those of the popups and dialogs above it: measures
    /// them (children first), then arranges them (parents first). Hides the nodes of widgets out of the tree.
    fn layout(&mut self) -> Result<()> {
        self.dirty = false;
        if self.window.1 > 0 {
            let height = self.window.1 as f32 / self.scale;
            if let Some(camera) = self.scene.get_camera_mut(self.camera) {
                camera.set_units(ScreenUnits::Height(height));
            }
        }
        for node in self.store.forget_places() {
            if let Some(node) = self.scene.get_node_mut(node) {
                node.set_visible(false);
            }
        }
        for root in self.roots() {
            for id in self.tree(root).into_iter().rev() {
                self.with_layout(id, |w, cx| w.measure(cx))?;
            }
        }
        let mut placing = Placing::default();
        if let Some(root) = self.root {
            let (width, height) = self.size();
            let space = Rect::new(0.0, 0.0, width, height);
            self.arrange(root, space, None, true, &mut placing)?;
        }
        self.place_layers(|hud, content, space, clip, (layer, z)| {
            (placing.layer, placing.z) = (Some(layer), z);
            hud.arrange(content, space, clip, true, &mut placing)
        })?;
        self.place_ring()
    }

    /// The size with its margins that a widget prefers where there is `width` for it. `None` if it takes
    /// no space.
    pub(crate) fn wanted_size(&mut self, id: WidgetId, width: f32) -> Result<Option<(f32, f32)>> {
        if !self.store.get(id).is_some_and(|w| w.takes_space()) {
            return Ok(None);
        }
        self.with_layout(id, |w, cx| {
            let margins = 2.0 * w.base().margin();
            let wanted = w.base().outer_width();
            let inner = (wanted.min(width) - margins).max(0.0);
            Ok((wanted, w.height_at(inner, cx) + margins))
        })
    }

    /// Gives widget `id` its place in `space`, clipped to `clip`, then its children theirs.
    fn arrange(
        &mut self,
        id: WidgetId,
        space: Rect,
        clip: Option<Rect>,
        parent_visible: bool,
        placing: &mut Placing,
    ) -> Result<()> {
        if !placing.seen.insert(id) {
            log::warn!("Widget {id:?} is placed twice in the hud's tree; only the first counts");
            return Ok(());
        }
        let Some(node) = self.store.node(id) else {
            return Ok(());
        };
        if !self.store.get(id).is_some_and(|w| w.takes_space()) {
            return Ok(());
        }
        let place = |w: &mut dyn Widget, cx: &mut LayoutContext| {
            Ok(w.base().place_with(space, |width| w.height_at(width, cx)))
        };
        let Some(rect) = self.with_layout(id, place)? else {
            return Ok(());
        };
        let Some(widget) = self.store.get_mut(id) else {
            return Ok(());
        };
        let visible = parent_visible && widget.is_visible();
        let base = widget.base_mut();
        base.set_rect(rect);
        base.set_clip(clip);
        base.set_shown(visible);
        base.set_layer(placing.layer);
        let inner_clip = base.inner_clip();
        if let Some(node) = self.scene.get_node_mut(node) {
            node.set_transform(position_transform(rect.left, rect.top, placing.z));
            node.set_visible(visible);
            // The widgets' nodes aren't under each other, so each has the clip itself.
            node.set_clip(inner_clip.map(|c| {
                ClipRect::new(
                    Vec2::new(c.left - rect.left, rect.top - c.bottom),
                    Vec2::new(c.right - rect.left, rect.top - c.top),
                )
            }));
        }
        let children = self.with_layout(id, |w, cx| w.arrange(cx))?;
        // A scrolling area cuts what it holds to its view, which doesn't include its scrollbars.
        let mut inner_clip = inner_clip;
        if let Some(scroll) = self.store.get_mut(id).and_then(|w| w.as_scroll_mut()) {
            let view = scroll.view();
            inner_clip = Some(inner_clip.map_or(view, |clip| clip.intersection(&view)));
            if let Some(position) = scroll.take_moved().filter(|_| scroll.reports()) {
                report_scrolled(&mut self.events, id, position);
            }
            scroll.laid_out();
        }
        for (child, space) in children.unwrap_or_default() {
            self.arrange(child, space, inner_clip, visible, placing)?;
        }
        Ok(())
    }

    /// The root's tree, parents before children (each child after its earlier siblings'
    /// trees).
    pub(crate) fn tree(&self, root: WidgetId) -> Vec<WidgetId> {
        self.walk(root, |_| true)
    }

    /// The widgets drawn and not behind a popup or dialog, in tree order.
    fn visible_widgets(&self) -> Vec<WidgetId> {
        let drawn = |w: &dyn Widget| w.base().shown() && w.takes_space() && w.is_visible();
        let roots = self.usable_roots().into_iter();
        roots.flat_map(|root| self.walk(root, drawn)).collect()
    }

    /// The tree under `root` in order, without the subtrees of widgets `keep` rejects.
    fn walk(&self, root: WidgetId, keep: impl Fn(&dyn Widget) -> bool) -> Vec<WidgetId> {
        let mut order = Vec::new();
        let mut seen = HashSet::new();
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            let Some(widget) = self.store.get(id) else {
                continue;
            };
            if !keep(widget) {
                continue;
            }
            order.push(id);
            stack.extend(widget.children().into_iter().rev());
        }
        order
    }

    /// The innermost visible widget under `(x, y)` (UI units) for which `f` returns `true`,
    /// trying children before their parent, in order. Not one clipped away there, or behind a popup or
    /// dialog. Returns it and
    /// those it is in, from the inside out.
    fn hit(
        &mut self,
        x: f32,
        y: f32,
        f: &mut dyn FnMut(&mut dyn Widget, &mut EventContext) -> Result<bool>,
    ) -> Result<Option<Vec<WidgetId>>> {
        match self.root_at(x, y) {
            Some(root) => self.hit_in(root, x, y, f, &mut HashSet::new()),
            None => Ok(None),
        }
    }

    fn hit_in(
        &mut self,
        id: WidgetId,
        x: f32,
        y: f32,
        f: &mut dyn FnMut(&mut dyn Widget, &mut EventContext) -> Result<bool>,
        seen: &mut HashSet<WidgetId>,
    ) -> Result<Option<Vec<WidgetId>>> {
        if !seen.insert(id) {
            return Ok(None);
        }
        let Some(widget) = self.store.get(id) else {
            return Ok(None);
        };
        // Where a widget is clipped away, so are those it places.
        let base = widget.base();
        if !base.shown() || !widget.takes_space() || !widget.is_visible() || !base.shows(x, y) {
            return Ok(None);
        }
        let rect = widget.base().rect();
        for child in widget.children() {
            if let Some(mut path) = self.hit_in(child, x, y, f, seen)? {
                path.push(id);
                return Ok(Some(path));
            }
        }
        if rect.contains(x, y) && self.with_event(id, |w, cx| f(w, cx))? == Some(true) {
            return Ok(Some(vec![id]));
        }
        Ok(None)
    }

    /// Calls `f` with widget `id` and a layout context. `None` if there is no such widget.
    fn with_layout<R>(
        &mut self,
        id: WidgetId,
        f: impl FnOnce(&mut dyn Widget, &mut LayoutContext) -> Result<R>,
    ) -> Result<Option<R>> {
        let Some((mut widget, node)) = self.store.take(id) else {
            return Ok(None);
        };
        let mut cx = LayoutContext {
            scene: &mut self.scene,
            anchor: node,
            square: self.square,
            store: &self.store,
            asked: RefCell::default(),
        };
        let result = f(&mut *widget, &mut cx);
        self.store.put_back(id, widget);
        result.map(Some)
    }

    /// Calls `f` with widget `id` and an event context. `None` if there is no such widget.
    pub(crate) fn with_event<R>(
        &mut self,
        id: WidgetId,
        f: impl FnOnce(&mut dyn Widget, &mut EventContext) -> Result<R>,
    ) -> Result<Option<R>> {
        let Some((mut widget, node)) = self.store.take(id) else {
            return Ok(None);
        };
        let (rect, clip) = (widget.base().rect(), widget.base().clip());
        let mut cx = EventContext {
            scene: &mut self.scene,
            anchor: node,
            id,
            rect,
            clip,
            events: &mut self.events,
            relayout: &mut self.dirty,
            keep_press: &mut self.keep_press,
        };
        let result = f(&mut *widget, &mut cx);
        if let Some(position) = widget.as_scroll_mut().and_then(|s| s.take_moved()) {
            if widget.as_scroll().is_some_and(|s| s.reports()) {
                report_scrolled(&mut self.events, id, position);
            }
            self.dirty = true;
        }
        self.store.put_back(id, widget);
        result.map(Some)
    }

    /// Calls `f` with what `area` scrolls with. If that moves it, the app hears of it and the
    /// widgets are laid out again.
    pub(crate) fn with_scroll<R>(
        &mut self,
        area: WidgetId,
        f: impl FnOnce(&mut Scroll) -> R,
    ) -> Result<Option<R>> {
        let result = self.with_event(area, |w, _| Ok(w.as_scroll_mut().map(f)))?;
        Ok(result.flatten())
    }
}

/// Reports that `area` is at `position`. One report is enough until the app reads it.
fn report_scrolled(events: &mut Vec<UiEvent>, area: WidgetId, (x, y): (f32, f32)) {
    if let Some(UiEvent::Scrolled { widget, .. }) = events.last() {
        if *widget == area {
            events.pop();
        }
    }
    events.push(UiEvent::Scrolled { widget: area, x, y });
}
