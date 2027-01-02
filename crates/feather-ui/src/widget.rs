//! What every widget has: the `Widget` trait, its common state (`WidgetBase`), handles
//! (`WidgetId`) and what the hud gives widgets while laying them out or handling the mouse and the
//! keyboard (`LayoutContext`, `EventContext`).

use std::any::Any;
use std::cell::RefCell;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;

use anyhow::{anyhow, Result};
use feather::math::{Mat4, Vec3};
use feather::scene::Scene;
use feather::textinput::{ActionKey, TextInput, TextState};

use crate::focus::KeyInput;
use crate::hud::Store;
use crate::layers::{ClosedBy, LayerId};
use crate::menus::MenuId;
use crate::rect::Rect;
use crate::scroll::Scroll;

/// Whether a widget is drawn and takes space in its layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Visibility {
    /// The widget decides; most widgets are visible. A scrollbar hides itself when there is
    /// nothing to scroll.
    #[default]
    Automatic,
    /// Not drawn, and takes no space: the layout gives its space to the others.
    Gone,
    /// Not drawn, but takes its space.
    Invisible,
    /// Drawn.
    Visible,
}

/// Where a widget goes in the space its layout gives it, along one axis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    /// The widget fills the space (its preferred size is ignored on this axis).
    #[default]
    Fill,
    /// The widget keeps its preferred size, at the left (or top) of the space.
    Start,
    /// The widget keeps its preferred size, in the middle of the space.
    Center,
    /// The widget keeps its preferred size, at the right (or bottom) of the space.
    End,
}

impl Align {
    /// The part of `start..end` taken by something of `size`.
    fn place(self, start: f32, end: f32, size: f32) -> (f32, f32) {
        let size = size.min(end - start).max(0.0);
        match self {
            Align::Fill => (start, end),
            Align::Start => (start, start + size),
            Align::Center => {
                let left = start + (end - start - size) / 2.0;
                (left, left + size)
            }
            Align::End => (end - size, end),
        }
    }
}

/// What every widget has: the rectangle it was laid out in, its preferred size, its
/// visibility, and how it is placed in the space its layout gives it (alignment and margin).
#[derive(Clone, Debug)]
pub struct WidgetBase {
    rect: Rect,
    width: f32,
    height: f32,
    /// Whether the width and the height were set, not worked out from the contents.
    width_set: bool,
    height_set: bool,
    visibility: Visibility,
    align_x: Align,
    align_y: Align,
    margin: f32,
    clips: bool,
    /// What the widgets around this one leave of it, in the hud's units.
    clip: Option<Rect>,
    /// Whether the last layout gave the widget a place, and it and all it is in are visible.
    shown: bool,
    /// The popup or dialog the last layout placed it in; `None`: the root.
    layer: Option<LayerId>,
}

impl Default for WidgetBase {
    fn default() -> Self {
        Self::new()
    }
}

impl WidgetBase {
    /// A visible widget 16 × 16 units in size, filling its space, with no margin.
    pub fn new() -> Self {
        Self {
            rect: Rect::from_size(0.0, 0.0, 16.0, 16.0),
            width: 16.0,
            height: 16.0,
            width_set: false,
            height_set: false,
            visibility: Visibility::Automatic,
            align_x: Align::Fill,
            align_y: Align::Fill,
            margin: 0.0,
            clips: false,
            clip: None,
            shown: false,
            layer: None,
        }
    }

    /// The rectangle the widget was last laid out in, in UI units.
    pub fn rect(&self) -> Rect {
        self.rect
    }

    pub(crate) fn set_rect(&mut self, rect: Rect) {
        self.rect = rect;
    }

    /// The preferred width: what a layout gives a widget on its side (`LayoutNswe`'s west and
    /// east), and what the widget keeps when not aligned with `Fill`.
    pub fn width(&self) -> f32 {
        self.width
    }

    pub fn height(&self) -> f32 {
        self.height
    }

    pub fn set_size(&mut self, width: f32, height: f32) {
        self.set_width(width);
        self.set_height(height);
    }

    /// Sets the preferred width alone: a widget that works its size out from what it shows, like a
    /// `Button`, still does so for the height.
    pub fn set_width(&mut self, width: f32) {
        self.width = width;
        self.width_set = true;
    }

