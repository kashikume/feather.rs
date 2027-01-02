use crate::scene::Scene;
use crate::storageprovider::StorageProvider;
use crate::textinput::TextInput;
use anyhow::Result;
use std::time::Instant;
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

pub use crate::click::Click;
pub use crate::display::{Display, Insets};
pub use crate::zoom::{Zoom, ZoomPhase, ZOOM_PER_WHEEL_LINE, ZOOM_WHEEL_END_DELAY};

/// Where a texture scene is drawn (`FeatherApp::get_texture_scene`): the scene texture `atlas`
/// (a handle, see `Atlas::scene_texture`) of the scene whose `Scene::get_id` is `scene`, one of
/// the window's scenes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SceneTextureTarget {
    pub scene: u64,
    pub atlas: usize,
}

/// What moves the pointer (`FeatherApp::on_pointer_kind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerKind {
    /// A mouse (or a touchpad).
    Mouse,
    /// A finger on a touch screen, passed on as the mouse's left button (held still, it is the
    /// right one: `FeatherApp::on_click`).
    Touch,
}

impl PointerKind {
    /// What an app can assume until `FeatherApp::on_pointer_kind` tells it otherwise: a finger
    /// on Android, a mouse elsewhere.
    pub const INITIAL: Self = if cfg!(target_os = "android") {
        Self::Touch
    } else {
        Self::Mouse
    };
}

/// What an app built on the engine provides: its scenes, and what it does every frame and on
/// input.
///
/// Mouse positions are in pixels of the window's drawing area (physical pixels, like the
/// rendered image), from its top left corner, with Y going down.
pub trait FeatherApp {
    fn on_create(&mut self) -> Result<()>;
    /// Called for every frame after `on_update`, once the GPU has what the scenes need.
    fn on_render(&mut self) -> Result<()>;
    /// Called for every frame, before it is drawn: puts the scenes in the state to show at
    /// `time`, in seconds since the engine started.
    ///
    /// Move things by `time`, not by a clock read here (`on_frame_moment` has it as an `Instant`). With `FramePacing::Display` (the default)
    /// the calls come one display refresh apart, but now and then one is late and the next
    /// early, though the display shows both in turn. `time` leaves that out: it goes on as evenly
    /// as the display, so what moves at a constant speed looks smooth. It stays within a
    /// few milliseconds of the real time (up to 0.1 s for a moment, when the frame rate drops
    /// suddenly) and never goes back. With `Uncapped` it is the real time.
    ///
    /// What is set here is seen a little later, as the frame waits for its turn on the display:
    /// on Windows about two or three refreshes (33 to 50 ms at 60 Hz). To follow something the
    /// user hears, show where it will be then.
    ///
    /// An error ends the app.
    fn on_update(&mut self, time: f32) -> Result<()>;

    /// Called right before every `on_update`: the same moment as its `time`, for what has a
    /// clock of its own, e.g. `Voice::position_at` of feather-audio. It goes on as evenly as
    /// `time`, never back, and can be a little before or after `Instant::now()`.
    fn on_frame_moment(&mut self, _moment: Instant) {}

    fn on_destroy(&mut self);

    fn get_num_scenes_to_render(&self) -> usize;
    /// Scene `scene_index` (`0..get_num_scenes_to_render()`), drawn through its active camera
    /// over the scenes before it.
    fn get_scene_to_render(&mut self, scene_index: usize) -> &mut Scene;

    /// How many scenes are drawn into textures: every frame, before the window's scenes, each
    /// texture scene is drawn through its active camera into a scene texture
    /// (`Atlas::scene_texture`) of one of the window's scenes, which samples it like an image.
    /// None by default.
    fn get_num_texture_scenes(&self) -> usize {
        0
    }

    /// Texture scene `index` (`0..get_num_texture_scenes()`) and the scene texture it is drawn
    /// into. Its camera's aspect is the texture's. A texture scene can't be one of the window's
    /// scenes too, and its own scene textures stay empty (no nesting).
    fn get_texture_scene(&mut self, _index: usize) -> (&mut Scene, SceneTextureTarget) {
        unreachable!("the app has no texture scenes")
    }

    /// Called when a key is pressed (not for auto-repeat). `key` is the physical key, so it
    /// doesn't depend on the keyboard layout.
    fn on_key_pressed(&mut self, _key: KeyCode) -> Result<()> {
        Ok(())
    }

