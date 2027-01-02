use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Result};
use vulkanalia::loader::{LibloadingLoader, LIBRARY};
use vulkanalia::prelude::v1_0::*;
use winit::application::ApplicationHandler;
use winit::event::{
    ElementState, MouseButton, MouseScrollDelta, Touch, TouchPhase, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
#[cfg(not(target_os = "android"))]
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
use winit::window::{Fullscreen, Icon, Window, WindowAttributes, WindowId};

use vulkanalia::vk::ExtDebugUtilsExtension;
use vulkanalia::vk::KhrSurfaceExtension;
use vulkanalia::vk::KhrSwapchainExtension;

/// Set by `request_exit`, checked by `App::run`'s loop.
static EXIT_REQUESTED: AtomicBool = AtomicBool::new(false);
/// Wakes `App::run`'s loop (`wake_loop`).
static LOOP_PROXY: Mutex<Option<EventLoopProxy<()>>> = Mutex::new(None);

/// A window icon (`WindowAttributes::with_window_icon`) from PNG data, e.g. built into the
/// program with `include_bytes!`. Any PNG colour type and bit depth is accepted (see
/// `imagedecoder::decode_rgba`).
pub fn window_icon_from_png(png: &[u8]) -> Result<Icon> {
    let image = Atlas::new_from_image_bytes(png, None, ColorSpace::Srgb)?;
    let (width, height) = (image.get_width(), image.get_height());
    Ok(Icon::from_rgba(image.get_pixels().to_vec(), width, height)?)
}

/// Asks `App::run` to end its loop, destroying the engine and the app, as closing the window
/// does, but without asking the app (`FeatherApp::on_close_requested`). Can be called from any
/// thread.
///
/// For an app that ends by itself, as after asking about unsaved changes, and for Android, where
/// nothing closes the window: when the activity is finished (back), winit
/// 0.30 doesn't end its loop, so the activity asks for it through this (a JNI call from its
/// back handler; see the test app's `android.rs`).
pub fn request_exit() {
    EXIT_REQUESTED.store(true, Ordering::SeqCst);
    wake_loop();
}

/// Set by `set_mouse_as_finger`, read when `App::run` starts.
static MOUSE_AS_FINGER: AtomicBool = AtomicBool::new(false);
/// The id of the finger the mouse is then.
const MOUSE_FINGER: u64 = 0;

/// Makes the mouse act as a finger on a touch screen, to try an app's touch interface without a
/// phone. To be called before `App::run`, e.g. for a command line switch of the app's; the default
/// is no.
///
/// The app is told `PointerKind::Touch` once, after `on_create`, and never `Mouse`. The left button
/// is the finger: there is no hovering, and held still it makes a right click
/// (`FeatherApp::on_click`). The other buttons and the wheel do nothing, but the wheel with Ctrl
/// zooms (`FeatherApp::on_zoom`), in place of two fingers. The sizes stay the screen's
/// (`Display::scale_factor`). Does nothing on Android, where there are fingers.
pub fn set_mouse_as_finger(on: bool) {
    MOUSE_AS_FINGER.store(on, Ordering::SeqCst);
}

/// Set by `set_scale_factor`.
static SCALE_FACTOR: Mutex<Option<f32>> = Mutex::new(None);

/// Makes the engine take `scale` for the screen's scale factor (`Display::scale_factor`) in place of
/// the system's, e.g. to see on Windows the sizes an app has on a phone; `None` is the system's
/// again. What isn't a positive number is ignored, with a warning. Can be called before `App::run`,
/// and while it runs: then the app is told (`FeatherApp::on_display_changed`).
///
/// How far a pointer may move in a click follows it too. The window's size doesn't, nor does the
/// safe area.
pub fn set_scale_factor(scale: Option<f32>) {
    if let Some(scale) = scale.filter(|s| !(s.is_finite() && *s > 0.0)) {
        log::warn!("Ignoring the scale factor {scale}.");
        return;
    }
    *SCALE_FACTOR.lock().unwrap() = scale;
    wake_loop();
}

/// Set by `set_full_screen`, until the loop does it.
static FULL_SCREEN_REQUESTED: Mutex<Option<bool>> = Mutex::new(None);

/// Makes the window cover the screen it is on, without a frame, or puts it back to the size and place
/// it had, as Alt+Enter does on Windows. The display's mode isn't changed. Can be called from any
/// thread; the loop does it right after, or once the window is no longer minimized. Called before
/// `App::run`, it chooses how the window opens.
///
/// Asking for what already is does nothing, and of several calls before the loop does it, the last
/// one counts. The app is told, as after Alt+Enter: `Display::full_screen`
/// (`FeatherApp::on_display_changed`). Does nothing on Android, where the user puts an app into a
/// window and back.
pub fn set_full_screen(on: bool) {
    if cfg!(target_os = "android") {
        return;
    }
    *FULL_SCREEN_REQUESTED.lock().unwrap() = Some(on);
    wake_loop();
}

/// What `request` (`FULL_SCREEN_REQUESTED`) asks to change, if the window is in full screen `now`.
/// While minimized the request waits: the window's place on the screen isn't known then.
fn take_full_screen(request: &mut Option<bool>, now: bool, minimized: bool) -> Option<bool> {
    if minimized {
        return None;
    }
    request.take().filter(|on| *on != now)
}

/// Set by `request_frame`, until the loop draws.
static FRAME_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Asks for a frame: for what the app changes outside `on_update` and input, while it may be
/// resting (`FeatherApp::next_frame`), such as a file another thread has loaded. Can be called from
/// any thread, also when frames are drawn anyway. While the window is minimized or the app in the
/// background, the frame comes when it is back.
pub fn request_frame() {
    FRAME_REQUESTED.store(true, Ordering::SeqCst);
    wake_loop();
}

/// Wakes `App::run`'s loop, if it runs: it sleeps while the window is minimized, and while
/// nothing changes (`FeatherApp::next_frame`). Can be called from any thread.
pub(crate) fn wake_loop() {
    if let Some(proxy) = &*LOOP_PROXY.lock().unwrap() {
        // Fails only when the loop has ended already.
        let _ = proxy.send_event(());
    }
}

/// Texture slots of a draw whose material is missing.
const NO_TEXTURES: [Option<Texture>; MAX_MATERIAL_TEXTURES] = [None; MAX_MATERIAL_TEXTURES];

use super::appdata::AppData;
use super::atlas::{Atlas, ColorSpace};
#[cfg(windows)]
use super::altenter;
use super::androiddisplay;
use super::androidmouse::{self, AndroidMouse, PointerCall};
use super::androidtext::{self, AndroidKey};
use super::textinput::{self, typed_text, KeyboardInput, TextInput, TextSession};
use super::click::{ClickRules, Clicks};
use super::display::{Display, DisplayWatch};
use super::buffers::FrameUniformBuffer;
use super::colorobjects::create_color_objects;
use super::commandbuffers::{
    clear_depth_first, create_command_buffers, record_command_buffer, GpuDraw,
};
use super::commandpool::create_command_pool;
use super::dephobjects::{create_depth_objects, get_depth_format};
use super::featherapp::{
    FeatherApp, FramePacing, FrameStats, FrameTimings, PointerKind, SceneStats, PIXELS_PER_WHEEL_LINE,
};
use super::framebuffers::create_framebuffers;
use super::frameclock::FrameClock;
use super::gpuimage::{create_texture_sampler, GpuImage, UploadContext};
use super::images::ImageLayers;
use super::shaderlayout::SamplerKind;
use super::gpumeshbuffer::GpuMeshBuffer;
use super::gputimer::GpuTimer;
use super::instance::create_instance;
use super::logicaldevice::create_logical_device;
use super::material::MAX_MATERIAL_TEXTURES;
use super::math::Mat4;
use super::meshuploads::MeshUploads;
use super::mirror::{Mirror, MirrorView};
use super::object::Object;
use super::physicaldevice::{pick_physical_device, DeviceFeatures};
use super::node::Node;
use super::shader::Shader;
use super::shaderlayout::{ShaderLayout, MAX_INSTANCES_PER_DRAW};
use super::pipelinecache::{create_pipeline_cache, save_pipeline_cache, CacheIdentity};
use super::pipeline::{
    create_render_pass, DescriptorSets, PipelineKey, PipelineTarget, SamplerBindings, ShaderPipeline,
    TargetKind,
};
use super::queuefamilyindices::QueueFamilyIndices;
use super::rest::{Rest, Step};
use super::retired::{Retired, RetiredQueue};
use super::camera::Projection;
use super::scene::{
    repeated_draws, sort_for_rendering, Culling, Scene, INSTANCING_HINT_COUNT,
    INSTANCING_HINT_INTERVAL,
};
use super::scenetexture::{SceneTextureGpu, TexturePass};
use super::sky::{sky_projection, sky_view};
use super::shadowpass::{
    shadow_draws, ShadowCaster, ShadowMap, ShadowMesh, ShadowPass, ShadowRenderer,
};
use super::surface;
use super::swapchain::Swapchain;
use super::syncobjects::{create_sync_objects, frame_slot, image_wait_slot};
use super::texture::Texture;
use super::touch::{MouseCall, TouchAsMouse};
use super::uniformdata::{
    engine_uniforms, pack_draw, pack_instance, sampler_sources, set_model, unused_uniforms,
    InstanceGroup, SamplerSource, SharedBlocks, Sharing, UniformArena, UniformValues,
};
use super::uniform::UniformValue;
use super::uniformname::UniformName;
use super::zoom::{WheelZoom, Zoom};
use cgmath::SquareMatrix;

/// Set (to anything) in a debug build, `App::run` draws on where it would rest, and logs a warning
/// when the picture changes though nobody asked for a frame (`FeatherApp::next_frame`).
const CHECK_REST: &str = "FEATHER_CHECK_REST";

/// Finds changes that no frame was asked for (`CHECK_REST`).
#[derive(Default)]
struct RestCheck {
    /// The last frame's picture (`FrameDraws::fingerprint`).
    picture: Option<u64>,
    /// Whether the next frame is drawn only for this check.
    extra_frame: bool,
}

impl RestCheck {
    /// The next frame's picture. Returns whether it is another one than the last, with nobody
    /// having asked for the frame.
    fn finds_change(&mut self, picture: u64) -> bool {
        let extra = std::mem::take(&mut self.extra_frame);
        let last = self.picture.replace(picture);
        extra && last.is_some_and(|last| last != picture)
    }
}

/// What a frame draws (`App::collect_draws`): every draw, texture scenes' first, and the
/// passes that use them.
struct FrameDraws {
    draws: Vec<GpuDraw>,
    shadow_passes: Vec<ShadowPass>,
    texture_passes: Vec<TexturePass>,
    /// The window's draws in `draws`, after the texture scenes'.
    window_draws: std::ops::Range<usize>,
    /// The uniforms of every draw.
    arena: UniformArena,
}

impl FrameDraws {
    /// A number that is the same for frames that look the same: of what is drawn, with which values.
    /// To be asked before the uniforms are uploaded, which fills in what differs from one swapchain
    /// image to the next.
    fn fingerprint(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.arena.bytes().hash(&mut hasher);
        for draw in &self.draws {
            (draw.scene, draw.pipeline_key, draw.textures, draw.clear_depth).hash(&mut hasher);
            (&draw.dynamic_offsets, &draw.push_constants).hash(&mut hasher);
            (draw.vertex_buffer, draw.index_buffer, draw.first_index).hash(&mut hasher);
            (draw.index_count, draw.vertex_offset, draw.instance_count).hash(&mut hasher);
            format!("{:?}", draw.scissor).hash(&mut hasher);
        }
        for pass in &self.shadow_passes {
            format!("{:?} {:?}", pass.light, pass.draws).hash(&mut hasher);
        }
        for pass in &self.texture_passes {
            (pass.image, &pass.draws).hash(&mut hasher);
        }
        self.window_draws.hash(&mut hasher);
        hasher.finish()
    }
}

/// One mirror's pass in a frame: the window scene `scene` (by index), drawn into the scene
/// texture `atlas` as the node `glass` reflects it.
struct MirrorPass {
    scene: usize,
    atlas: usize,
    glass: usize,
    view: MirrorView,
}

/// A scene the app gives the engine: one of the window's scenes or a texture scene, by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SceneSlot {
    Window(usize),
    Texture(usize),
}

/// What `App::collect_scene_draws` keeps from one item to the next: nodes are sorted, so most
/// have the shader and the material, often also the mesh, of the one before.
struct LastItem<'a> {
    key: PipelineKey,
    material: usize,
    shader: &'a Shader,
    pipeline: vk::Pipeline,
    pipeline_layout: vk::PipelineLayout,
    push_constant_stages: vk::ShaderStageFlags,
    textures: SamplerBindings,
    /// The engine's values; the model matrix is the last node's (`set_model`).
    engine: Vec<(UniformName, UniformValue)>,
    /// The mesh last drawn with them: mesh buffer, first index, index count, vertex offset.
    mesh: Option<(usize, u32, u32, i32)>,
}

/// Makes the GPU timer for the swapchain's images (`AppData::gpu_timer`), if the graphics queue,
/// of family `graphics`, has timestamps.
unsafe fn create_gpu_timer(
    instance: &Instance,
    device: &Device,
    data: &mut AppData,
    graphics: u32,
) -> Result<()> {
    let family = instance.get_physical_device_queue_family_properties(data.physical_device)
        [graphics as usize];
    let limits = instance
        .get_physical_device_properties(data.physical_device)
        .limits;
    data.gpu_timer = GpuTimer::create(
        device,
        data.swapchain.swapchain_images.len(),
        family.timestamp_valid_bits,
        limits.timestamp_period,
    )?;
    Ok(())
}