    pub fn set_height(&mut self, height: f32) {
        self.height = height;
        self.height_set = true;
    }

    /// The preferred size as the widget works it out in its `measure`, for widgets that let the app
    /// set another one: counts only for the directions in which none was set (`set_size`,
    /// `set_width`, `set_height`).
    pub fn set_measured_size(&mut self, width: f32, height: f32) {
        if !self.width_set {
            self.width = width;
        }
        if !self.height_set {
            self.height = height;
        }
    }

    /// The preferred width with the margins: the space the widget asks its layout for.
    pub fn outer_width(&self) -> f32 {
        self.width + 2.0 * self.margin
    }

    pub fn outer_height(&self) -> f32 {
        self.height + 2.0 * self.margin
    }

    pub fn visibility(&self) -> Visibility {
        self.visibility
    }

    pub fn set_visibility(&mut self, visibility: Visibility) {
        self.visibility = visibility;
    }

    pub fn align(&self) -> (Align, Align) {
        (self.align_x, self.align_y)
    }

    /// How the widget is placed horizontally and vertically in its space.
    pub fn set_align(&mut self, horizontal: Align, vertical: Align) {
        self.align_x = horizontal;
        self.align_y = vertical;
    }

    pub fn margin(&self) -> f32 {
        self.margin
    }

    /// Space kept free around the widget, on every side.
    pub fn set_margin(&mut self, margin: f32) {
        self.margin = margin;
    }

    /// Whether the widget clips (off by default): it and the widgets it places are drawn only
    /// inside its rectangle, and what is cut away of those widgets takes no mouse input. Inside
    /// another widget that clips, only in what both have in common.
    pub fn set_clips(&mut self, clips: bool) {
        self.clips = clips;
    }

    pub fn clips(&self) -> bool {
        self.clips
    }

    pub(crate) fn clip(&self) -> Option<Rect> {
        self.clip
    }

    pub(crate) fn set_clip(&mut self, clip: Option<Rect>) {
        self.clip = clip;
    }

    pub(crate) fn shown(&self) -> bool {
        self.shown
    }

    pub(crate) fn set_shown(&mut self, shown: bool) {
        self.shown = shown;
    }

    pub(crate) fn layer(&self) -> Option<LayerId> {
        self.layer
    }

    pub(crate) fn set_layer(&mut self, layer: Option<LayerId>) {
        self.layer = layer;
    }

    /// The clip for what the widget draws and the widgets it places.
    pub(crate) fn inner_clip(&self) -> Option<Rect> {
        match (self.clip, self.clips) {
            (Some(clip), true) => Some(clip.intersection(&self.rect)),
            (None, true) => Some(self.rect),
            (clip, false) => clip,
        }
    }

    /// Whether the widgets around this one leave `(x, y)` of it.
    pub(crate) fn shows(&self, x: f32, y: f32) -> bool {
        self.clip.is_none_or(|clip| clip.shows(x, y))
    }

    /// The rectangle the widget takes in `space`: the space without the margin, then the
    /// preferred size placed by the alignment.
    pub fn place(&self, space: Rect) -> Rect {
        self.place_with(space, |_| self.height)
    }

    /// `place`, for a widget as high as `height` says for the width it gets.
    pub(crate) fn place_with(&self, space: Rect, height: impl FnOnce(f32) -> f32) -> Rect {
        let inner = space.shrink(self.margin);
        let (left, right) = self.align_x.place(inner.left, inner.right, self.width);
        let height = match self.align_y {
            Align::Fill => 0.0,
            _ => height(right - left),
        };
        let (top, bottom) = self.align_y.place(inner.top, inner.bottom, height);
        Rect::new(left, top, right, bottom)
    }

    /// Whether the visibility alone makes the widget take space (all but `Gone`).
    pub fn default_takes_space(&self) -> bool {
        self.visibility != Visibility::Gone
    }

    /// Whether the visibility alone makes the widget drawn (`Automatic` and `Visible`).
    pub fn default_is_visible(&self) -> bool {
        matches!(self.visibility, Visibility::Automatic | Visibility::Visible)
    }
}