    /// Called when a key `on_key_pressed` was called for is held down and repeats, as often as the
    /// user's system repeats keys: for Backspace and the arrows in a text, or a list to step through.
    fn on_key_repeated(&mut self, _key: KeyCode) -> Result<()> {
        Ok(())
    }

    /// Called when a key `on_key_pressed` was called for is let go; also, for every key still
    /// down, when the window loses the focus (the key may be let go in another window).
    fn on_key_released(&mut self, _key: KeyCode) -> Result<()> {
        Ok(())
    }

    /// Called with what the user types, between `textinput::start` and `textinput::stop`. The keys
    /// still come too, each before the text it makes.
    ///
    /// After taking the text over the app calls `textinput::set`; see `textinput` for the rules. On
    /// Android it needs the activity's help (`androidtext`).
    fn on_text_input(&mut self, _input: &TextInput) -> Result<()> {
        Ok(())
    }

    /// Called when Android's on-screen keyboard covers another part of the window: `height` pixels at
    /// its bottom, 0 when it is hidden. A floating keyboard covers nothing in this sense, so 0
    /// doesn't say that there is none. The window keeps its size: move what is typed into above it.
    /// A frame is drawn after it. Not called while it is 0 from the start, and never on Windows.
    fn on_keyboard_area_changed(&mut self, _height: u32) -> Result<()> {
        Ok(())
    }

    /// Called with the size of the window's drawing area in pixels: once before the first
    /// frame, whenever it changes (not while the window is minimized), and after the engine
    /// resumes from `Suspended` (Android: back from the background).
    fn on_resized(&mut self, _width: u32, _height: u32) -> Result<()> {
        Ok(())
    }

    /// Called with what the app should know of the screen: how many pixels a density-independent
    /// pixel has, and how far the camera cutout, rounded corners and system bars reach into the
    /// window (`Display`). Once before the first `on_resized`, then whenever one of the values
    /// changes, always with all of them; a frame is drawn after it, also when the app rests.
    ///
    /// The window's size may change at the same moment: this can come before or after the
    /// `on_resized` that belongs to it, so lay out again in both. While the app is in the
    /// background it isn't called; what changed meanwhile comes right before the `on_resized` of
    /// coming back.
    ///
    /// On Android this needs the activity's help (`androiddisplay`): without it the safe area is
    /// zero, and the scale factor stays what it was at the start. The safe area may come only after
    /// the first frames.
    fn on_display_changed(&mut self, _display: &Display) -> Result<()> {
        Ok(())
    }

    /// Called when the pointer changes between a mouse and a finger, before the first mouse or
    /// zoom call that comes from the other one. Until the first call it is
    /// `PointerKind::INITIAL`. With `app::set_mouse_as_finger` it comes once, after
    /// `on_create`. For what should differ: a finger dragged pulls the view along, a mouse may
    /// turn it.
    fn on_pointer_kind(&mut self, _kind: PointerKind) -> Result<()> {
        Ok(())
    }

    /// Called when the mouse pointer moves over the window, to `(x, y)`.
    fn on_mouse_moved(&mut self, _x: f32, _y: f32) -> Result<()> {
        Ok(())
    }

    /// Called when the mouse pointer leaves the window.
    fn on_mouse_left(&mut self) -> Result<()> {
        Ok(())
    }

    /// Called when a mouse button is pressed (`pressed`) or released, with the pointer at
    /// `(x, y)`: at once, so this is where to show that something is pressed. What the press
    /// turned out to be, a click or a drag, is told after the release (`on_click`).
    fn on_mouse_button(
        &mut self,
        _button: MouseButton,
        _pressed: bool,
        _x: f32,
        _y: f32,
    ) -> Result<()> {
        Ok(())
    }

    /// Called when a press was released without having been dragged: a click, right after the
    /// release's `on_mouse_button`. The second click of a double one has `click.count` 2; the
    /// first was told before, with 1, as nobody knew that a second would come. A drag, a pinch
    /// and a cancelled press make no click.
    ///
    /// A finger held still (`touch::HOLD_TIME`) is a right click when it lifts: the left button's
    /// press is cancelled (`on_mouse_cancelled`), and the right one is pressed and released.
    ///
    /// The engine doesn't know what is under the pointer: leave out the clicks whose press the
    /// app's UI took.
    fn on_click(&mut self, _click: Click) -> Result<()> {
        Ok(())
    }