/// The scene in `slot`.
fn scene_in(app: &mut dyn FeatherApp, slot: SceneSlot) -> &mut Scene {
    match slot {
        SceneSlot::Window(index) => app.get_scene_to_render(index),
        SceneSlot::Texture(index) => app.get_texture_scene(index).0,
    }
}

/// Every scene the app gives the engine: the texture scenes, then the window's scenes.
/// What keeps `next` from being drawn as another instance of `last` (see
/// `GpuDraw::differs_only_in_uniforms`), for the log: a member of the first uniform block that
/// differs, preferably one `node` sets itself, or the push constants.
fn split_reason(
    layout: &ShaderLayout,
    last: &GpuDraw,
    next: &GpuDraw,
    offset_index: usize,
    node: &Node,
) -> String {
    let differing = last
        .dynamic_offsets
        .iter()
        .zip(&next.dynamic_offsets)
        .enumerate()
        .find(|(i, (a, b))| *i != offset_index && a != b)
        .map(|(i, _)| if i < offset_index { i } else { i - 1 });
    let Some(block) = differing.and_then(|i| layout.uniform_blocks.get(i)) else {
        return "the push constants".to_string();
    };
    // The node's own values are what usually differs; inherited ones differ only between
    // nodes inheriting from different ancestors.
    let set_by_node = block
        .members
        .iter()
        .find(|m| node.uniforms().contains(m.name))
        .or_else(|| {
            block
                .members
                .iter()
                .find(|m| node.inherited_uniforms().contains(m.name))
        });
    match set_by_node {
        Some(member) => format!(
            "`{}` (uniform block at set {}, binding {})",
            member.name, block.set, block.binding
        ),
        None => format!(
            "the uniform block at set {}, binding {}",
            block.set, block.binding
        ),
    }
}

fn scene_slots(app: &dyn FeatherApp) -> Vec<SceneSlot> {
    (0..app.get_num_texture_scenes())
        .map(SceneSlot::Texture)
        .chain((0..app.get_num_scenes_to_render()).map(SceneSlot::Window))
        .collect()
}

/// Our Vulkan app.
pub struct App {
    _entry: Entry,
    instance: Instance,
    pub data: AppData,
    device: Device,
    /// The number of the frame being drawn, from 0.
    frame: u64,
    pub resized: bool,
    /// The swapchain couldn't be replaced because the surface had no area: `render` draws
    /// nothing until it can (`recreate_swapchain`).
    swapchain_outdated: bool,
    start: Instant,
    /// Gives the frames their times (`FeatherApp::on_update`).
    clock: FrameClock,
    /// Whether the last `render` left its frame on the window: it may have had no image to draw
    /// to, or have replaced the swapchain after drawing.
    shown: bool,
    /// The check for forgotten frames, if it is on (`CHECK_REST`).
    rest_check: Option<RestCheck>,
    /// The queue families the device was created with, for the surface it was created for.
    queue_families: QueueFamilyIndices,
    /// Whether the window's surface is gone (`suspend`): nothing is drawn until `resume`.
    suspended: bool,
    /// What the app was last told of the screen (`tell_display`).
    display: DisplayWatch,
    /// What the app was last told Android's on-screen keyboard covers.
    keyboard_area: u32,
    /// When the frame stats were last logged (at `debug` level, about once a second).
    stats_logged: Instant,
    /// How long submitting and presenting the last frame took, in seconds
    /// (`FrameTimings::present` of the next frame).
    last_present: f32,
}

impl App {
    /// Creates our Vulkan app.
    pub unsafe fn create(window: &Window, app: Box<dyn FeatherApp>) -> Result<Self> {
        let loader = LibloadingLoader::new(LIBRARY)?;
        let entry = Entry::new(loader).map_err(|b| anyhow!("{}", b))?;
        let mut data = AppData {
            app,
            validation: false,
            messenger: vk::DebugUtilsMessengerEXT::default(),
            surface: vk::SurfaceKHR::default(),
            physical_device: vk::PhysicalDevice::default(),
            msaa_samples: vk::SampleCountFlags::default(),
            features: DeviceFeatures::default(),
            graphics_queue: vk::Queue::default(),
            present_queue: vk::Queue::default(),
            swapchain: Swapchain::default(),
            render_pass: vk::RenderPass::default(),
            render_pass_format: vk::Format::UNDEFINED,
            pipeline_cache: vk::PipelineCache::null(),
            min_dynamic_alignment: 1,
            framebuffers: Vec::new(),
            command_pool: vk::CommandPool::default(),
            color_image: vk::Image::default(),
            color_image_memory: vk::DeviceMemory::default(),
            color_image_view: vk::ImageView::default(),
            depth_image: vk::Image::default(),
            depth_image_memory: vk::DeviceMemory::default(),
            depth_image_view: vk::ImageView::default(),
            scenes: HashMap::new(),
            texture_sampler: vk::Sampler::default(),
            scene_texture_sampler: vk::Sampler::default(),
            blank_mirror: None,
            fallback_texture: None,
            fallback_cube: None,
            shadow_renderer: None,
            fallback_shadow_map: None,
            frame_uniforms: Vec::new(),
            mesh_uploads: MeshUploads::default(),
            retired: RetiredQueue::default(),
            command_buffers: Vec::new(),
            gpu_timer: None,
            image_available_semaphores: Vec::new(),
            render_finished_semaphores: Vec::new(),
            in_flight_fences: Vec::new(),
            image_frames: Vec::new(),
        };
        let instance = create_instance(window, &entry, &mut data)?;
        data.surface = surface::create_surface(&instance, window)?;
        pick_physical_device(&instance, &mut data)?;
        let queue_families =
            QueueFamilyIndices::get(&instance, data.surface, data.physical_device)?;
        let properties = instance.get_physical_device_properties(data.physical_device);
        // Both are powers of two: the larger is a multiple of the other.
        data.min_dynamic_alignment = properties
            .limits
            .min_uniform_buffer_offset_alignment
            .max(properties.limits.min_storage_buffer_offset_alignment);
        let device = create_logical_device(&entry, &instance, &mut data)?;
        data.pipeline_cache = create_pipeline_cache(
            &device,
            CacheIdentity::of(&properties),
            data.app.storage(),
        )?;
        data.swapchain = Swapchain::create(window, &instance, &device, &data, true)?;
        data.swapchain.create_image_views(&device)?;
        create_render_pass(&instance, &device, &mut data)?;
        data.render_pass_format = data.swapchain.swapchain_format;
        create_command_pool(&instance, &device, &mut data)?;
        create_color_objects(&instance, &device, &mut data)?;
        create_depth_objects(&instance, &device, &mut data)?;
        create_framebuffers(&device, &mut data)?;
        data.texture_sampler =
            create_texture_sampler(&device, &data.features, vk::SamplerAddressMode::REPEAT)?;
        data.scene_texture_sampler = create_texture_sampler(
            &device,
            &data.features,
            vk::SamplerAddressMode::CLAMP_TO_EDGE,
        )?;
        let upload = UploadContext {
            instance: &instance,
            device: &device,
            physical_device: data.physical_device,
            command_pool: data.command_pool,
            queue: data.graphics_queue,
        };
        data.fallback_texture = Some(GpuImage::upload_rgba(
            &upload,
            1,
            1,
            ImageLayers::One,
            &[255, 0, 255, 255],
            ColorSpace::Srgb,
        )?);
        data.fallback_cube = Some(GpuImage::upload_rgba(
            &upload,
            1,
            1,
            ImageLayers::Cube,
            &[255, 0, 255, 255].repeat(6),
            ColorSpace::Srgb,
        )?);
        data.blank_mirror = Some(GpuImage::upload_rgba(
            &upload,
            1,
            1,
            ImageLayers::One,
            &[56, 58, 60, 255],
            ColorSpace::Srgb,
        )?);
        data.fallback_shadow_map = Some(GpuImage::upload_rgba(
            &upload,
            1,
            1,
            ImageLayers::One,
            &[255, 255, 255, 255],
            ColorSpace::Srgb,
        )?);
        data.shadow_renderer = Some(ShadowRenderer::create(
            &instance,
            &device,
            data.physical_device,
            data.pipeline_cache,
        )?);
        data.app.on_create()?;
        create_command_buffers(&device, &mut data)?;
        create_gpu_timer(&instance, &device, &mut data, queue_families.graphics)?;
        if data.gpu_timer.is_none() {
            log::info!("The GPU has no timestamps: no GPU times in the frame stats.");
        }
        data.frame_uniforms
            .resize_with(data.swapchain.swapchain_images.len(), || None);
        create_sync_objects(&device, &mut data)?;
        Ok(Self {
            _entry: entry,
            instance,
            data,
            device,
            frame: 0,
            resized: false,
            swapchain_outdated: false,
            start: Instant::now(),
            clock: FrameClock::default(),
            shown: false,
            rest_check: (cfg!(debug_assertions) && std::env::var_os(CHECK_REST).is_some())
                .then(RestCheck::default),
            queue_families,
            suspended: false,
            display: DisplayWatch::default(),
            keyboard_area: 0,
            stats_logged: Instant::now(),
            last_present: 0.0,
        })
    }

    /// Drops the window's surface and the swapchain, with what depends on them (render pass,
    /// framebuffers, color and depth images, pipelines), and stops drawing. Everything else stays:
    /// the device, the scenes' meshes and atlases, the app.
    ///
    /// For winit's `Suspended`: on Android the window's native window is about to be destroyed
    /// (the app goes to the background, the screen is locked). Does nothing when already
    /// suspended.
    pub unsafe fn suspend(&mut self) -> Result<()> {
        if self.suspended {
            return Ok(());
        }
        if let Err(e) = self.data.app.on_suspended() {
            log::error!("The app's suspend handler failed: {e:#}");
        }
        log::info!("Suspended: releasing the surface and the swapchain.");
        self.device.device_wait_idle()?;
        self.destroy_retired();
        // On Android the process may be killed from here on without `destroy`.
        save_pipeline_cache(&self.device, self.data.pipeline_cache, self.data.app.storage());
        self.destroy_swapchain();
        self.instance.destroy_surface_khr(self.data.surface, None);
        self.data.surface = vk::SurfaceKHR::null();
        self.suspended = true;
        Ok(())
    }

    /// Makes a new surface for `window` and a swapchain for it, after `suspend`, and tells the app
    /// the window's size and that it is back. For winit's `Resumed` after a `Suspended`. Does
    /// nothing when not suspended.
    pub unsafe fn resume(&mut self, window: &Window) -> Result<()> {
        if !self.suspended {
            return Ok(());
        }
        log::info!("Resumed: recreating the surface and the swapchain.");
        self.data.surface = surface::create_surface(&self.instance, window)?;
        let present = self.queue_families.present;
        if !self.instance.get_physical_device_surface_support_khr(
            self.data.physical_device,
            present,
            self.data.surface,
        )? {
            bail!("the device's present queue (family {present}) can't present to the new surface");
        }
        self.create_swapchain_objects(window, true)?;
        self.suspended = false;
        self.resized = false;
        self.swapchain_outdated = false;
        self.tell_display(window);
        let size = window.inner_size();
        if size.width > 0 && size.height > 0 {
            if let Err(e) = self.data.app.on_resized(size.width, size.height) {
                log::error!("Handling the window size after resuming failed: {e:#}");
            }
        }
        if let Err(e) = self.data.app.on_resumed() {
            log::error!("The app's resume handler failed: {e:#}");
        }
        Ok(())
    }

    /// Whether the surface is gone (between `suspend` and `resume`).
    pub fn is_suspended(&self) -> bool {
        self.suspended
    }

    /// Tells the app of the screen `window` is on (`FeatherApp::on_display_changed`) and of what the
    /// on-screen keyboard covers (`on_keyboard_area_changed`), if that
    /// changed since the last time; returns whether it did. Not while suspended: `resume` does.
    ///
    /// winit's `ScaleFactorChanged` isn't enough: on Android 0.30 sends it on every configuration
    /// change, with a value that never changes, and nothing when the insets change. So the values
    /// are compared here.
    fn tell_display(&mut self, window: &Window) -> bool {
        if self.suspended {
            return false;
        }
        let display = Display {
            scale_factor: scale_factor(window),
            safe_area: androiddisplay::safe_area(),
            full_screen: is_full_screen(window),
        };
        let changed = self.display.changed(display);
        if changed {
            log::debug!("{display:?}");
            if let Err(e) = self.data.app.on_display_changed(&display) {
                log::error!("Handling the display ({display:?}) failed: {e:#}");
            }
        }
        let area = androidtext::keyboard_area();
        if std::mem::replace(&mut self.keyboard_area, area) != area {
            log::debug!("The on-screen keyboard covers {area} pixels.");
            if let Err(e) = self.data.app.on_keyboard_area_changed(area) {
                log::error!("Handling the on-screen keyboard's area failed: {e:#}");
            }
            return true;
        }
        changed
    }

    /// Whether an animation of a scene that is drawn runs.
    fn has_animations(&mut self) -> bool {
        let app = &mut *self.data.app;
        scene_slots(app)
            .into_iter()
            .any(|slot| scene_in(app, slot).animation_count() > 0)
    }

    /// Gets the scenes ready for drawing: advances their animations to `time` (the time passed
    /// to `on_update`), places new meshes in mesh buffers and updates node uniforms and
    /// transforms.
    fn prepare_scenes(&mut self, time: f32) -> Result<()> {
        for slot in scene_slots(&*self.data.app) {
            let scene = scene_in(&mut *self.data.app, slot);
            scene.advance_animations_to(time);
            scene.build_missing_mesh_buffers()?;
            scene.update_nodes();
        }
        Ok(())
    }