/// A handle to a widget in a `Hud`. `T` is the widget's type, so `Hud::get` returns it
/// without a cast; `WidgetId` alone (`WidgetId<dyn Widget>`) is any widget, as layouts and
/// events hold them. Handles of any types compare equal when they name the same widget.
///
/// A handle to a removed widget names none, also when another has taken its place in the hud.
pub struct WidgetId<T: ?Sized = dyn Widget> {
    index: usize,
    /// Tells widgets apart that had the same index one after another.
    serial: u32,
    _type: PhantomData<fn() -> *const T>,
}

impl<T: ?Sized> WidgetId<T> {
    pub(crate) fn new(index: usize, serial: u32) -> Self {
        Self {
            index,
            serial,
            _type: PhantomData,
        }
    }

    pub(crate) fn index(self) -> usize {
        self.index
    }

    pub(crate) fn serial(self) -> u32 {
        self.serial
    }

    /// The same handle, for any widget type.
    pub fn untyped(self) -> WidgetId {
        WidgetId::new(self.index, self.serial)
    }
}

impl<T: Widget> From<WidgetId<T>> for WidgetId {
    fn from(id: WidgetId<T>) -> Self {
        id.untyped()
    }
}

impl<T: ?Sized> Clone for WidgetId<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: ?Sized> Copy for WidgetId<T> {}

impl<T: ?Sized, U: ?Sized> PartialEq<WidgetId<U>> for WidgetId<T> {
    fn eq(&self, other: &WidgetId<U>) -> bool {
        self.index == other.index && self.serial == other.serial
    }
}

impl<T: ?Sized> Eq for WidgetId<T> {}

impl<T: ?Sized> Hash for WidgetId<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.index.hash(state);
    }
}

impl<T: ?Sized> fmt::Debug for WidgetId<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "WidgetId({})", self.index)
    }
}

/// Something that happened to a widget because of the mouse or the keyboard; read with `Hud::take_events`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UiEvent {
    /// A button was clicked: pressed and released over it, and enabled all the time. Or Enter or Space
    /// was pressed while it had the focus.
    Clicked { widget: WidgetId },
    /// The user changed a scrollbar's value (not reported when the app sets it).
    ValueChanged { widget: WidgetId, value: f64 },
    /// A scrolling area (`ScrollArea`, `ScrollGrid`) is at another position: how far its content
    /// is moved left (`x`) and up (`y`). By the user, or because its size or its content changed;
    /// not reported when the app sets it.
    Scrolled { widget: WidgetId, x: f32, y: f32 },
    /// Enter was pressed on an item of a `ScrollGrid` that has the focus. (A click on an item is one on
    /// its widgets.)
    ItemActivated { widget: WidgetId, item: usize },
    /// The user changed the text of a `TextField` (not reported when the app does). Until the app
    /// takes the events, several changes in a row are one.
    TextChanged { widget: WidgetId },
    /// The user confirmed the text of a `TextField`, with Enter or the on-screen keyboard's action
    /// key. It keeps the focus.
    Confirmed { widget: WidgetId },
    /// A popup or dialog closed (`Hud::open_popup`, `Hud::open_dialog`), and who closed it. Those above
    /// one that closes come before it.
    LayerClosed { layer: LayerId, by: ClosedBy },
    /// The user wants to close a popup or dialog that only the app closes (`Hud::set_ask_to_close`).
    /// Until the app takes the events, several times in a row are one.
    CloseAsked { layer: LayerId },
    /// The user chose a row of a menu, by its id. The menu has closed, and the focus is back where it was.
    MenuChosen { menu: MenuId, row: usize },
}

/// A widget: a part of the UI with a rectangle, drawn with nodes in the hud's scene, that can
/// take mouse and keyboard input. Layouts are widgets that place other widgets (`children`).
///
/// The hud lays widgets out in two passes, from its root widget down: `measure` (children
/// before their parent) lets widgets work out their preferred size, then `arrange` (parents
/// before their children) gives each its rectangle (`WidgetBase::rect`) and lets it place its
/// nodes, and layouts say where their children go. By then widths are known: a layout that needs
/// the height of a child asks for it at the width the child gets (`LayoutContext::outer_height_at`,
/// which comes to `height_at`).
///
/// Positions are in UI units from the hud's top left corner, Y down. Each widget has a node
/// of its own (`LayoutContext::anchor`) at the top left corner of its rectangle, which the hud
/// moves and hides; the widget's own nodes go under it.
///
/// Apps can write their own widgets.
pub trait Widget: Any + Send + Sync {
    fn base(&self) -> &WidgetBase;
    fn base_mut(&mut self) -> &mut WidgetBase;