    /// Called when the mouse wheel turns, with the pointer at `(x, y)`. `delta_y` is in lines,
    /// positive when the wheel turns away from the user (scrolling up); `delta_x` is positive to
    /// the right. Touchpads, which report pixels, are converted at `PIXELS_PER_WHEEL_LINE`.
    fn on_mouse_wheel(&mut self, _delta_x: f32, _delta_y: f32, _x: f32, _y: f32) -> Result<()> {
        Ok(())
    }

    /// Called when the press of the left button is cancelled: a touch turned into a pinch or,
    /// held still, into a right click, or the system took it over, as for a swipe from the
    /// screen's edge (Android). End what the press started without acting on it (no click); the
    /// pointer is gone (`on_mouse_left` follows) and no release comes.
    fn on_mouse_cancelled(&mut self) -> Result<()> {
        Ok(())
    }

    /// Called when the user zooms: the mouse wheel (Windows: every turn, also passed to
    /// `on_mouse_wheel`, at `ZOOM_PER_WHEEL_LINE` a line), two fingers pinching (Android). Each
    /// gesture is `ZoomPhase::Started`, any number of `Changed`, then `Ended`; the wheel's ends
    /// once it has been still for `ZOOM_WHEEL_END_DELAY`, or at a mouse button or the pointer
    /// leaving. Multiply the app's scale by `zoom.factor`, keeping what is under
    /// `(zoom.x, zoom.y)` under it.
    fn on_zoom(&mut self, _zoom: Zoom) -> Result<()> {
        Ok(())
    }

    /// Called when the user closes the window (Windows: its X, Alt+F4, its menu, the taskbar): whether
    /// it may close. By default it may.
    ///
    /// After `false` everything goes on, and a frame is drawn, also when the app rests: open a
    /// dialog of the app's here, e.g. about unsaved changes, and end with `app::request_exit`, which
    /// doesn't ask. A minimized window is restored, so that the dialog is seen. Closing again, also
    /// while the dialog is open, calls this again. An error is logged and keeps the window open.
    ///
    /// Not called when Windows shuts down or the user signs out, and never on Android, where the
    /// activity handles back.
    fn on_close_requested(&mut self) -> Result<bool> {
        Ok(true)
    }

    /// The app goes to the background: on Android another app is in front or the screen is off;
    /// in Windows debug builds, F9. Nothing is drawn until it is resumed. On Android the process
    /// may be killed after this without `on_destroy`: save here the state that should survive
    /// (e.g. through a `StorageProvider`). An error is logged; suspending goes on.
    fn on_suspended(&mut self) -> Result<()> {
        Ok(())
    }

    /// The app is back from the background, after `on_suspended`: go on with what was stopped
    /// there (e.g. sound). `on_resized` has been called with the window's size, and before it
    /// `on_display_changed` if something changed.
    fn on_resumed(&mut self) -> Result<()> {
        Ok(())
    }

    /// Text for the window's title bar. `None` leaves the title the window was created with.
    /// The engine applies this at startup and after each key press or mouse click.
    fn window_title(&self) -> Option<String> {
        None
    }

    /// Where the engine may keep its own files between runs: the pipeline cache
    /// (`feather/pipeline_cache.bin`), which makes the next start create pipelines faster,
    /// especially on Android. `None` (the default) keeps nothing. Read when the engine starts,
    /// is suspended and is destroyed.
    fn storage(&self) -> Option<&dyn StorageProvider> {
        None
    }

    /// Whether nodes of an instanced shader (one with an instance block, see `InstanceBlock`)
    /// that differ only in their instance values are drawn together, as instances of one draw
    /// call. Read every frame. On by default; turning it off draws every node with a call of
    /// its own, for checking that the picture doesn't change and comparing timings.
    fn instancing(&self) -> bool {
        true
    }

    /// How often frames are drawn: one per display refresh (the default), or as many as the
    /// GPU can. Read every frame; a change makes a new swapchain, which takes a moment.
    fn frame_pacing(&self) -> FramePacing {
        FramePacing::default()
    }

    /// When the next frame is needed. Asked after every frame; `NextFrame::Now` by default, so
    /// that every refresh is drawn. An app that shows something standing still saves battery with
    /// `WhenNeeded`: nothing is drawn or updated then, and the loop sleeps.
    ///
    /// Whatever the answer, the engine draws after input, a new size, `on_display_changed`, coming
    /// back from the background and `app::request_frame`, while an animation of a scene it draws runs
    /// (`Scene::add_animation`), and while a finger or a mouse button is down; then two frames
    /// more. The app answers for the rest: an `Animator` of its own, what it moves in `on_update`, a
    /// `Hud` (feather-ui's `needs_frame`). What another thread has finished is asked for with
    /// `request_frame`. A change nobody asks a frame for isn't seen until the next one; to find
    /// those, run a debug build with the environment variable `FEATHER_CHECK_REST` set.
    fn next_frame(&self) -> NextFrame {
        NextFrame::Now
    }