    /// Releases the GPU state of scenes that are no longer rendered: mesh buffers, atlases and
    /// pipelines (with their descriptor sets). Waits for the GPU first if there are any.
    unsafe fn release_unrendered_scenes(&mut self, rendered: &[u64]) -> Result<()> {
        let gone: Vec<u64> = self
            .data
            .scenes
            .keys()
            .copied()
            .filter(|id| !rendered.contains(id))
            .collect();
        if gone.is_empty() {
            return Ok(());
        }
        self.device.device_wait_idle()?;
        for id in gone {
            self.data.scenes.remove(&id).unwrap().destroy(&self.device);
        }
        Ok(())
    }

    /// Passes the frame's stats to the app, and logs them at `debug` level about once a second,
    /// a line per scene.
    fn report_frame_stats(&mut self, stats: &FrameStats) {
        self.data.app.on_frame_stats(stats);
        if self.stats_logged.elapsed().as_secs_f32() >= 1.0 {
            self.stats_logged = Instant::now();
            let t = &stats.timings;
            let ms = |s: f32| s * 1000.0;
            log::debug!(
                "Frame: {} scenes collected in {:.2} ms; wait {:.2}, update {:.2}, prepare {:.2}, \
                 sync {:.2}, draw items {:.2}, sort {:.2}, pack {:.2}, upload {:.2}, record {:.2}, \
                 present {:.2} ms",
                stats.scenes.len(),
                ms(stats.collect_time),
                ms(t.wait),
                ms(t.update),
                ms(t.prepare),
                ms(t.sync),
                ms(t.draw_items),
                ms(t.sort),
                ms(t.pack),
                ms(t.upload),
                ms(t.record),
                ms(t.present)
            );
            if let Some(gpu) = &stats.gpu {
                log::debug!(
                    "  GPU: {:.2} ms; shadows {:.2}, textures {:.2}, main {:.2} ms",
                    ms(gpu.total()),
                    ms(gpu.shadows),
                    ms(gpu.textures),
                    ms(gpu.main)
                );
            }
            for (index, s) in stats.scenes.iter().enumerate() {
                log::debug!(
                    "  Scene {index}: {} draws ({} triangles), {} culled, {} shadow draws \
                     ({} triangles); {} nodes, {} meshes, {} mesh buffers, {} atlases",
                    s.draws,
                    s.triangles,
                    s.culled,
                    s.shadow_draws,
                    s.shadow_triangles,
                    s.nodes,
                    s.meshes,
                    s.mesh_buffers,
                    s.atlases
                );
            }
        }
    }

    /// Collects the draw calls of every texture scene, each into its scene texture, then of
    /// every mirror in view, each into its own (`mirror_passes`), then of every scene of the
    /// window, scene after scene, each in drawing order (`sort_for_rendering`: opaque by shader,
    /// then transparent back to front) and seen through its active camera, and packs their
    /// uniforms into the returned arena; and the
    /// shadow passes of the scenes with a shadow light. Scenes without a camera are skipped. The
    /// first draw of every window scene but the first clears the depth buffer, so later scenes
    /// are drawn over earlier ones. Creates the pipelines of shaders drawn for the first time.
    /// `stats` gets a `SceneStats` per scene (its `collect_time` is filled in by `render`).
    unsafe fn collect_draws(&mut self, stats: &mut FrameStats) -> Result<FrameDraws> {
        let mut frame = FrameDraws {
            draws: Vec::new(),
            shadow_passes: Vec::new(),
            texture_passes: Vec::new(),
            window_draws: 0..0,
            arena: UniformArena::new(self.data.min_dynamic_alignment as usize),
        };
        let window_scenes: Vec<u64> = (0..self.data.app.get_num_scenes_to_render())
            .map(|i| self.data.app.get_scene_to_render(i).get_id())
            .collect();

        // Texture scenes, into the scene textures of the window's scenes.
        let mut drawn = HashSet::new();
        let mut texture_scenes = HashSet::new();
        for index in 0..self.data.app.get_num_texture_scenes() {
            let mut scene_stats = SceneStats::default();
            let (scene, target) = self.data.app.get_texture_scene(index);
            let scene_id = scene.get_id();
            let problem = if window_scenes.contains(&scene_id) {
                Some("is also one of the window's scenes".to_string())
            } else if !texture_scenes.insert(scene_id) {
                Some("is listed twice".to_string())
            } else if !window_scenes.contains(&target.scene) {
                Some(format!(
                    "is drawn into scene {}, which isn't one of the window's scenes",
                    target.scene
                ))
            } else if !drawn.insert((target.scene, target.atlas)) {
                Some(format!(
                    "is drawn into scene texture {} of scene {}, which another texture scene \
                     is drawn into",
                    target.atlas, target.scene
                ))
            } else {
                None
            };
            let pass = self
                .data
                .scenes
                .get(&target.scene)
                .and_then(|gpu| gpu.scene_textures.get(&target.atlas))
                .map(|texture| (texture.pass(0..0), texture.samples));
            let problem = problem.or_else(|| {
                pass.is_none().then(|| {
                    format!(
                        "is drawn into atlas {} of scene {}, which isn't a scene texture",
                        target.atlas, target.scene
                    )
                })
            });
            let gpu = self.data.scenes.entry(scene_id).or_default();
            if let Some(problem) = problem {
                drawn.remove(&(target.scene, target.atlas));
                if !gpu.warned_texture_target {
                    log::warn!("Texture scene {index} {problem}; it isn't drawn");
                    gpu.warned_texture_target = true;
                }
                stats.texture_scenes.push(scene_stats);
                continue;
            }
            gpu.warned_texture_target = false;
            let (mut pass, samples) = pass.unwrap();
            let target = self.texture_target(&pass, samples);
            let first_draw = frame.draws.len();
            self.collect_scene_draws(
                SceneSlot::Texture(index),
                &target,
                None,
                &HashSet::new(),
                &mut frame,
                &mut scene_stats,
                &mut stats.timings,
            )?;
            scene_stats.count_draws(&frame.draws[first_draw..]);
            pass.draws = first_draw..frame.draws.len();
            frame.texture_passes.push(pass);
            stats.texture_scenes.push(scene_stats);
        }

        // The mirrors of the window's scenes. They show the texture scenes' textures and each
        // other: as drawn this frame, if already, or else (in a loop) in the last one. What the
        // last frame left is there until the texture is drawn into again: its render pass waits
        // for the passes before it to have read it.
        let mirrors = self.mirror_passes(&drawn);
        let mut reflections = HashSet::new();
        for mirror in &mirrors {
            let scene_id = window_scenes[mirror.scene];
            let texture = &self.data.scenes[&scene_id].scene_textures[&mirror.atlas];
            if texture.mirrored.is_some_and(|frame| frame + 1 == self.frame) {
                reflections.insert((scene_id, mirror.atlas));
            }
        }
        let mut reflected = Vec::new();
        for mirror in mirrors {
            let scene_id = window_scenes[mirror.scene];
            // Never the texture drawn into.
            reflections.remove(&(scene_id, mirror.atlas));
            let shown = drawn.union(&reflections).copied().collect();
            let texture = &self.data.scenes[&scene_id].scene_textures[&mirror.atlas];
            let mut pass = texture.pass(0..0);
            let target = self.texture_target(&pass, texture.samples);
            let mut mirror_stats = SceneStats::default();
            let first_draw = frame.draws.len();
            self.collect_scene_draws(
                SceneSlot::Window(mirror.scene),
                &target,
                Some(&mirror),
                &shown,
                &mut frame,
                &mut mirror_stats,
                &mut stats.timings,
            )?;
            mirror_stats.count_draws(&frame.draws[first_draw..]);
            pass.draws = first_draw..frame.draws.len();
            frame.texture_passes.push(pass);
            stats.texture_scenes.push(mirror_stats);
            reflections.insert((scene_id, mirror.atlas));
            reflected.push((scene_id, mirror.atlas));
            let textures = &mut self.data.scenes.get_mut(&scene_id).unwrap().scene_textures;
            textures.get_mut(&mirror.atlas).unwrap().mirrored = Some(self.frame);
        }
        drawn.extend(reflected);

        // The window's scenes.
        let window_start = frame.draws.len();
        let window_target = PipelineTarget {
            kind: TargetKind::Window,
            render_pass: self.data.render_pass,
            msaa_samples: self.data.msaa_samples,
            sample_shading: self.data.features.sample_rate_shading,
            extent: self.data.swapchain.swapchain_extent,
            cache: self.data.pipeline_cache,
        };
        for index in 0..self.data.app.get_num_scenes_to_render() {
            let first_draw = frame.draws.len();
            let mut scene_stats = SceneStats::default();
            self.collect_scene_draws(
                SceneSlot::Window(index),
                &window_target,
                None,
                &drawn,
                &mut frame,
                &mut scene_stats,
                &mut stats.timings,
            )?;
            scene_stats.count_draws(&frame.draws[first_draw..]);
            stats.scenes.push(scene_stats);
            if index > 0 {
                clear_depth_first(&mut frame.draws[first_draw..]);
            }
        }
        frame.window_draws = window_start..frame.draws.len();
        Ok(frame)
    }

    /// What pipelines drawing `pass`, into a scene texture with `samples`, render into.
    fn texture_target(&self, pass: &TexturePass, samples: vk::SampleCountFlags) -> PipelineTarget {
        PipelineTarget {
            kind: TargetKind::SceneTexture(samples),
            render_pass: pass.render_pass,
            msaa_samples: samples,
            sample_shading: self.data.features.sample_rate_shading
                && samples != vk::SampleCountFlags::_1,
            extent: pass.extent,
            cache: self.data.pipeline_cache,
        }
    }

    /// The mirrors to draw this frame, in this order: those of the window's scenes whose front
    /// is in view, directly or in another mirror (`Scene::seen_mirrors`). `drawn` has the scene
    /// textures texture scenes are drawn into,
    /// by `(scene id, atlas)`. A mirror that can't work is logged once.
    fn mirror_passes(&mut self, drawn: &HashSet<(u64, usize)>) -> Vec<MirrorPass> {
        let extent = self.data.swapchain.swapchain_extent;
        let mut passes = Vec::new();
        for index in 0..self.data.app.get_num_scenes_to_render() {
            let scene = self.data.app.get_scene_to_render(index);
            if let Some(camera) = scene.active_camera_mut() {
                camera.set_screen_dimention(extent.width, extent.height);
            }
            let scene = &*scene;
            let scene_id = scene.get_id();
            let gpu = self.data.scenes.entry(scene_id).or_default();

            let taken = |m: &&Mirror| drawn.contains(&(scene_id, m.get_atlas()));
            let (taken, mirrors): (Vec<&Mirror>, Vec<&Mirror>) = scene.mirrors().partition(taken);
            let (seen, mut problems) = scene.seen_mirrors(&mirrors);
            problems.extend(taken.iter().map(|m| {
                let problem = anyhow!("a texture scene is drawn into its texture");
                (m.get_handle(), problem)
            }));
            gpu.warned_mirrors
                .retain(|m| problems.iter().any(|(handle, _)| handle == m));
            for (handle, problem) in problems {
                if gpu.warned_mirrors.insert(handle) {
                    log::warn!("Mirror {handle} of scene {index} isn't drawn: {problem:#}");
                }
            }

            for (handle, view) in seen {
                let mirror = scene.get_mirror(handle).unwrap();
                // A texture that couldn't be created was logged then.
                if gpu.scene_textures.contains_key(&mirror.get_atlas()) {
                    passes.push(MirrorPass {
                        scene: index,
                        atlas: mirror.get_atlas(),
                        glass: mirror.get_node(),
                        view,
                    });
                }
            }
        }
        passes
    }