    /// The widgets this one places, for layouts.
    fn children(&self) -> Vec<WidgetId> {
        Vec::new()
    }

    /// What the widget scrolls with, if it is a scrolling area: the hud then clips the widgets it
    /// places to `Scroll::view`, and scrolls it by finger and by wheel.
    fn as_scroll(&self) -> Option<&Scroll> {
        None
    }

    fn as_scroll_mut(&mut self) -> Option<&mut Scroll> {
        None
    }

    /// Whether the widget takes space in its layout. The default follows the visibility.
    fn takes_space(&self) -> bool {
        self.base().default_takes_space()
    }

    /// Whether the widget is drawn. The default follows the visibility.
    fn is_visible(&self) -> bool {
        self.base().default_is_visible()
    }

    /// Works out the preferred size (`WidgetBase::set_size`), e.g. from a text. Children are
    /// measured first.
    fn measure(&mut self, _cx: &mut LayoutContext) -> Result<()> {
        Ok(())
    }

    /// The height the widget prefers when it is `width` wide (both without its margin). Asked after
    /// everything was measured, and maybe several times in a layout, with different widths.
    ///
    /// By default the preferred height, whatever the width. Only a widget whose height follows from
    /// its width needs its own, like a `Stack` that wraps, and one that holds such a widget and is as
    /// high as it: it passes the question on (`LayoutContext::outer_height_at`).
    fn height_at(&self, _width: f32, _cx: &LayoutContext) -> f32 {
        self.base().height()
    }

    /// Places the widget's nodes in its rectangle (`WidgetBase::rect`, already set), and
    /// returns where its children go.
    fn arrange(&mut self, _cx: &mut LayoutContext) -> Result<Vec<(WidgetId, Rect)>> {
        Ok(Vec::new())
    }

    /// The pointer moved to `(x, y)`, anywhere. Every visible widget hears it, e.g. to light
    /// up while the pointer is over it. It hears it also after the widgets were laid out under a
    /// pointer that stands still. Where the pointer is over a part of the widget that is clipped
    /// away (`WidgetBase::set_clips`), or has left the window, `x` and `y` are infinite.
    fn mouse_move(&mut self, _x: f32, _y: f32, _cx: &mut EventContext) -> Result<()> {
        Ok(())
    }

    /// A button was pressed at `(x, y)`, in this widget's rectangle. Returns whether the widget
    /// takes it: then it gets the drag (`mouse_drag`) and the release (`mouse_up`), wherever
    /// the pointer goes. In a scrolling area, a finger that moves on may turn the press into
    /// scrolling: then comes `mouse_cancel`, unless the widget asked to keep the press
    /// (`EventContext::keep_press`).
    fn mouse_down(&mut self, _x: f32, _y: f32, _cx: &mut EventContext) -> Result<bool> {
        Ok(false)
    }

    /// The pointer moved to `(x, y)` while this widget has the press.
    fn mouse_drag(&mut self, _x: f32, _y: f32, _cx: &mut EventContext) -> Result<()> {
        Ok(())
    }

    /// The button was released at `(x, y)`, after this widget took the press.
    fn mouse_up(&mut self, _x: f32, _y: f32, _cx: &mut EventContext) -> Result<()> {
        Ok(())
    }

    /// The press this widget took is cancelled (a touch turned into a pinch or into scrolling, or
    /// the widget is no longer shown): end it without acting on it, e.g. a button doesn't click.
    /// No `mouse_up` comes.
    fn mouse_cancel(&mut self, _cx: &mut EventContext) -> Result<()> {
        Ok(())
    }

    /// The wheel turned with the pointer at `(x, y)`, in this widget's rectangle (see
    /// `FeatherApp::on_mouse_wheel` for the deltas). Returns whether the widget took it.
    fn mouse_wheel(
        &mut self,
        _delta_x: f32,
        _delta_y: f32,
        _x: f32,
        _y: f32,
        _cx: &mut EventContext,
    ) -> Result<bool> {
        Ok(false)
    }