    /// How the engine renders: multisampling and sample-rate shading. Read once, when the
    /// engine starts.
    fn render_settings(&self) -> RenderSettings {
        RenderSettings::default()
    }

    /// Called every frame, once the engine has collected what to draw, with how much it draws
    /// (e.g. to show it on screen).
    fn on_frame_stats(&mut self, _stats: &FrameStats) {}
}

/// What the engine draws in a frame (`FeatherApp::on_frame_stats`): the stats of each scene,
/// and the time taken to collect the draws.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameStats {
    /// The stats of every scene, by index (`FeatherApp::get_scene_to_render`). A scene without
    /// a camera isn't drawn: it has no draws, but its resources are counted.
    pub scenes: Vec<SceneStats>,
    /// The stats of every texture scene, by index (`FeatherApp::get_texture_scene`), then of
    /// every mirror drawn (`Scene::add_mirror`; those out of view aren't).
    pub texture_scenes: Vec<SceneStats>,
    /// How long the engine took to collect the draws of every scene and pack their uniforms, in
    /// seconds (`timings`: `draw_items` + `sort` + `pack`).
    pub collect_time: f32,
    /// Where the frame's time went on the CPU.
    pub timings: FrameTimings,
    /// Where an earlier frame's time went on the GPU (usually one of the last three: reading
    /// the times never waits for the GPU). `None` for the first frames, after the window's
    /// size changes, and when the GPU has no timestamps.
    pub gpu: Option<GpuTimings>,
    /// What the frame's main and texture passes bound (shadow passes apart).
    pub binds: BindCounts,
}

/// Where a frame's time went on the GPU (`FrameStats::gpu`), in seconds, in the order the GPU
/// does it. Uploading meshes and images isn't in them.
///
/// `total` is what the frame took. The parts split it by when each was finished, which isn't
/// always what each costs: a GPU may start on a pass while it still draws the one before (tile
/// based ones process the main pass's vertices during the shadow passes), and that work isn't
/// in the later part. To learn what something costs, turn it off and compare the totals.
///
/// The GPU's clock changes with its load and temperature, and the times with it, even twofold:
/// compare times taken one after the other, under the same load.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GpuTimings {
    /// The shadow passes of every scene.
    pub shadows: f32,
    /// The texture scenes (`FeatherApp::get_texture_scene`) and mirrors, with their mipmaps.
    pub textures: f32,
    /// The main pass: every scene of the window, with the multisampling resolve.
    pub main: f32,
}

impl std::ops::AddAssign for GpuTimings {
    fn add_assign(&mut self, other: Self) {
        self.shadows += other.shadows;
        self.textures += other.textures;
        self.main += other.main;
    }
}

impl GpuTimings {
    /// Every part multiplied by `factor` (e.g. `1 / frames` to average a sum).
    pub fn scaled(&self, factor: f32) -> Self {
        Self {
            shadows: self.shadows * factor,
            textures: self.textures * factor,
            main: self.main * factor,
        }
    }

    /// All the parts added together.
    pub fn total(&self) -> f32 {
        self.shadows + self.textures + self.main
    }
}

/// Where a frame's time went on the CPU (`FrameStats::timings`), in seconds, in the order the
/// engine spends it. Together they make up nearly the whole frame; what is left out (handling
/// window events, the app's `on_frame_stats`) is small. With `FramePacing::Display` that is a
/// display refresh, however little the engine does.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameTimings {
    /// Before anything else, waiting for an earlier frame to finish on the GPU and for a
    /// swapchain image: time spent waiting for the GPU or the display. With
    /// `FramePacing::Display` it is most of what the frame leaves of the refresh; with
    /// `Uncapped`, large when the GPU, not the CPU, sets the frame rate.
    pub wait: f32,
    /// The app's `on_frame_moment` and `on_update`.
    pub update: f32,
    /// Getting the scenes ready: animations, new meshes placed in mesh buffers, node transforms
    /// and uniforms (`Scene::update_nodes`).
    pub prepare: f32,
    /// Bringing the GPU in line with the scenes (uploading new meshes and atlases, releasing
    /// removed ones), then the app's `on_render`.
    pub sync: f32,
    /// Walking the scenes' nodes and culling them (`Scene::draw_items`).
    pub draw_items: f32,
    /// Sorting the draws (`sort_for_rendering`).
    pub sort: f32,
    /// The rest of collecting the draws: pipelines, textures, the shadow casters and packing
    /// every draw's uniforms.
    pub pack: f32,
    /// Copying the uniforms into the frame's GPU buffer and finding the draws' descriptor sets.
    pub upload: f32,
    /// Recording the command buffer.
    pub record: f32,
    /// Submitting and presenting the *previous* frame (this frame's isn't done when its stats
    /// are reported). Some drivers wait for the display here.
    pub present: f32,
}