    /// Adds the draws of the scene in `slot`, drawn into `target`, to `frame.draws`, and its
    /// shadow pass to `frame.shadow_passes` (see `collect_draws`). Its samplers sample its
    /// scene textures that were `drawn` this frame (by `(scene id, atlas)`); the others sample
    /// the fallback texture. With `mirror`, the scene is seen as that mirror reflects it instead
    /// of through its camera, without the mirror's glass, and no shadow pass is added: it comes
    /// with the scene's own draws. `stats` gets the scene's resources, culled nodes and shadow
    /// draws; `timings` the time taken walking the nodes and sorting.
    unsafe fn collect_scene_draws(
        &mut self,
        slot: SceneSlot,
        target: &PipelineTarget,
        mirror: Option<&MirrorPass>,
        drawn: &HashSet<(u64, usize)>,
        frame: &mut FrameDraws,
        stats: &mut SceneStats,
        timings: &mut FrameTimings,
    ) -> Result<()> {
        let FrameDraws {
            draws,
            shadow_passes,
            arena,
            ..
        } = frame;
        let extent = target.extent;
        let data = &mut self.data;
        let instancing = data.app.instancing();
        let scene = scene_in(&mut *data.app, slot);
        let scene_id = scene.get_id();
        stats.nodes = scene.nodes.len();
        stats.nodes_updated = scene.nodes_updated();
        stats.meshes = scene.meshes.len();
        stats.mesh_buffers = scene.buffers.len();
        stats.atlases = scene.atlases.len();
        let gpu = data.scenes.entry(scene_id).or_default();

        // Seen through the scene's active camera; a scene without a camera isn't drawn.
        let Some(camera) = scene.active_camera_mut() else {
            if !gpu.warned_no_camera {
                log::warn!("Scene {slot:?} has no camera; it isn't drawn");
                gpu.warned_no_camera = true;
            }
            return Ok(());
        };
        gpu.warned_no_camera = false;
        let (view, proj, eye) = match mirror {
            Some(mirror) => (mirror.view.view, mirror.view.projection, mirror.view.eye),
            None => {
                camera.set_screen_dimention(extent.width, extent.height);
                (
                    camera.get_view(),
                    camera.get_projection(),
                    camera.get_eye_position(),
                )
            }
        };
        let perspective = camera.get_projection_kind() == Projection::Perspective;
        let scene = &*scene;

        // Pipelines of shaders that no longer exist. They may still be used by frames in
        // flight, so wait for the GPU before destroying them.
        let removed: Vec<PipelineKey> = gpu
            .shader_pipelines
            .keys()
            .copied()
            .filter(|key| scene.get_shader(key.shader).is_none())
            .collect();
        if !removed.is_empty() {
            self.device.device_wait_idle()?;
            for key in removed {
                gpu.shader_pipelines
                    .remove(&key)
                    .unwrap()
                    .destroy(&self.device);
            }
        }
        gpu.failed_pipelines
            .retain(|key| scene.get_shader(key.shader).is_some());

        // What may be seen: by the camera (the main pass) or by the shadow light (casters).
        let light = scene.get_shadow_light().map(|l| l.view_projection);
        let culling = Culling::new(&(proj * view), light.as_ref())
            .with_lod(scene.lod_view(eye))
            .with_target_size(extent.width, extent.height);
        let started = Instant::now();
        let items = scene.draw_items(Some(&culling));
        timings.draw_items += started.elapsed().as_secs_f32();
        stats.culled = culling.culled_count();

        let fallback_view = data.fallback_texture.as_ref().unwrap().view;
        let fallback_cube_view = data.fallback_cube.as_ref().unwrap().view;
        let blank_mirror_view = data.blank_mirror.as_ref().unwrap().view;

        // Shadows: the casters, drawn from the light into the scene's shadow map. Shaders
        // sample the map (or a map lit everywhere) with the shadow sampler.
        let shadow_matrix = light.unwrap_or_else(Mat4::identity);
        if let (Some(light), Some(map), None) = (light, &gpu.shadow_map, mirror) {
            let casters = items
                .iter()
                .filter(|item| item.casts_shadow)
                .filter_map(|item| {
                    let buffer = gpu.gpu_mesh_buffers.get(&item.mesh_buffer)?;
                    Some(ShadowCaster {
                        model: item.model,
                        mesh: ShadowMesh {
                            vertex_buffer: buffer.vertex_buffer,
                            index_buffer: buffer.index_buffer,
                            first_index: item.first_index,
                            index_count: item.index_count,
                            vertex_offset: item.vertex_offset,
                        },
                    })
                })
                .collect::<Vec<_>>();
            stats.shadow_draws = casters.len();
            let draws = shadow_draws(casters, instancing, arena);
            stats.shadow_draw_calls = draws.len();
            stats.shadow_triangles = draws.iter().map(|d| d.triangles()).sum();
            shadow_passes.push(ShadowPass {
                framebuffer: map.framebuffer,
                size: map.size,
                light,
                draws,
                descriptor_set: vk::DescriptorSet::null(),
            });
        }
        let shadow_view = gpu
            .shadow_map
            .as_ref()
            .map_or(data.fallback_shadow_map.as_ref().unwrap().view, |m| m.view);
        let shadow_sampler = data.shadow_renderer.as_ref().unwrap().sampler;

        // The main pass: what the camera may see. Opaque nodes first, by shader; then
        // transparent ones, back to front.
        let glass = mirror.map(|m| m.glass);
        let mut items: Vec<_> = items
            .into_iter()
            .filter(|item| item.in_view && Some(item.node) != glass)
            .collect();
        // Skies need a perspective: an orthographic camera looks in one direction only.
        if !perspective {
            let count = items.len();
            items.retain(|item| !item.sky);
            if items.len() != count && !gpu.warned_sky_camera {
                log::warn!(
                    "Scene {slot:?}: its sky isn't drawn, as its camera is orthographic"
                );
                gpu.warned_sky_camera = true;
            }
        } else {
            gpu.warned_sky_camera = false;
        }
        let started = Instant::now();
        sort_for_rendering(&mut items, &view, |shader| {
            instancing
                && scene
                    .get_shader(shader)
                    .is_some_and(|s| s.get_layout().instances.is_some())
        });

        // Every so often: shaders that would draw many nodes in one call with an instance block.
        if mirror.is_none() && gpu.frames_drawn % INSTANCING_HINT_INTERVAL == 0 {
            let has_instances =
                |s: usize| scene.get_shader(s).is_none_or(|s| s.get_layout().instances.is_some());
            for (shader, count) in repeated_draws(&items, has_instances) {
                if count >= INSTANCING_HINT_COUNT && gpu.hinted_shaders.insert(shader) {
                    let name = scene.get_shader(shader).and_then(|s| s.get_name());
                    log::info!(
                        "Shader {}: one mesh with one material drawn {count} times in a frame, \
                         one draw call each. With an instance block in the shader (see \
                         doc/scene-format.md, \"Instanced shaders\"), they could be drawn \
                         together.",
                        name.unwrap_or_else(|| shader.to_string())
                    );
                }
            }
        }
        gpu.frames_drawn += mirror.is_none() as u64;
        timings.sort += started.elapsed().as_secs_f32();

        draws.reserve(items.len());
        let mut issues = Vec::new();
        // Blocks that read only the frame's and the material's values, packed once for the
        // scene's draws.
        let mut shared = SharedBlocks::default();
        // Those of skies, whose matrices differ.
        let mut sky_shared = SharedBlocks::default();
        let (sky_view, sky_proj) = (sky_view(&view), sky_projection(&proj));
        // The instances of the last draw, while it is an instanced shader's.
        let mut group: Option<InstanceGroup> = None;
        let close = |group: &mut Option<InstanceGroup>,
                     draws: &mut Vec<GpuDraw>,
                     arena: &mut UniformArena| {
            if let Some(g) = group.take() {
                g.place(arena, &mut draws[g.draw].dynamic_offsets);
            }
        };
        // The last item's shader and material, and what they gave.
        let mut last: Option<LastItem> = None;
        for item in items {
            let key = PipelineKey {
                shader: item.shader,
                transparent: item.transparent,
                sky: item.sky,
                target: target.kind,
            };
            issues.clear();
            if !last.as_ref().is_some_and(|l| l.key == key && l.material == item.material) {
                if gpu.failed_pipelines.contains(&key) {
                    continue;
                }
                let shader = scene.get_shader(item.shader).unwrap();
                if !gpu.shader_pipelines.contains_key(&key) {
                    let started = Instant::now();
                    match ShaderPipeline::create(&self.device, target, shader, key) {
                        Ok(pipeline) => {
                            log::debug!(
                                "Pipeline created in {:.1} ms: shader {}{}",
                                started.elapsed().as_secs_f32() * 1000.0,
                                shader.get_name().unwrap_or_else(|| item.shader.to_string()),
                                if key.transparent { " (transparent)" } else { "" }
                            );
                            gpu.shader_pipelines.insert(key, pipeline);
                        }
                        Err(e) => {
                            log::error!(
                                "Cannot draw with shader {}{}: {e:#}",
                                shader.get_name().unwrap_or_else(|| item.shader.to_string()),
                                if key.transparent { " (transparent)" } else { "" }
                            );
                            gpu.failed_pipelines.insert(key);
                            continue;
                        }
                    }
                }
                let pipeline = &gpu.shader_pipelines[&key];

                // The material's textures: texture sampler i samples the atlas of slot i (or the
                // fallback texture), and slot i's rectangle goes to that sampler's rectangle
                // uniforms.
                let slots = scene
                    .get_material(item.material)
                    .map_or(&NO_TEXTURES, |m| m.get_textures());
                let sources = sampler_sources(
                    shader.get_layout(),
                    shader.get_uniform_ids(),
                    slots,
                    |a| {
                        Some(if scene.get_atlas(a)?.is_cube_map() {
                            SamplerKind::Cube
                        } else {
                            SamplerKind::Flat
                        })
                    },
                    &mut issues,
                );
                let textures = sources
                    .iter()
                    .zip(&shader.get_layout().samplers)
                    .map(|(source, sampler)| match source {
                        SamplerSource::ShadowMap => (shadow_view, shadow_sampler),
                        SamplerSource::Atlas(atlas) => atlas
                            .and_then(|a| {
                                if let Some(image) = gpu.gpu_atlases.get(&a) {
                                    return Some((image.view, data.texture_sampler));
                                }
                                if drawn.contains(&(scene_id, a)) {
                                    let texture = gpu.scene_textures.get(&a)?;
                                    return Some((texture.view, data.scene_texture_sampler));
                                }
                                let mirror = scene.mirrors().any(|m| m.get_atlas() == a);
                                mirror.then_some((blank_mirror_view, data.texture_sampler))
                            })
                            .unwrap_or((
                                match sampler.kind {
                                    SamplerKind::Flat => fallback_view,
                                    SamplerKind::Cube => fallback_cube_view,
                                },
                                data.texture_sampler,
                            )),
                    })
                    .collect();
                last = Some(LastItem {
                    key,
                    material: item.material,
                    shader,
                    pipeline: pipeline.pipeline,
                    pipeline_layout: pipeline.layout,
                    push_constant_stages: pipeline.push_constant_stages,
                    textures,
                    engine: engine_uniforms(
                        shader.get_uniform_ids(),
                        item.model,
                        if item.sky { sky_view } else { view },
                        if item.sky { sky_proj } else { proj },
                        shadow_matrix,
                        slots,
                    ),
                    mesh: None,
                });
            }
            let last = last.as_mut().unwrap();
            let shader = last.shader;
            let layout = shader.get_layout();
            let Some(node) = scene.get_node(item.node) else {
                continue;
            };

            // Uniforms: the node's dynamic uniforms, plus the matrices and the texture
            // rectangle the engine provides under the names the shader gave them.
            set_model(&mut last.engine, shader.get_uniform_ids(), item.model);
            let values = UniformValues {
                engine: &last.engine,
                node: node.dynamic_uniforms(),
            };
            let mut sharing = Sharing {
                blocks: if item.sky { &mut sky_shared } else { &mut shared },
                shader: item.shader,
                material: item.material,
                per_node: shader.get_uniform_ids().model.as_slice(),
                own: node.uniforms(),
                inherited: node.inherited_uniforms(),
                inherited_from: node.inherited_from(),
            };

            // Instanced shaders: a node that differs from the last draw only in its instance
            // data is drawn as another instance of it. Usually that is known without making a
            // draw for the node: the same mesh and the same uniform blocks.
            let mesh = (
                item.mesh_buffer,
                item.first_index,
                item.index_count,
                item.vertex_offset,
            );
            let repeated = group.as_ref().map(|g| g.draw).filter(|&draw| {
                instancing
                    && last.mesh == Some(mesh)
                    && draws[draw].scissor == item.clip
                    && draws[draw].instance_count < MAX_INSTANCES_PER_DRAW
                    && sharing.repeats_last(layout)
            });
            if let Some(draw) = repeated {
                draws[draw].instance_count += 1;
                unused_uniforms(layout, values.node, &mut issues);
            } else {
                let Some(buffer) = gpu.gpu_mesh_buffers.get(&item.mesh_buffer) else {
                    continue;
                };
                let packed = pack_draw(layout, &values, arena, &mut issues, Some(sharing));
                let draw = GpuDraw {
                    scene: scene_id,
                    pipeline_key: key,
                    clear_depth: false,
                    textures: last.textures,
                    pipeline: last.pipeline,
                    pipeline_layout: last.pipeline_layout,
                    descriptor_sets: DescriptorSets::default(),
                    dynamic_offsets: packed.dynamic_offsets,
                    push_constants: packed.push_constants,
                    push_constant_stages: last.push_constant_stages,
                    vertex_buffer: buffer.vertex_buffer,
                    index_buffer: buffer.index_buffer,
                    first_index: item.first_index,
                    index_count: item.index_count,
                    vertex_offset: item.vertex_offset,
                    scissor: item.clip,
                    instance_count: 1,
                };
                match (&layout.instances, layout.instance_offset_index()) {
                    (Some(block), Some(offset_index)) => {
                        let previous = group.as_ref().map(|g| &draws[g.draw]);
                        if instancing
                            && previous.is_some_and(|d| d.takes_instance_of(&draw, offset_index))
                        {
                            draws[group.as_ref().unwrap().draw].instance_count += 1;
                        } else {
                            if instancing
                                && previous.is_some_and(|d| d.differs_only_in_uniforms(&draw))
                                && gpu.reported_instance_splits.insert(item.shader)
                            {
                                log::info!(
                                    "Shader {}: nodes with the same mesh and material are drawn \
                                     apart, because {} differs between them. Values in the \
                                     instance struct don't stop drawing them together.",
                                    shader.get_name().unwrap_or_else(|| item.shader.to_string()),
                                    split_reason(
                                        layout,
                                        previous.unwrap(),
                                        &draw,
                                        offset_index,
                                        node
                                    )
                                );
                            }
                            close(&mut group, draws, arena);
                            group = Some(InstanceGroup {
                                draw: draws.len(),
                                offset_index,
                                range: block.range() as usize,
                                bytes: Vec::new(),
                            });
                            draws.push(draw);
                        }
                    }
                    _ => {
                        close(&mut group, draws, arena);
                        draws.push(draw);
                    }
                }
                last.mesh = Some(mesh);
            }
            if let Some(group) = &mut group {
                pack_instance(layout, &values, &mut group.bytes, &mut issues);
            }

            for issue in issues.drain(..) {
                if gpu.reported_uniform_issues.insert((item.shader, issue)) {
                    log::warn!(
                        "Shader {}: {issue}",
                        shader.get_name().unwrap_or_else(|| item.shader.to_string())
                    );
                }
            }
        }
        close(&mut group, draws, arena);
        Ok(())
    }