    /// Whether the widget can have the keyboard focus now: Tab then stops at it, and it gets keys
    /// (`key_pressed`) while it has it. A widget for which this becomes false loses the focus. The hud
    /// draws the frame that shows it (`Hud::set_focus_ring`).
    fn takes_focus(&self) -> bool {
        false
    }

    /// The widgets this one places in the order Tab goes through them, for layouts: as the user reads
    /// them. By default that of `children`.
    fn focus_order(&self) -> Vec<WidgetId> {
        self.children()
    }

    /// What the frame showing the focus goes around and what is scrolled into view, in the hud's
    /// units: the widget, or the part of it the keys work on.
    fn focus_rect(&self) -> Rect {
        self.base().rect()
    }

    /// Whether the widget itself shows that it has the focus: then the hud draws no frame.
    fn draws_focus(&self) -> bool {
        false
    }

    /// The widget got the focus or lost it.
    fn focus_changed(&mut self, _focused: bool, _cx: &mut EventContext) -> Result<()> {
        Ok(())
    }

    /// The widget, which took the press, was clicked or tapped at `(x, y)`. Returns whether that gives
    /// it the focus. By default not, and the click takes the focus from whoever has it: keys like Space
    /// are to stay the app's after a click on a button.
    fn clicked(&mut self, _x: f32, _y: f32, _cx: &mut EventContext) -> Result<bool> {
        Ok(false)
    }

    /// A key was pressed, or repeats, while the widget has the focus. Returns whether the widget takes
    /// it; else it is the hud's (Tab, Esc) or the app's. What a widget took the press of, it also gets
    /// the repeats of; what it returns for those doesn't matter.
    fn key_pressed(&mut self, _input: &KeyInput, _cx: &mut EventContext) -> Result<bool> {
        Ok(false)
    }

    /// The text the widget lets the user edit, and what the on-screen keyboard's action key says. For
    /// one that returns a text, the hud has text input on (`feather::textinput`) while it has the focus,
    /// and tells the on-screen keyboard of every change.
    fn text_to_edit(&self) -> Option<(&TextState, ActionKey)> {
        None
    }

    /// The user typed something, for a focused widget with a `text_to_edit`.
    fn text_input(&mut self, _input: &TextInput, _cx: &mut EventContext) -> Result<()> {
        Ok(())
    }

    /// Sets the preferred size (`WidgetBase::set_size`), for building widgets.
    fn with_size(mut self, width: f32, height: f32) -> Self
    where
        Self: Sized,
    {
        self.base_mut().set_size(width, height);
        self
    }

    /// Sets the preferred width alone (`WidgetBase::set_width`), for building widgets.
    fn with_width(mut self, width: f32) -> Self
    where
        Self: Sized,
    {
        self.base_mut().set_width(width);
        self
    }

    /// Sets the preferred height alone (`WidgetBase::set_height`), for building widgets.
    fn with_height(mut self, height: f32) -> Self
    where
        Self: Sized,
    {
        self.base_mut().set_height(height);
        self
    }

    /// Sets the alignment (`WidgetBase::set_align`), for building widgets.
    fn with_align(mut self, horizontal: Align, vertical: Align) -> Self
    where
        Self: Sized,
    {
        self.base_mut().set_align(horizontal, vertical);
        self
    }

    /// Sets the margin (`WidgetBase::set_margin`), for building widgets.
    fn with_margin(mut self, margin: f32) -> Self
    where
        Self: Sized,
    {
        self.base_mut().set_margin(margin);
        self
    }

    /// Makes the widget clip or not (`WidgetBase::set_clips`), for building widgets.
    fn with_clips(mut self, clips: bool) -> Self
    where
        Self: Sized,
    {
        self.base_mut().set_clips(clips);
        self
    }

    /// Sets the visibility (`WidgetBase::set_visibility`), for building widgets.
    fn with_visibility(mut self, visibility: Visibility) -> Self
    where
        Self: Sized,
    {
        self.base_mut().set_visibility(visibility);
        self
    }
}