impl std::ops::AddAssign for FrameTimings {
    fn add_assign(&mut self, other: Self) {
        self.update += other.update;
        self.prepare += other.prepare;
        self.sync += other.sync;
        self.wait += other.wait;
        self.draw_items += other.draw_items;
        self.sort += other.sort;
        self.pack += other.pack;
        self.upload += other.upload;
        self.record += other.record;
        self.present += other.present;
    }
}

impl FrameTimings {
    /// Every part multiplied by `factor` (e.g. `1 / frames` to average a sum).
    pub fn scaled(&self, factor: f32) -> Self {
        Self {
            update: self.update * factor,
            prepare: self.prepare * factor,
            sync: self.sync * factor,
            wait: self.wait * factor,
            draw_items: self.draw_items * factor,
            sort: self.sort * factor,
            pack: self.pack * factor,
            upload: self.upload * factor,
            record: self.record * factor,
            present: self.present * factor,
        }
    }

    /// All the parts added together.
    pub fn total(&self) -> f32 {
        self.update
            + self.prepare
            + self.sync
            + self.wait
            + self.draw_items
            + self.sort
            + self.pack
            + self.upload
            + self.record
            + self.present
    }
}

/// How many times a frame's command buffer binds things (`FrameStats::binds`): what sorting the
/// draws saves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BindCounts {
    /// Pipelines bound: one per change of shader (or transparency).
    pub pipelines: usize,
    /// Draws whose descriptor sets differ from the previous draw's (another material's
    /// textures).
    pub descriptor_sets: usize,
    /// Descriptor set binds issued: one per draw whose sets or uniform offsets differ from the
    /// previous draw's. Draws whose uniform blocks are all shared (`SharedBlocks`) don't need
    /// one.
    pub descriptor_set_calls: usize,
    /// Vertex and index buffers bound: one per change of mesh buffer.
    pub vertex_buffers: usize,
}

impl std::ops::AddAssign for BindCounts {
    fn add_assign(&mut self, other: Self) {
        self.pipelines += other.pipelines;
        self.descriptor_sets += other.descriptor_sets;
        self.descriptor_set_calls += other.descriptor_set_calls;
        self.vertex_buffers += other.vertex_buffers;
    }
}

impl FrameStats {
    /// The stats of every scene, texture scenes included, added together.
    pub fn total(&self) -> SceneStats {
        SceneStats::sum(self.scenes.iter().chain(&self.texture_scenes))
    }
}

/// What the engine draws of one scene in a frame, and the scene's resources (`FrameStats`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SceneStats {
    /// Nodes drawn in the main pass (the C++ engine's `nodesRendered`).
    pub draws: usize,
    /// Draw calls issued for them: fewer than `draws` when nodes of an instanced shader are
    /// drawn together.
    pub draw_calls: usize,
    /// Triangles in those draws, every node's counted, whether or not they end up on the
    /// screen: what the GPU's vertex work grows with.
    pub triangles: usize,
    /// Nodes left out of the main pass because their mesh is outside the camera's view
    /// (frustum culling, see `bounds`).
    pub culled: usize,
    /// Shadow casters drawn into the scene's shadow map.
    pub shadow_draws: usize,
    /// Draw calls issued for them: casters with the same mesh are drawn together.
    pub shadow_draw_calls: usize,
    /// Triangles drawn into the scene's shadow map.
    pub shadow_triangles: usize,
    /// Nodes in the scene (`Scene::nodes`), visible or not.
    pub nodes: usize,
    /// Nodes whose uniforms were recomputed this frame (`Scene::nodes_updated`): those whose
    /// own, material's or parent's uniforms changed.
    pub nodes_updated: usize,
    /// Meshes in the scene (`Scene::meshes`).
    pub meshes: usize,
    /// Mesh buffers in the scene (`Scene::buffers`): the vertex and index buffers its meshes
    /// are packed into.
    pub mesh_buffers: usize,
    /// Atlases (textures) in the scene (`Scene::atlases`).
    pub atlases: usize,
}