    /// Copies the frame's uniform data to the uniform buffer of swapchain image `image_index`
    /// (growing it if needed) and points every pipeline's descriptor sets for that image at it.
    /// The image's previous frame must be finished.
    unsafe fn upload_uniforms(
        &mut self,
        image_index: usize,
        arena: &UniformArena,
        draws: &mut [GpuDraw],
        shadow_passes: &mut [ShadowPass],
    ) -> Result<()> {
        let needed = arena.required_size() as u64;
        let slot = &mut self.data.frame_uniforms[image_index];
        if slot.as_ref().map_or(true, |b| b.size < needed) {
            let old_handle = slot.as_ref().map(|b| b.buffer);
            if let Some(old) = slot.take() {
                old.destroy(&self.device);
            }
            let new = FrameUniformBuffer::create(
                &self.instance,
                &self.device,
                &self.data.physical_device,
                needed,
            )?;
            if let Some(old_handle) = old_handle {
                log::info!(
                    "Uniform buffer of swapchain image {image_index} grown to {} KB (handle {old_handle:?} -> {:?}).",
                    new.size / 1024,
                    new.buffer,
                );
            }
            *slot = Some(new);
        }
        let buffer = slot.as_ref().unwrap();
        buffer.write(arena.bytes());

        // Draws come grouped by shader, often by material: one with the same pipeline and
        // textures as the draw before it takes its sets without a lookup.
        let mut last: Option<(u64, PipelineKey, SamplerBindings, DescriptorSets)> = None;
        for draw in draws {
            if let Some((scene, key, textures, sets)) = &last {
                if *scene == draw.scene && *key == draw.pipeline_key && *textures == draw.textures {
                    draw.descriptor_sets = *sets;
                    continue;
                }
            }
            let pipeline = self
                .data
                .scenes
                .get_mut(&draw.scene)
                .and_then(|s| s.shader_pipelines.get_mut(&draw.pipeline_key))
                .unwrap();
            draw.descriptor_sets = pipeline.descriptor_sets(
                &self.device,
                image_index,
                &draw.textures,
                buffer.buffer,
                buffer.id,
            )?;
            last = Some((draw.scene, draw.pipeline_key, draw.textures, draw.descriptor_sets));
        }
        if !shadow_passes.is_empty() {
            let set = self.data.shadow_renderer.as_mut().unwrap().descriptor_set(
                &self.device,
                image_index,
                buffer.buffer,
                buffer.id,
            )?;
            shadow_passes.iter_mut().for_each(|p| p.descriptor_set = set);
        }
        Ok(())
    }

    /// Brings the GPU state in line with the rendered scenes: releases everything of scenes no
    /// longer rendered; uploads new mesh buffers and atlases of each rendered scene, and
    /// releases removed ones. Mesh buffers come and go without waiting for the GPU, as they do
    /// whenever a text changes.
    unsafe fn sync_gpu_state(&mut self) -> Result<()> {
        let slots = scene_slots(&*self.data.app);
        let rendered: Vec<u64> = slots
            .iter()
            .map(|&slot| scene_in(&mut *self.data.app, slot).get_id())
            .collect();
        self.release_unrendered_scenes(&rendered)?;
        for slot in slots {
            self.sync_scene(slot)?;
        }
        let upload = UploadContext {
            instance: &self.instance,
            device: &self.device,
            physical_device: self.data.physical_device,
            command_pool: self.data.command_pool,
            queue: self.data.graphics_queue,
        };
        if let Some(uploads) = self.data.mesh_uploads.submit(&upload)? {
            self.data
                .retired
                .retire(self.frame, Retired::Uploads(uploads));
        }
        Ok(())
    }

    /// Destroys everything retired. The GPU must be idle.
    unsafe fn destroy_retired(&mut self) {
        for item in self.data.retired.take_all() {
            item.destroy(&self.device, self.data.command_pool);
        }
    }

    /// Uploads new mesh buffers and atlases of the scene in `slot` and releases removed ones;
    /// creates the scene textures of the window's scenes.
    unsafe fn sync_scene(&mut self, slot: SceneSlot) -> Result<()> {
        let depth_format = get_depth_format(&self.instance, &self.data)?;
        let data = &mut self.data;
        let scene = scene_in(&mut *data.app, slot);
        let gpu = data.scenes.entry(scene.get_id()).or_default();

        let upload = UploadContext {
            instance: &self.instance,
            device: &self.device,
            physical_device: data.physical_device,
            command_pool: data.command_pool,
            queue: data.graphics_queue,
        };

        // Mesh buffers. Their contents never change once created. A removed buffer's handle
        // may already belong to a new buffer: compare ids.
        let removed: Vec<usize> = gpu
            .gpu_mesh_buffers
            .iter()
            .filter(|(&h, b)| scene.buffers.get(h).map(|b| b.get_id()) != Some(b.id))
            .map(|(&h, _)| h)
            .collect();
        for handle in removed {
            // Frames in flight may use it.
            let buffer = gpu.gpu_mesh_buffers.remove(&handle).unwrap();
            data.retired.retire(self.frame, Retired::MeshBuffer(buffer));
        }
        for buffer in scene.buffers.iter() {
            let handle = buffer.get_handle();
            if !gpu.gpu_mesh_buffers.contains_key(&handle) {
                let gpu_buffer =
                    GpuMeshBuffer::upload(&upload, &mut data.mesh_uploads, buffer, &scene.meshes)?;
                gpu.gpu_mesh_buffers.insert(handle, gpu_buffer);
            }
        }

        // Atlases.
        let removed: Vec<usize> = gpu
            .gpu_atlases
            .keys()
            .copied()
            .filter(|&h| scene.get_atlas(h).is_none())
            .collect();
        if !removed.is_empty() {
            // Frames in flight and cached descriptor sets may use the images. Pipelines,
            // with their descriptor sets, are recreated when next needed.
            self.device.device_wait_idle()?;
            gpu.shader_pipelines
                .drain()
                .for_each(|(_, p)| p.destroy(&self.device));
            for handle in removed {
                gpu.gpu_atlases
                    .remove(&handle)
                    .unwrap()
                    .destroy(&self.device);
            }
        }
        gpu.failed_atlases.retain(|&h| scene.get_atlas(h).is_some());

        // Scene textures: the window's scenes' only (no nesting). Removed ones, or ones whose
        // size or sampling changed, are dropped like atlases.
        let wanted_texture = |handle: usize| {
            let atlas = scene.get_atlas(handle)?;
            let options = atlas.get_scene_texture()?;
            let samples = if options.msaa {
                data.msaa_samples
            } else {
                vk::SampleCountFlags::_1
            };
            Some((atlas.get_width(), atlas.get_height(), samples))
        };
        let window_scene = matches!(slot, SceneSlot::Window(_));
        let stale: Vec<usize> = gpu
            .scene_textures
            .iter()
            .filter(|(&h, t)| {
                !window_scene || wanted_texture(h) != Some((t.width, t.height, t.samples))
            })
            .map(|(&h, _)| h)
            .collect();
        if !stale.is_empty() {
            self.device.device_wait_idle()?;
            gpu.shader_pipelines
                .drain()
                .for_each(|(_, p)| p.destroy(&self.device));
            for handle in stale {
                gpu.scene_textures
                    .remove(&handle)
                    .unwrap()
                    .destroy(&self.device);
            }
        }

        // The shadow map, as big as the scene's shadow light wants it.
        let wanted = scene.get_shadow_light().map(|l| l.map_size);
        if gpu.shadow_map.as_ref().map(|m| m.size) != wanted {
            if let Some(old) = gpu.shadow_map.take() {
                // Frames in flight and cached descriptor sets may use it.
                self.device.device_wait_idle()?;
                gpu.shader_pipelines
                    .drain()
                    .for_each(|(_, p)| p.destroy(&self.device));
                old.destroy(&self.device);
            }
            if let Some(size) = wanted {
                gpu.shadow_map = Some(ShadowMap::create(
                    &self.instance,
                    &self.device,
                    data.physical_device,
                    data.shadow_renderer.as_ref().unwrap(),
                    size,
                )?);
            }
        }

        for atlas in scene.atlases.iter() {
            let handle = atlas.get_handle();
            if gpu.gpu_atlases.contains_key(&handle)
                || gpu.failed_atlases.contains(&handle)
                || gpu.scene_textures.contains_key(&handle)
            {
                continue;
            }
            if let Some((width, height, samples)) = wanted_texture(handle) {
                if !window_scene {
                    continue;
                }
                match SceneTextureGpu::create(
                    &self.instance,
                    &self.device,
                    data.physical_device,
                    width,
                    height,
                    samples,
                    depth_format,
                ) {
                    Ok(texture) => {
                        gpu.scene_textures.insert(handle, texture);
                    }
                    Err(e) => {
                        log::error!(
                            "Cannot create scene texture {}: {e:#}",
                            atlas.get_name().unwrap_or_else(|| handle.to_string())
                        );
                        gpu.failed_atlases.insert(handle);
                    }
                }
                continue;
            }
            match GpuImage::upload_rgba(
                &upload,
                atlas.get_width(),
                atlas.get_height(),
                if atlas.is_cube_map() {
                    ImageLayers::Cube
                } else {
                    ImageLayers::One
                },
                atlas.get_pixels(),
                atlas.get_color_space(),
            ) {
                Ok(image) => {
                    gpu.gpu_atlases.insert(handle, image);
                }
                Err(e) => {
                    log::error!(
                        "Cannot upload atlas {}: {e:#}",
                        atlas.get_name().unwrap_or_else(|| handle.to_string())
                    );
                    gpu.failed_atlases.insert(handle);
                }
            }
        }
        Ok(())
    }

    /// Renders a frame for our Vulkan app.
    ///
    /// First come the waits: for the GPU to be done with an earlier frame and for a swapchain
    /// image. Only then is the app asked what to show (`make_frame`). With
    /// `FramePacing::Display` frames so follow the display's rhythm, whether the driver waits for
    /// it here or in presenting the frame before (as the Adreno X1-85's does), and `FrameClock`
    /// gives them times as even. When there is no image to draw to, the app isn't updated.
    pub unsafe fn render(&mut self, window: &Window) -> Result<()> {
        self.shown = false;
        // The present mode belongs to the swapchain: another pacing needs a new one.
        if self.swapchain_outdated || self.data.app.frame_pacing() != self.data.swapchain.pacing {
            self.recreate_swapchain(window)?;
            if self.swapchain_outdated {
                return Ok(());
            }
        }
        let started = Instant::now();
        let slot = frame_slot(self.frame);
        let in_flight_fence = self.data.in_flight_fences[slot];

        self.device
            .wait_for_fences(&[in_flight_fence], true, u64::MAX)?;
        while let Some(item) = self.data.retired.take_done(self.frame) {
            item.destroy(&self.device, self.data.command_pool);
        }

        let result = self.device.acquire_next_image_khr(
            self.data.swapchain.swapchain,
            u64::MAX,
            self.data.image_available_semaphores[slot],
            vk::Fence::null(),
        );

        let image_index = match result {
            Ok((image_index, _)) => image_index as usize,
            Err(vk::ErrorCode::OUT_OF_DATE_KHR) => return self.recreate_swapchain(window),
            Err(e) => return Err(anyhow!(e)),
        };

        if let Some(slot) = image_wait_slot(self.data.image_frames[image_index], self.frame) {
            let fence = self.data.in_flight_fences[slot];
            self.device.wait_for_fences(&[fence], true, u64::MAX)?;
        }

        self.data.image_frames[image_index] = Some(self.frame);

        if let Err(e) = self.make_frame(image_index, started) {
            self.give_up_image(slot);
            return Err(e);
        }
        let present_started = Instant::now();

        let wait_semaphores = &[self.data.image_available_semaphores[slot]];
        let wait_stages = &[vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT];
        let command_buffers = &[self.data.command_buffers[image_index]];
        let signal_semaphores = &[self.data.render_finished_semaphores[slot]];
        let submit_info = vk::SubmitInfo::builder()
            .wait_semaphores(wait_semaphores)
            .wait_dst_stage_mask(wait_stages)
            .command_buffers(command_buffers)
            .signal_semaphores(signal_semaphores);

        self.device.reset_fences(&[in_flight_fence])?;

        self.device
            .queue_submit(self.data.graphics_queue, &[submit_info], in_flight_fence)?;
        if let Some(timer) = &mut self.data.gpu_timer {
            timer.submitted(image_index);
        }

        let swapchains = &[self.data.swapchain.swapchain];
        let image_indices = &[image_index as u32];
        let present_info = vk::PresentInfoKHR::builder()
            .wait_semaphores(signal_semaphores)
            .swapchains(swapchains)
            .image_indices(image_indices);

        let result = self
            .device
            .queue_present_khr(self.data.present_queue, &present_info);
        self.last_present = present_started.elapsed().as_secs_f32();
        // Suboptimal: the swapchain no longer matches the surface (e.g. a resize), unless it was
        // made that way on purpose (`Swapchain::suboptimal_expected`: Android in landscape).
        let suboptimal = result == Ok(vk::SuccessCode::SUBOPTIMAL_KHR)
            && !self.data.swapchain.suboptimal_expected;
        let changed = suboptimal || result == Err(vk::ErrorCode::OUT_OF_DATE_KHR);
        self.shown = !self.resized && !changed;
        if self.resized || changed {
            self.resized = false;
            self.recreate_swapchain(window)?;
        } else if let Err(e) = result {
            return Err(anyhow!(e));
        }

        self.frame += 1;

        Ok(())
    }