/// The transform putting the hud's unit square (`0..1` on X and Y) over `rect`, given in UI
/// units relative to a widget's top left corner (Y down), at depth `z`: nodes with a greater
/// `z` are drawn over the others.
pub fn quad_transform(rect: Rect, z: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(rect.left, -rect.bottom, z))
        * Mat4::from_nonuniform_scale(rect.width(), rect.height(), 1.0)
}

/// The transform putting a node at `(x, y)` relative to a widget's top left corner (Y down),
/// at depth `z`.
pub fn position_transform(x: f32, y: f32, z: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(x, -y, z))
}

/// What a widget gets while being measured and arranged.
pub struct LayoutContext<'a> {
    pub(crate) scene: &'a mut Scene,
    pub(crate) anchor: usize,
    pub(crate) square: usize,
    pub(crate) store: &'a Store,
    /// The widgets being asked for their height, each by the one before.
    pub(crate) asked: RefCell<Vec<WidgetId>>,
}

impl LayoutContext<'_> {
    /// The hud's scene, where the widget's nodes are.
    pub fn scene(&mut self) -> &mut Scene {
        self.scene
    }

    /// The widget's node: at the top left corner of its rectangle, with Y up as everywhere in
    /// the scene (so Y down in the widget is -Y here; `quad_transform` and
    /// `position_transform` convert). The widget's nodes go under it.
    pub fn anchor(&self) -> usize {
        self.anchor
    }

    /// The hud's square mesh, `0..1` on X and Y; see `quad_transform`.
    pub fn square_mesh(&self) -> usize {
        self.square
    }

    /// Another widget (not the one being laid out), e.g. a layout's child.
    pub fn widget(&self, id: WidgetId) -> Option<&dyn Widget> {
        self.store.get(id)
    }

    /// The height widget `id` prefers, with its margins, in a space `width` wide: what a layout
    /// gives a child that is to be as high as it likes. Zero if it takes no space or isn't in the
    /// hud.
    pub fn outer_height_at(&self, id: WidgetId, width: f32) -> f32 {
        let Some(widget) = self.widget(id).filter(|w| w.takes_space()) else {
            return 0.0;
        };
        // A widget that is, by mistake, in itself would ask forever.
        if self.asked.borrow().contains(&id) {
            return 0.0;
        }
        self.asked.borrow_mut().push(id);
        let base = widget.base();
        let inner = (width - 2.0 * base.margin).max(0.0);
        let (left, right) = base.align_x.place(0.0, inner, base.width);
        let height = widget.height_at(right - left, self);
        self.asked.borrow_mut().pop();
        height + 2.0 * base.margin
    }

    /// Creates a transparent node under the widget's anchor drawing the square mesh with
    /// `material` (none: not drawn until it gets one).
    pub fn create_quad(&mut self, material: Option<usize>) -> Result<usize> {
        let node = self.scene.create_node(None, self.anchor)?;
        let scene = &mut *self.scene;
        let n = scene.get_node_mut(node).unwrap();
        n.set_transparent(true);
        n.set_mesh(self.square);
        if let Some(material) = material {
            scene.node_set_material(node, material)?;
        }
        Ok(node)
    }

    /// Sets a node's transform (see `quad_transform` and `position_transform`).
    pub fn set_transform(&mut self, node: usize, transform: Mat4) -> Result<()> {
        self.scene
            .get_node_mut(node)
            .ok_or_else(|| anyhow!("node {node} not found"))?
            .set_transform(transform);
        Ok(())
    }
}

/// What a widget gets while handling the mouse and the keyboard.
pub struct EventContext<'a> {
    pub(crate) scene: &'a mut Scene,
    pub(crate) anchor: usize,
    pub(crate) id: WidgetId,
    /// The widget's rectangle and, if it is clipped, what is left of it.
    pub(crate) rect: Rect,
    pub(crate) clip: Option<Rect>,
    pub(crate) events: &'a mut Vec<UiEvent>,
    pub(crate) relayout: &'a mut bool,
    pub(crate) keep_press: &'a mut bool,
}