impl SceneStats {
    /// Counts the main pass's nodes, draw calls and triangles in `draws`, the scene's.
    pub(crate) fn count_draws(&mut self, draws: &[crate::commandbuffers::GpuDraw]) {
        self.draws = draws.iter().map(|d| d.instance_count as usize).sum();
        self.draw_calls = draws.len();
        self.triangles = draws.iter().map(|d| d.triangles()).sum();
    }

    /// `stats` added together.
    pub fn sum<'a>(stats: impl IntoIterator<Item = &'a SceneStats>) -> SceneStats {
        stats
            .into_iter()
            .fold(SceneStats::default(), |a, b| SceneStats {
                draws: a.draws + b.draws,
                draw_calls: a.draw_calls + b.draw_calls,
                triangles: a.triangles + b.triangles,
                culled: a.culled + b.culled,
                shadow_draws: a.shadow_draws + b.shadow_draws,
                shadow_draw_calls: a.shadow_draw_calls + b.shadow_draw_calls,
                shadow_triangles: a.shadow_triangles + b.shadow_triangles,
                nodes: a.nodes + b.nodes,
                nodes_updated: a.nodes_updated + b.nodes_updated,
                meshes: a.meshes + b.meshes,
                mesh_buffers: a.mesh_buffers + b.mesh_buffers,
                atlases: a.atlases + b.atlases,
            })
    }
}

/// How often frames are drawn (`FeatherApp::frame_pacing`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FramePacing {
    /// One frame per display refresh (Vulkan's `FIFO`), each shown for one refresh, with
    /// times as even (`FeatherApp::on_update`). For everything a user looks at.
    #[default]
    Display,
    /// As many frames as the GPU can draw (`MAILBOX`, else `IMMEDIATE`; `FIFO` when the device
    /// has neither), for benchmarks: frame times then show what a frame costs. The updates come
    /// unevenly, so what moves smoothly judders. Most frames are never shown; they cost power
    /// and heat all the same, which matters most on a phone. The driver may still have a limit
    /// (the Adreno X1-85's: two frames per refresh).
    Uncapped,
}

/// When the next frame is needed (`FeatherApp::next_frame`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NextFrame {
    /// At the next refresh: something moves.
    #[default]
    Now,
    /// At this moment, if nothing happens before: a clock, a blinking cursor. `on_update` is then
    /// called with the real time, not one as even as the display.
    At(Instant),
    /// When something happens.
    WhenNeeded,
}

/// How the engine renders (`FeatherApp::render_settings`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RenderSettings {
    /// The most samples per pixel for multisample antialiasing (1, 2, 4, 8, 16, 32 or 64); the
    /// engine takes the largest count up to this that the device supports. 1 turns MSAA off.
    /// The default, 4, costs little on tile-based GPUs and is the usual balance on desktop.
    pub max_msaa_samples: u32,
    /// Sample-rate shading: with MSAA, run the fragment shader for several samples of a pixel
    /// (at least 20% of them), smoothing the inside of textured surfaces as well as their
    /// edges, at the cost of more shader work. Used only if the device supports it. Off by
    /// default.
    pub sample_shading: bool,
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self {
            max_msaa_samples: 4,
            sample_shading: false,
        }
    }
}

/// How many pixels of touchpad scrolling make one line of `FeatherApp::on_mouse_wheel`.
pub const PIXELS_PER_WHEEL_LINE: f32 = 20.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_timings_add_up_and_scale() {
        let frame = FrameTimings {
            update: 0.001,
            wait: 0.004,
            pack: 0.002,
            present: 0.003,
            ..FrameTimings::default()
        };
        assert!((frame.total() - 0.010).abs() < 1e-6);
        let mut sum = FrameTimings::default();
        sum += frame;
        sum += frame;
        let mean = sum.scaled(0.5);
        assert!((mean.wait - 0.004).abs() < 1e-6);
        assert!((mean.total() - 0.010).abs() < 1e-6);
        assert_eq!(mean.sort, 0.0);
    }
}