    /// Updates the app and records the frame it shows, into swapchain image `image_index`,
    /// which no other frame uses any more. The waits for it began at `started`.
    unsafe fn make_frame(&mut self, image_index: usize, mut started: Instant) -> Result<()> {
        // Time since `started`, which restarts.
        let mut lap = || {
            let now = Instant::now();
            let seconds = (now - started).as_secs_f32();
            started = now;
            seconds
        };
        let mut timings = FrameTimings {
            wait: lap(),
            present: self.last_present,
            ..FrameTimings::default()
        };
        let now = self.start.elapsed().as_secs_f64();
        let time = match self.data.swapchain.pacing {
            FramePacing::Display => self.clock.tick(now),
            FramePacing::Uncapped => self.clock.real_time(now),
        };
        let moment = self.start + Duration::from_secs_f64(time);
        self.data.app.on_frame_moment(moment);
        let time = time as f32;
        self.data.app.on_update(time)?;
        timings.update = lap();
        self.prepare_scenes(time)?;
        timings.prepare = lap();
        self.sync_gpu_state()?;
        self.data.app.on_render()?;
        timings.sync = lap();

        // The last frame drawn to this image is done (`render` waited for its fence).
        let gpu = match &self.data.gpu_timer {
            Some(timer) => timer.read(&self.device, image_index)?,
            None => None,
        };
        let mut stats = FrameStats {
            timings,
            gpu,
            ..FrameStats::default()
        };
        let mut frame = self.collect_draws(&mut stats)?;
        stats.collect_time = lap();
        stats.timings.pack =
            (stats.collect_time - stats.timings.draw_items - stats.timings.sort).max(0.0);
        if let Some(check) = &mut self.rest_check {
            if check.finds_change(frame.fingerprint()) {
                log::warn!(
                    "The picture changed in frame {} with nobody asking for it: resting, it would \
                     not have been seen (`FeatherApp::next_frame`, `app::request_frame`).",
                    self.frame
                );
            }
        }
        self.upload_uniforms(
            image_index,
            &frame.arena,
            &mut frame.draws,
            &mut frame.shadow_passes,
        )?;
        stats.timings.upload = lap();
        stats.binds = record_command_buffer(
            &self.device,
            &self.data,
            image_index,
            &frame.shadow_passes,
            &frame.texture_passes,
            &frame.draws,
            frame.window_draws.clone(),
        )?;
        stats.timings.record = lap();
        self.report_frame_stats(&stats);
        Ok(())
    }

    /// Leaves the acquired swapchain image undrawn, after an error making the frame of `slot`.
    /// Acquiring it signals the slot's semaphore: an empty submission waits for that, so that
    /// the semaphore can be used again, or destroyed once the GPU is idle. The image can only be
    /// given back with its swapchain: the next frame, if there is one, makes a new one. The
    /// slot's fence stays signalled.
    unsafe fn give_up_image(&mut self, slot: usize) {
        self.swapchain_outdated = true;
        let semaphores = &[self.data.image_available_semaphores[slot]];
        let stages = &[vk::PipelineStageFlags::TOP_OF_PIPE];
        let submit_info = vk::SubmitInfo::builder()
            .wait_semaphores(semaphores)
            .wait_dst_stage_mask(stages);
        if let Err(e) =
            self.device
                .queue_submit(self.data.graphics_queue, &[submit_info], vk::Fence::null())
        {
            log::error!("Giving up a swapchain image failed: {e}");
        }
    }

    /// Recreates the swapchain for our Vulkan app. While the surface has no area, there can't be
    /// one: the old one stays, unused (`swapchain_outdated`), and a later frame replaces it. (A
    /// window being minimized: a frame may be drawn before winit's `Resized` stops the drawing.)
    unsafe fn recreate_swapchain(&mut self, window: &Window) -> Result<()> {
        let extent = self
            .instance
            .get_physical_device_surface_capabilities_khr(
                self.data.physical_device,
                self.data.surface,
            )?
            .current_extent;
        if extent.width == 0 || extent.height == 0 {
            self.swapchain_outdated = true;
            return Ok(());
        }
        self.swapchain_outdated = false;
        self.device.device_wait_idle()?;
        self.destroy_swapchain();
        self.create_swapchain_objects(window, false)
    }

    /// Creates the swapchain for the current surface and what depends on it (the parts
    /// `destroy_swapchain` destroys). With `log`, logs the surface's capabilities.
    unsafe fn create_swapchain_objects(&mut self, window: &Window, log: bool) -> Result<()> {
        self.data.swapchain =
            Swapchain::create(window, &self.instance, &self.device, &self.data, log)?;
        self.data.swapchain.create_image_views(&self.device)?;
        // The render pass and the pipelines made for it are kept unless the format changed.
        if self.data.swapchain.swapchain_format != self.data.render_pass_format {
            log::info!(
                "Swapchain format {:?} -> {:?}: new render pass and pipelines.",
                self.data.render_pass_format,
                self.data.swapchain.swapchain_format
            );
            for scene in self.data.scenes.values_mut() {
                scene.destroy_pipelines(&self.device);
            }
            self.device.destroy_render_pass(self.data.render_pass, None);
            create_render_pass(&self.instance, &self.device, &mut self.data)?;
            self.data.render_pass_format = self.data.swapchain.swapchain_format;
        }
        create_color_objects(&self.instance, &self.device, &mut self.data)?;
        create_depth_objects(&self.instance, &self.device, &mut self.data)?;
        create_framebuffers(&self.device, &mut self.data)?;
        create_command_buffers(&self.device, &mut self.data)?;
        create_gpu_timer(
            &self.instance,
            &self.device,
            &mut self.data,
            self.queue_families.graphics,
        )?;
        self.data
            .frame_uniforms
            .resize_with(self.data.swapchain.swapchain_images.len(), || None);
        // The GPU was idle since the last swapchain.
        self.data.image_frames = vec![None; self.data.swapchain.swapchain_images.len()];
        Ok(())
    }

    /// Destroys our Vulkan app.
    #[rustfmt::skip]
    pub unsafe fn destroy(&mut self) {
        self.data.app.on_destroy();
        self.device.device_wait_idle().unwrap();
        self.destroy_retired();
        save_pipeline_cache(&self.device, self.data.pipeline_cache, self.data.app.storage());

        if !self.suspended {
            self.destroy_swapchain();
        }

        self.data.in_flight_fences.iter().for_each(|f| self.device.destroy_fence(*f, None));
        self.data.render_finished_semaphores.iter().for_each(|s| self.device.destroy_semaphore(*s, None));
        self.data.image_available_semaphores.iter().for_each(|s| self.device.destroy_semaphore(*s, None));
        self.data.scenes.drain().for_each(|(_, mut s)| s.destroy(&self.device));
        self.device.destroy_render_pass(self.data.render_pass, None);
        self.device.destroy_pipeline_cache(self.data.pipeline_cache, None);
        if let Some(fallback) = self.data.fallback_texture.take() {
            fallback.destroy(&self.device);
        }
        if let Some(fallback) = self.data.fallback_cube.take() {
            fallback.destroy(&self.device);
        }
        if let Some(blank) = self.data.blank_mirror.take() {
            blank.destroy(&self.device);
        }
        if let Some(fallback) = self.data.fallback_shadow_map.take() {
            fallback.destroy(&self.device);
        }
        if let Some(renderer) = self.data.shadow_renderer.take() {
            renderer.destroy(&self.device);
        }
        self.device.destroy_sampler(self.data.texture_sampler, None);
        self.device.destroy_sampler(self.data.scene_texture_sampler, None);
        self.device.destroy_command_pool(self.data.command_pool, None);
        self.device.destroy_device(None);
        self.instance.destroy_surface_khr(self.data.surface, None);

        if self.data.validation {
            self.instance.destroy_debug_utils_messenger_ext(self.data.messenger, None);
        }

        self.instance.destroy_instance(None);
    }

    /// Destroys the parts of our Vulkan app related to the swapchain.
    #[rustfmt::skip]
    unsafe fn destroy_swapchain(&mut self) {
        self.device.free_command_buffers(self.data.command_pool, &self.data.command_buffers);
        self.data.command_buffers.clear();
        if let Some(timer) = self.data.gpu_timer.take() {
            timer.destroy(&self.device);
        }
        self.data.frame_uniforms.drain(..).flatten().for_each(|b| b.destroy(&self.device));
        self.device.destroy_image_view(self.data.depth_image_view, None);
        self.device.free_memory(self.data.depth_image_memory, None);
        self.device.destroy_image(self.data.depth_image, None);
        self.device.destroy_image_view(self.data.color_image_view, None);
        self.device.free_memory(self.data.color_image_memory, None);
        self.device.destroy_image(self.data.color_image, None);
        self.data.framebuffers.iter().for_each(|f| self.device.destroy_framebuffer(*f, None));
        // The render pass and the pipelines stay: they don't depend on the size
        // (`create_swapchain_objects` replaces them if the format changes).
        self.data.swapchain.destroy(&self.device);
    }

    /// Sets the window title from the app, when it has one (`FeatherApp::window_title`).
    fn apply_window_title(&self, window: &Window) {
        if let Some(title) = self.data.app.window_title() {
            window.set_title(&title);
        }
    }

    /// Runs `app` in a window made with `attributes`, until the window is closed, which the app
    /// can refuse (`FeatherApp::on_close_requested`), or `request_exit` is called (on Android: when
    /// the activity is finished).
    ///
    /// The engine follows winit's lifecycle, which every platform goes through:
    ///
    /// - the first `resumed` makes the window, creates the engine (`App::create`) and calls the
    ///   app's `on_create`; on Android the window has no surface before it;
    /// - `suspended` drops the surface and the swapchain (`suspend`); a later `resumed` makes
    ///   them again (`resume`);
    /// - `exiting` destroys the engine and the app (`destroy`).
    ///
    /// In debug builds, F9 suspends and resumes at once, to exercise on Windows what Android
    /// does when the app goes to the background and back. Started with the environment variable
    /// `FEATHER_CHECK_REST` set, they don't rest, but warn of changes that resting would hide.
    ///
    /// On Windows, Alt+Enter makes the window cover its screen, and puts it back, as the app can
    /// (`set_full_screen`). The app isn't told of that Enter, only of the change
    /// (`Display::full_screen`) and the new size (`on_resized`).
    ///
    /// While the window is minimized nothing is drawn or updated, and the loop sleeps until the
    /// next event. So it does while nothing changes, if the app says so (`FeatherApp::next_frame`).
    ///
    /// An error creating, resuming or drawing ends the loop and is returned. Errors from the
    /// app's input and resize handlers are logged.
    pub fn run(
        event_loop: EventLoop<()>,
        attributes: WindowAttributes,
        app: Box<dyn FeatherApp>,
    ) -> Result<()> {
        #[cfg(target_os = "android")]
        {
            use winit::platform::android::EventLoopExtAndroid;
            androidtext::set_app(event_loop.android_app().clone());
        }
        let mut runner = Runner {
            attributes,
            window: None,
            pending: Some(app),
            engine: None,
            minimized: false,
            cursor: (0.0, 0.0),
            keys_down: Vec::new(),
            modifiers: ModifiersState::empty(),
            text: TextSession::default(),
            clicks: Clicks::default(),
            touch: TouchAsMouse::default(),
            android_mouse: AndroidMouse::default(),
            pointer_kind: PointerKind::INITIAL,
            mouse_as_finger: !cfg!(target_os = "android")
                && MOUSE_AS_FINGER.load(Ordering::SeqCst),
            wheel_zoom: WheelZoom::default(),
            buttons_down: Vec::new(),
            rest: Rest::default(),
            resting_since: None,
            error: None,
        };
        *LOOP_PROXY.lock().unwrap() = Some(event_loop.create_proxy());
        let result = event_loop.run_app(&mut runner);
        #[cfg(windows)]
        altenter::unhook();
        *LOOP_PROXY.lock().unwrap() = None;
        result?;
        match runner.error {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

/// The state of `App::run`'s event loop.
struct Runner {
    /// What the window is made with, on the first `resumed`.
    attributes: WindowAttributes,
    window: Option<Window>,
    /// The app, until the engine is created on the first `resumed`.
    pending: Option<Box<dyn FeatherApp>>,
    engine: Option<App>,
    minimized: bool,
    /// Where the mouse pointer was last seen: button and wheel events don't say.
    cursor: (f32, f32),
    /// The mouse's presses, to tell clicks from drags.
    clicks: Clicks,
    /// Touches turned into mouse calls (Android, or `mouse_as_finger`).
    touch: TouchAsMouse,
    /// A mouse on Android, whose events come from the activity, not winit.
    android_mouse: AndroidMouse,
    /// What the app was last told moves the pointer.
    pointer_kind: PointerKind,
    /// Whether the mouse acts as a finger (`set_mouse_as_finger`).
    mouse_as_finger: bool,
    /// The mouse wheel as zoom gestures.
    wheel_zoom: WheelZoom,
    /// The keys the app was told are down (`on_key_pressed`) and not yet let go.
    keys_down: Vec<KeyCode>,
    /// The modifier keys down (not Android's, see `androidtext`).
    modifiers: ModifiersState,
    /// Whether the app wants text, and what the on-screen keyboard knows of it.
    text: TextSession,
    /// The mouse buttons down (not Android's, see `android_mouse`).
    buttons_down: Vec<MouseButton>,
    /// Whether to draw or to rest.
    rest: Rest,
    /// Since when the loop rests, for the log.
    resting_since: Option<Instant>,
    /// The first error that ended the loop.
    error: Option<anyhow::Error>,
}

impl ApplicationHandler for Runner {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let result = self.on_resumed(event_loop);
        self.check(result, event_loop);
    }

    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        self.release_mouse();
        if let Some(engine) = &mut self.engine {
            // Nothing is left half done: a wheel zoom or a pinch ends, a touch press is
            // cancelled.
            let zoom = self.wheel_zoom.end();
            send_zoom(engine.data.app.as_mut(), zoom);
            for call in self.touch.reset() {
                send_touch_call(engine.data.app.as_mut(), call, &mut self.cursor);
            }
            let result = unsafe { engine.suspend() };
            self.check(result, event_loop);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let result = self.on_window_event(event, event_loop);
        self.check(result, event_loop);
    }

    /// Something woke the loop (`wake_loop`): `request_exit`, a mouse or new insets on Android (the
    /// latter are for `about_to_wait`), or Alt+Enter on Windows. The exit has to be asked for here: asked for in `about_to_wait`, winit on Windows
    /// would first wait for one more event, and while the window is minimized none may come.
    fn user_event(&mut self, event_loop: &ActiveEventLoop, _: ()) {
        if !self.exit_if_requested(event_loop) {
            #[cfg(windows)]
            if let (true, Some(window)) = (altenter::take_pressed(), &self.window) {
                set_full_screen(!is_full_screen(window));
            }
            self.android_mouse_events();
            self.android_text_events();
        }
    }

    // Request a redraw when all events were processed, unless nothing changes. Not while
    // minimized: nothing would be drawn, and the loop would spin instead of waiting for the next
    // event.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.exit_if_requested(event_loop) {
            return;
        }
        // A mouse on Android has left once it has been out for a while.
        let left = self.android_mouse.tick(Instant::now());
        self.android_mouse_calls(left);
        // A wheel zoom ends once the wheel has been still for a while.
        if let Some(engine) = &mut self.engine {
            let zoom = self.wheel_zoom.tick(Instant::now());
            if zoom.is_some() {
                self.rest.happened();
            }
            send_zoom(engine.data.app.as_mut(), zoom);
            // The screen may have changed without any event of winit's.
            if let Some(window) = &self.window {
                let minimized = self.minimized || window.is_minimized() == Some(true);
                let now = is_full_screen(window);
                // Let go before the app is told: it may ask again.
                let mut request = FULL_SCREEN_REQUESTED.lock().unwrap();
                let change = take_full_screen(&mut request, now, minimized);
                drop(request);
                if let Some(on) = change {
                    log::info!("Full screen {}.", if on { "on" } else { "off" });
                    window.set_fullscreen(full_screen(on));
                }
                if engine.tell_display(window) {
                    self.rest.happened();
                }
            }
        }
        self.text_requests();
        event_loop.set_control_flow(self.draw_or_rest());
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        if let Some(mut engine) = self.engine.take() {
            unsafe { engine.destroy() };
        }
    }
}