impl EventContext<'_> {
    /// The hud's scene, where the widget's nodes are.
    pub fn scene(&mut self) -> &mut Scene {
        self.scene
    }

    /// The widget's node (see `LayoutContext::anchor`).
    pub fn anchor(&self) -> usize {
        self.anchor
    }

    /// The handle of the widget handling the event.
    pub fn id(&self) -> WidgetId {
        self.id
    }

    /// Whether `(x, y)` is over the widget: in its rectangle, and not where that is clipped away
    /// (`WidgetBase::set_clips`).
    pub fn is_over(&self, x: f32, y: f32) -> bool {
        self.rect.contains(x, y) && self.clip.is_none_or(|clip| clip.shows(x, y))
    }

    /// Reports an event to the app (`Hud::take_events`).
    pub fn emit(&mut self, event: UiEvent) {
        self.events.push(event);
    }

    /// `emit`, but not again right after the same event, which the app hasn't taken yet.
    pub(crate) fn emit_once(&mut self, event: UiEvent) {
        if self.events.last() != Some(&event) {
            self.events.push(event);
        }
    }

    /// Asks the hud to lay the widgets out again before they are next drawn, e.g. after the
    /// widget's size or contents changed.
    pub fn request_layout(&mut self) {
        *self.relayout = true;
    }

    /// Called from `mouse_down` by a widget that is dragged itself, like a slider: no scrolling
    /// area around it takes the press away when the finger moves.
    pub fn keep_press(&mut self) {
        *self.keep_press = true;
    }

    /// Gives `node` the material `material`, if it has another one.
    pub fn set_material(&mut self, node: usize, material: usize) -> Result<()> {
        let current = self.scene.get_node(node).and_then(|n| n.get_material());
        if current != Some(material) {
            self.scene.node_set_material(node, material)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alignment_places_the_preferred_size_inside_the_margin() {
        let mut base = WidgetBase::new();
        base.set_size(20.0, 10.0);
        base.set_margin(5.0);
        let space = Rect::new(0.0, 0.0, 100.0, 50.0);

        assert_eq!(base.place(space), Rect::new(5.0, 5.0, 95.0, 45.0));
        base.set_align(Align::Start, Align::End);
        assert_eq!(base.place(space), Rect::new(5.0, 35.0, 25.0, 45.0));
        base.set_align(Align::Center, Align::Center);
        assert_eq!(base.place(space), Rect::new(40.0, 20.0, 60.0, 30.0));
        base.set_align(Align::End, Align::Start);
        assert_eq!(base.place(space), Rect::new(75.0, 5.0, 95.0, 15.0));

        // Less space than the preferred size: the widget shrinks to fit.
        assert_eq!(
            base.place(Rect::new(0.0, 0.0, 20.0, 12.0)),
            Rect::new(5.0, 5.0, 15.0, 7.0)
        );
        assert_eq!((base.outer_width(), base.outer_height()), (30.0, 20.0));
    }

    #[test]
    fn visibility_decides_space_and_drawing() {
        let mut base = WidgetBase::new();
        let cases = [
            (Visibility::Automatic, true, true),
            (Visibility::Visible, true, true),
            (Visibility::Invisible, true, false),
            (Visibility::Gone, false, false),
        ];
        for (visibility, space, drawn) in cases {
            base.set_visibility(visibility);
            assert_eq!(base.default_takes_space(), space, "{visibility:?}");
            assert_eq!(base.default_is_visible(), drawn, "{visibility:?}");
        }
    }

    #[test]
    fn quads_cover_their_rectangle_with_y_down() {
        let transform = quad_transform(Rect::from_size(10.0, 20.0, 30.0, 40.0), 0.5);
        let corner = |x: f32, y: f32| {
            let p = transform * feather::math::Vec4::new(x, y, 0.0, 1.0);
            (p.x, p.y, p.z)
        };
        // The square's bottom left corner is the rectangle's bottom left corner, Y flipped.
        assert_eq!(corner(0.0, 0.0), (10.0, -60.0, 0.5));
        assert_eq!(corner(1.0, 1.0), (40.0, -20.0, 0.5));
    }

    #[test]
    fn handles_of_any_type_compare_by_widget() {
        struct A;
        let a: WidgetId<A> = WidgetId::new(3, 7);
        let any: WidgetId = a.untyped();
        assert_eq!(a, any);
        assert_ne!(any, WidgetId::<A>::new(4, 7));
        assert_ne!(any, WidgetId::<A>::new(3, 8));
    }
}