impl Runner {
    /// Asks the window for a redraw if a frame is to be drawn; returns how long the loop may sleep
    /// otherwise.
    fn draw_or_rest(&mut self) -> ControlFlow {
        let (Some(window), Some(engine)) = (&self.window, &mut self.engine) else {
            return ControlFlow::Wait;
        };
        if self.minimized || engine.is_suspended() {
            return ControlFlow::Wait;
        }
        if FRAME_REQUESTED.swap(false, Ordering::SeqCst) {
            self.rest.happened();
        }
        let now = Instant::now();
        let timers = [self.wheel_zoom.ends_at(), self.android_mouse.leaves_at()];
        let step = self.rest.next(now, timers.into_iter().flatten().min());
        if step == Step::Draw {
            if let Some(since) = self.resting_since.take() {
                log::debug!("Drawing again after {:.3} s.", (now - since).as_secs_f32());
            }
            window.request_redraw();
            return ControlFlow::Wait;
        }
        if engine.rest_check.is_some() {
            window.request_redraw();
            return ControlFlow::Wait;
        }
        if self.resting_since.is_none() {
            log::debug!("Resting after frame {}.", engine.frame);
            self.resting_since = Some(now);
        }
        engine.clock.rest();
        match step {
            Step::SleepUntil(moment) => ControlFlow::WaitUntil(moment),
            _ => ControlFlow::Wait,
        }
    }

    /// Ends the loop if `request_exit` was called; returns whether it was.
    fn exit_if_requested(&mut self, event_loop: &ActiveEventLoop) -> bool {
        let requested = EXIT_REQUESTED.swap(false, Ordering::SeqCst);
        if requested {
            log::info!("Exit requested.");
            event_loop.exit();
        }
        requested
    }

    /// Does what the app asked for (`textinput`).
    fn text_requests(&mut self) {
        for request in textinput::take_requests() {
            self.rest.happened();
            if let Some(message) = self.text.request(request) {
                // The only on-screen keyboard is Android's.
                #[cfg(target_os = "android")]
                androidtext::send(message);
                #[cfg(not(target_os = "android"))]
                log::trace!("{message:?}");
            }
        }
    }

    /// Passes on what keyboards on Android did since the last time.
    fn android_text_events(&mut self) {
        for event in androidtext::take_events() {
            match event {
                androidtext::Event::Key(AndroidKey {
                    key,
                    pressed: true,
                    repeat,
                    text,
                }) => self.key_down(Some(key), repeat, &typed_text(Some(&text), false, false)),
                androidtext::Event::Key(AndroidKey { key, .. }) => self.key_up(key),
                androidtext::Event::Keyboard(input) => {
                    // What the app has set since comes first: it may make this one old.
                    self.text_requests();
                    if self.text.accept(&input) {
                        self.text_input(match &input.what {
                            KeyboardInput::Edited(state) => TextInput::Edited(state),
                            KeyboardInput::Action => TextInput::Action,
                            KeyboardInput::Closed => TextInput::Closed,
                        });
                    }
                }
            }
        }
    }

    /// Passes on a key press (`key`, unless it is none the engine knows) or its repeat, and then the
    /// text it types.
    fn key_down(&mut self, key: Option<KeyCode>, repeat: bool, text: &str) {
        let Some(engine) = &mut self.engine else {
            return;
        };
        self.rest.happened();
        let app = engine.data.app.as_mut();
        if let Some(key) = key {
            let down = self.keys_down.contains(&key);
            let result = match repeat {
                false => {
                    if !down {
                        self.keys_down.push(key);
                    }
                    app.on_key_pressed(key)
                }
                true if down => app.on_key_repeated(key),
                // Not pressed for the app, or let go for it when the window lost the focus.
                true => return,
            };
            if let Err(e) = result {
                log::error!("Handling key {key:?} failed: {e:#}");
            }
        }
        // The key may have switched text input on or off.
        self.text_requests();
        if self.text.is_on() && !text.is_empty() {
            self.text.typed();
            self.text_input(TextInput::Typed(text));
        }
        if let (Some(engine), Some(window)) = (&self.engine, &self.window) {
            engine.apply_window_title(window);
        }
    }

    /// Passes on that a key was let go, if the app was told it is down.
    fn key_up(&mut self, key: KeyCode) {
        let Some(engine) = &mut self.engine else {
            return;
        };
        let Some(k) = self.keys_down.iter().position(|&down| down == key) else {
            return;
        };
        self.rest.happened();
        self.keys_down.remove(k);
        if let Err(e) = engine.data.app.on_key_released(key) {
            log::error!("Handling the release of key {key:?} failed: {e:#}");
        }
        if let Some(window) = &self.window {
            engine.apply_window_title(window);
        }
    }

    fn text_input(&mut self, input: TextInput) {
        let Some(engine) = &mut self.engine else {
            return;
        };
        self.rest.happened();
        if let Err(e) = engine.data.app.on_text_input(&input) {
            log::error!("Handling typed text failed: {e:#}");
        }
        // Before the next event: that one may belong to the text before.
        self.text_requests();
    }

    /// Passes on what a mouse on Android did since the last time.
    fn android_mouse_events(&mut self) {
        for event in androidmouse::take_events() {
            if event.is_cancel() {
                self.clicks.cancel();
            }
            let calls = self.android_mouse.event(&event, Instant::now());
            self.android_mouse_calls(calls);
        }
    }

    /// Ends what the mouse is doing, without clicks; on Android it also lets go and leaves.
    fn release_mouse(&mut self) {
        self.android_mouse_events();
        self.clicks.cancel();
        let calls = self.android_mouse.reset();
        self.android_mouse_calls(calls);
    }

    /// Makes the calls for a mouse on Android, the same as winit's events make on Windows.
    fn android_mouse_calls(&mut self, calls: impl IntoIterator<Item = PointerCall>) {
        let (Some(engine), Some(window)) = (&mut self.engine, &self.window) else {
            return;
        };
        let (cursor, wheel_zoom) = (&mut self.cursor, &mut self.wheel_zoom);
        let clicks = &mut self.clicks;
        for call in calls {
            self.rest.happened();
            set_pointer_kind(
                engine.data.app.as_mut(),
                &mut self.pointer_kind,
                PointerKind::Mouse,
            );
            match call {
                PointerCall::Moved(x, y) => mouse_moved(engine, cursor, clicks, x, y),
                PointerCall::Button { button, pressed } => {
                    mouse_button(engine, window, wheel_zoom, clicks, button, pressed, *cursor)
                }
                PointerCall::Wheel(x, y) => mouse_wheel(engine, wheel_zoom, x, y, *cursor),
                PointerCall::Left => mouse_left(engine, wheel_zoom),
                PointerCall::Cancelled => {
                    if let Err(e) = engine.data.app.on_mouse_cancelled() {
                        log::error!("Handling a cancelled mouse press failed: {e:#}");
                    }
                }
            }
        }
    }

    /// Ends the loop on the first error, keeping it for `App::run` to return.
    fn check(&mut self, result: Result<()>, event_loop: &ActiveEventLoop) {
        if let Err(e) = result {
            log::error!("{e:#}");
            self.error.get_or_insert(e);
            event_loop.exit();
        }
    }

    /// The first `resumed` makes the window and creates the engine; later ones (after
    /// `suspended`) bring back the surface.
    fn on_resumed(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        self.rest.happened();
        if self.window.is_none() {
            let mut attributes = self.attributes.clone();
            if let Some(on) = FULL_SCREEN_REQUESTED.lock().unwrap().take() {
                attributes = attributes.with_fullscreen(full_screen(on));
            }
            self.window = Some(event_loop.create_window(attributes)?);
        }
        let window = self.window.as_ref().unwrap();
        if let Some(app) = self.pending.take() {
            let mut engine = unsafe { App::create(window, app)? };
            engine.apply_window_title(window);
            if self.mouse_as_finger {
                log::info!("The mouse acts as a finger.");
                let app = engine.data.app.as_mut();
                set_pointer_kind(app, &mut self.pointer_kind, PointerKind::Touch);
            }
            engine.tell_display(window);
            let size = window.inner_size();
            if size.width > 0 && size.height > 0 {
                engine.data.app.on_resized(size.width, size.height)?;
            }
            self.engine = Some(engine);
        } else if let Some(engine) = &mut self.engine {
            unsafe { engine.resume(window)? };
        }
        Ok(())
    }

    fn on_window_event(&mut self, event: WindowEvent, event_loop: &ActiveEventLoop) -> Result<()> {
        // A finger takes over from a mouse on Android: the mouse leaves first, or its leaving,
        // told a little later (`AndroidMouse::tick`), would end what the finger does.
        if let WindowEvent::Touch(Touch {
            phase: TouchPhase::Started,
            ..
        }) = event
        {
            self.release_mouse();
        }
        if event != WindowEvent::RedrawRequested {
            self.rest.happened();
        }
        let (Some(engine), Some(window)) = (&mut self.engine, &self.window) else {
            return Ok(());
        };
        // Before the `on_resized` a new scaling brings on Windows.
        if let WindowEvent::ScaleFactorChanged { .. } | WindowEvent::Resized(_) = event {
            engine.tell_display(window);
        }
        match event {
            // Render a frame if the engine is not being destroyed and has a surface.
            WindowEvent::RedrawRequested
                if !event_loop.exiting() && !self.minimized && !engine.is_suspended() =>
            {
                // Winit passed on all touches that came before this.
                let now = Instant::now();
                self.touch.still_down(now);
                if let Some(check) = &mut engine.rest_check {
                    // Known only now: something may have happened since the frame was asked for.
                    check.extra_frame = self.rest.next(now, None) != Step::Draw
                        && !FRAME_REQUESTED.load(Ordering::SeqCst);
                }
                unsafe { engine.render(window)? };
                if engine.shown {
                    let moving = self.touch.is_down()
                        || self.android_mouse.is_down()
                        || !self.buttons_down.is_empty()
                        || engine.has_animations();
                    self.rest.drawn(engine.data.app.next_frame(), moving);
                } else {
                    self.rest.happened();
                }
            }
            // Mark the window as having been resized.
            WindowEvent::Resized(size) => {
                if size.width == 0 || size.height == 0 {
                    self.minimized = true;
                    // The loop sleeps now, so nothing would notice that the wheel is still.
                    send_zoom(engine.data.app.as_mut(), self.wheel_zoom.end());
                } else {
                    self.minimized = false;
                    engine.resized = true;
                    if let Err(e) = engine.data.app.on_resized(size.width, size.height) {
                        log::error!("Handling the window resize failed: {e:#}");
                    }
                }
            }
            // The mouse as a finger.
            WindowEvent::CursorMoved { .. }
            | WindowEvent::CursorLeft { .. }
            | WindowEvent::MouseInput { .. }
                if self.mouse_as_finger =>
            {
                if let Some(phase) = finger_phase(&event, &mut self.cursor) {
                    if phase == TouchPhase::Started {
                        send_zoom(engine.data.app.as_mut(), self.wheel_zoom.end());
                    }
                    let ((x, y), now) = (self.cursor, Instant::now());
                    let scale = scale_factor(window);
                    for call in self.touch.touch(MOUSE_FINGER, phase, x, y, now, scale) {
                        send_touch_call(engine.data.app.as_mut(), call, &mut self.cursor);
                    }
                    engine.apply_window_title(window);
                }
            }
            // Pass the mouse to the app.
            WindowEvent::CursorMoved { position, .. } => {
                let (x, y) = (position.x as f32, position.y as f32);
                mouse_moved(engine, &mut self.cursor, &mut self.clicks, x, y);
            }
            WindowEvent::CursorLeft { .. } => mouse_left(engine, &mut self.wheel_zoom),
            WindowEvent::MouseInput { state, button, .. } => {
                let pressed = state == ElementState::Pressed;
                self.buttons_down.retain(|&b| b != button);
                if pressed {
                    self.buttons_down.push(button);
                }
                let (wheel_zoom, clicks) = (&mut self.wheel_zoom, &mut self.clicks);
                mouse_button(
                    engine,
                    window,
                    wheel_zoom,
                    clicks,
                    button,
                    pressed,
                    self.cursor,
                );
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (dx, dy) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x, y),
                    MouseScrollDelta::PixelDelta(p) => (
                        p.x as f32 / PIXELS_PER_WHEEL_LINE,
                        p.y as f32 / PIXELS_PER_WHEEL_LINE,
                    ),
                };
                if !self.mouse_as_finger {
                    mouse_wheel(engine, &mut self.wheel_zoom, dx, dy, self.cursor);
                } else if self.modifiers.control_key() && !self.touch.is_down() {
                    // In place of two fingers.
                    let (x, y) = self.cursor;
                    for zoom in self.wheel_zoom.turn(dy, x, y, Instant::now()) {
                        send_zoom(engine.data.app.as_mut(), Some(zoom));
                    }
                }
            }
            // Touches, on Android, as the mouse (`touch.rs`); a real mouse there comes through
            // `androidmouse.rs`. Windows sends mouse events for
            // touch screens itself.
            WindowEvent::Touch(Touch {
                id,
                phase,
                location,
                ..
            }) if cfg!(target_os = "android") => {
                let (x, y) = (location.x as f32, location.y as f32);
                let (now, scale) = (Instant::now(), scale_factor(window));
                for call in self.touch.touch(id, phase, x, y, now, scale) {
                    let app = engine.data.app.as_mut();
                    set_pointer_kind(app, &mut self.pointer_kind, PointerKind::Touch);
                    send_touch_call(engine.data.app.as_mut(), call, &mut self.cursor);
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } => {
                let key = match event.physical_key {
                    PhysicalKey::Code(key) => Some(key),
                    PhysicalKey::Unidentified(_) => None,
                };
                let pressed = event.state == ElementState::Pressed;
                if let (false, Some(key)) = (pressed, key) {
                    self.key_up(key);
                } else if pressed
                    && !event.repeat
                    && key == Some(KeyCode::F9)
                    && cfg!(debug_assertions)
                {
                    // F9 in debug builds: suspend and resume, as Android does (see `App::run`).
                    unsafe {
                        engine.suspend()?;
                        engine.resume(window)?;
                    }
                } else if pressed {
                    // With Ctrl, unlike `event.text`: it makes control characters of letters. AltGr
                    // isn't Alt here.
                    #[cfg(not(target_os = "android"))]
                    let text = event.text_with_all_modifiers();
                    // Only if the activity leaves the keys to winit (`androidtext.rs`).
                    #[cfg(target_os = "android")]
                    let text = event.text.as_deref();
                    #[allow(unused_mut)]
                    let mut text = text.map(str::to_owned);
                    #[cfg(windows)]
                    if let Some(pair) = altenter::take_pair() {
                        text.get_or_insert_with(|| pair.to_string());
                    }
                    let alt = self.modifiers.alt_key();
                    let text = typed_text(text.as_deref(), alt, is_synthetic);
                    self.key_down(key, event.repeat, &text);
                }
            }
            // Keys let go in another window: released for the app when the focus goes.
            // A mouse button may be let go there too: it makes no click.
            WindowEvent::Focused(false) => {
                self.clicks.cancel();
                self.buttons_down.clear();
                if self.mouse_as_finger {
                    for call in self.touch.reset() {
                        send_touch_call(engine.data.app.as_mut(), call, &mut self.cursor);
                    }
                }
                for key in std::mem::take(&mut self.keys_down) {
                    if let Err(e) = engine.data.app.on_key_released(key) {
                        log::error!("Handling the release of key {key:?} failed: {e:#}");
                    }
                }
            }
            // Leave the loop, if the app lets it; the engine is destroyed in `exiting`.
            WindowEvent::CloseRequested => {
                let exits = || event_loop.exiting() || EXIT_REQUESTED.load(Ordering::SeqCst);
                if exits() || may_close(engine.data.app.as_mut()) {
                    event_loop.exit();
                } else if window.is_minimized() == Some(true) && !exits() {
                    // What the app asks the user has to be seen.
                    window.set_minimized(false);
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// Whether the app lets the user close the window. If asking it fails, it may have changes it
/// couldn't ask about, so no.
fn may_close(app: &mut dyn FeatherApp) -> bool {
    let may = app.on_close_requested().unwrap_or_else(|e| {
        log::error!("Asking the app whether the window may close failed: {e:#}");
        false
    });
    if !may {
        log::info!("The app keeps its window open.");
    }
    may
}

/// Window pixels per density-independent pixel: the app's (`set_scale_factor`), or else winit's,
/// unless Android's activity knows better (`androiddisplay.rs`).
fn scale_factor(window: &Window) -> f32 {
    let chosen = *SCALE_FACTOR.lock().unwrap();
    chosen
        .or_else(androiddisplay::scale_factor)
        .unwrap_or_else(|| window.scale_factor() as f32)
}

/// What `set_full_screen` means to winit: the screen the window is on, in the mode it has.
fn full_screen(on: bool) -> Option<Fullscreen> {
    on.then_some(Fullscreen::Borderless(None))
}

/// `Display::full_screen`.
fn is_full_screen(window: &Window) -> bool {
    if cfg!(target_os = "android") {
        androiddisplay::full_screen()
    } else {
        window.fullscreen().is_some()
    }
}

/// The mouse moved to `(x, y)`: kept in `cursor`, passed to the app.
fn mouse_moved(
    engine: &mut App,
    cursor: &mut (f32, f32),
    clicks: &mut Clicks,
    x: f32,
    y: f32,
) {
    *cursor = (x, y);
    clicks.moved(x, y);
    if let Err(e) = engine.data.app.on_mouse_moved(x, y) {
        log::error!("Handling a mouse move failed: {e:#}");
    }
}

/// What a mouse event means when the mouse is a finger (`set_mouse_as_finger`), at `cursor`, which
/// follows the mouse. Moves come also while no finger is down; `TouchAsMouse` ignores them.
fn finger_phase(event: &WindowEvent, cursor: &mut (f32, f32)) -> Option<TouchPhase> {
    match event {
        WindowEvent::CursorMoved { position, .. } => {
            *cursor = (position.x as f32, position.y as f32);
            Some(TouchPhase::Moved)
        }
        WindowEvent::MouseInput {
            state,
            button: MouseButton::Left,
            ..
        } => Some(match state {
            ElementState::Pressed => TouchPhase::Started,
            ElementState::Released => TouchPhase::Ended,
        }),
        _ => None,
    }
}

/// The mouse left the window. A wheel zoom going on ends.
fn mouse_left(engine: &mut App, wheel_zoom: &mut WheelZoom) {
    send_zoom(engine.data.app.as_mut(), wheel_zoom.end());
    if let Err(e) = engine.data.app.on_mouse_left() {
        log::error!("Handling the mouse leaving failed: {e:#}");
    }
}

/// A mouse button went down or up, with the pointer at `cursor`, and maybe clicked. A wheel zoom
/// going on ends.
fn mouse_button(
    engine: &mut App,
    window: &Window,
    wheel_zoom: &mut WheelZoom,
    clicks: &mut Clicks,
    button: MouseButton,
    pressed: bool,
    (x, y): (f32, f32),
) {
    let now = Instant::now();
    send_zoom(engine.data.app.as_mut(), wheel_zoom.end());
    if let Err(e) = engine.data.app.on_mouse_button(button, pressed, x, y) {
        log::error!("Handling mouse button {button:?} failed: {e:#}");
    }
    if pressed {
        let rules = ClickRules::mouse(scale_factor(window));
        clicks.press(button, x, y, now, &rules);
    } else if let Some(click) = clicks.release(button) {
        if let Err(e) = engine.data.app.on_click(click) {
            log::error!("Handling a click ({click:?}) failed: {e:#}");
        }
    }
    engine.apply_window_title(window);
}

/// The wheel turned by `(dx, dy)` lines, with the pointer at `cursor`. Every turn zooms too
/// (`FeatherApp::on_zoom`).
fn mouse_wheel(
    engine: &mut App,
    wheel_zoom: &mut WheelZoom,
    dx: f32,
    dy: f32,
    (x, y): (f32, f32),
) {
    if let Err(e) = engine.data.app.on_mouse_wheel(dx, dy, x, y) {
        log::error!("Handling the mouse wheel failed: {e:#}");
    }
    for zoom in wheel_zoom.turn(dy, x, y, Instant::now()) {
        send_zoom(engine.data.app.as_mut(), Some(zoom));
    }
}

/// Tells the app that `kind` moves the pointer now, when it was the other before.
fn set_pointer_kind(app: &mut dyn FeatherApp, current: &mut PointerKind, kind: PointerKind) {
    if *current != kind {
        *current = kind;
        if let Err(e) = app.on_pointer_kind(kind) {
            log::error!("Handling the pointer's kind ({kind:?}) failed: {e:#}");
        }
    }
}

/// Passes `zoom`, if any, to the app.
fn send_zoom(app: &mut dyn FeatherApp, zoom: Option<Zoom>) {
    if let Some(zoom) = zoom {
        if let Err(e) = app.on_zoom(zoom) {
            log::error!("Handling a zoom ({zoom:?}) failed: {e:#}");
        }
    }
}

/// Passes what a touch means (`touch.rs`) to the app; a mouse move is kept in `cursor`.
fn send_touch_call(app: &mut dyn FeatherApp, call: MouseCall, cursor: &mut (f32, f32)) {
    let result = match call {
        MouseCall::Moved(x, y) => {
            *cursor = (x, y);
            app.on_mouse_moved(x, y)
        }
        MouseCall::Button {
            button,
            pressed,
            x,
            y,
        } => app.on_mouse_button(button, pressed, x, y),
        MouseCall::Click(click) => app.on_click(click),
        MouseCall::Left => app.on_mouse_left(),
        MouseCall::Cancelled => app.on_mouse_cancelled(),
        MouseCall::Zoom(zoom) => app.on_zoom(zoom),
    };
    if let Err(e) = result {
        log::error!("Handling a touch ({call:?}) failed: {e:#}");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn full_screen_is_changed_once_and_not_while_minimized() {
        use super::*;
        let mut request = Some(true);
        // Minimized: it waits.
        assert_eq!(take_full_screen(&mut request, false, true), None);
        assert_eq!(take_full_screen(&mut request, false, false), Some(true));
        assert_eq!(take_full_screen(&mut request, false, false), None);
        // What already is: nothing to do, now or later.
        request = Some(true);
        assert_eq!(take_full_screen(&mut request, true, false), None);
        assert_eq!(request, None);
        request = Some(false);
        assert_eq!(take_full_screen(&mut request, true, false), Some(false));
    }

    #[test]
    fn only_a_positive_scale_factor_is_taken() {
        use super::*;
        let now = || *SCALE_FACTOR.lock().unwrap();
        set_scale_factor(Some(2.5));
        assert_eq!(now(), Some(2.5));
        for bad in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            set_scale_factor(Some(bad));
            assert_eq!(now(), Some(2.5));
        }
        set_scale_factor(None);
        assert_eq!(now(), None);
    }

    #[test]
    fn a_mouse_as_a_finger_touches_with_the_left_button_only() {
        use super::*;
        use winit::event::DeviceId;
        let device_id = DeviceId::dummy();
        let moved = |x, y| WindowEvent::CursorMoved {
            device_id,
            position: winit::dpi::PhysicalPosition::new(x, y),
        };
        let button = |button, state| WindowEvent::MouseInput {
            device_id,
            state,
            button,
        };
        let (mut touch, mut cursor) = (TouchAsMouse::default(), (0.0, 0.0));
        let now = Instant::now();
        let mut calls = |event: WindowEvent| match finger_phase(&event, &mut cursor) {
            Some(phase) => touch.touch(MOUSE_FINGER, phase, cursor.0, cursor.1, now, 1.0),
            None => Vec::new(),
        };
        use ElementState::{Pressed, Released};
        // No hovering, and no other button.
        assert!(calls(moved(10.0, 20.0)).is_empty());
        assert!(calls(button(MouseButton::Right, Pressed)).is_empty());
        assert!(calls(button(MouseButton::Right, Released)).is_empty());
        // The left one touches where the mouse is, and drags.
        let left = |pressed, x, y| MouseCall::Button {
            button: MouseButton::Left,
            pressed,
            x,
            y,
        };
        assert_eq!(
            calls(button(MouseButton::Left, Pressed)),
            [MouseCall::Moved(10.0, 20.0), left(true, 10.0, 20.0)]
        );
        assert_eq!(calls(moved(60.0, 20.0)), [MouseCall::Moved(60.0, 20.0)]);
        // Out of the window the drag goes on, as Windows keeps sending moves.
        assert!(calls(WindowEvent::CursorLeft { device_id }).is_empty());
        assert_eq!(
            calls(button(MouseButton::Left, Released)),
            [left(false, 60.0, 20.0), MouseCall::Left]
        );
        assert!(calls(moved(70.0, 20.0)).is_empty());
    }

    #[test]
    fn a_change_is_found_only_in_a_frame_nobody_asked_for() {
        let mut check = super::RestCheck::default();
        let mut frame = |extra, picture| {
            check.extra_frame = extra;
            check.finds_change(picture)
        };
        assert!(!frame(true, 1));
        assert!(!frame(false, 2));
        assert!(!frame(true, 2));
        assert!(frame(true, 3));
        assert!(!frame(true, 3));
    }

    #[test]
    fn window_icon_from_png() {
        let png = include_bytes!("../testdata/atlas_512.png");
        assert!(super::window_icon_from_png(png).is_ok());
        assert!(super::window_icon_from_png(b"not a png").is_err());
    }
}
