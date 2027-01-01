use std::collections::{HashMap, HashSet};

use vulkanalia::prelude::v1_0::*;

use super::buffers::FrameUniformBuffer;
use super::featherapp::FeatherApp;
use super::gpuimage::GpuImage;
use super::gpumeshbuffer::GpuMeshBuffer;
use super::gputimer::GpuTimer;
use super::meshuploads::MeshUploads;
use super::physicaldevice::DeviceFeatures;
use super::pipeline::{PipelineKey, ShaderPipeline};
use super::retired::{Retired, RetiredQueue};
use super::scenetexture::SceneTextureGpu;
use super::shadowpass::{ShadowMap, ShadowRenderer};
use super::swapchain::Swapchain;
use super::uniformdata::UniformIssue;

/// The Vulkan handles and associated properties used by our Vulkan app.
pub struct AppData {
    pub app: Box<dyn FeatherApp>,
    // Debug
    /// Whether the validation layers are on (debug builds, when installed).
    pub validation: bool,
    pub messenger: vk::DebugUtilsMessengerEXT,
    // Surface
    pub surface: vk::SurfaceKHR,
    // Physical Device / Logical Device
    pub physical_device: vk::PhysicalDevice,
    pub msaa_samples: vk::SampleCountFlags,
    /// The optional features the device has, and which are enabled.
    pub features: DeviceFeatures,
    pub graphics_queue: vk::Queue,
    pub present_queue: vk::Queue,
    // Swapchain
    pub swapchain: Swapchain,
    // Pipeline
    /// The window's render pass. It depends on the swapchain's format and the sample count,
    /// not on the window's size, so it (and the pipelines made for it) outlive a new
    /// swapchain of the same format: resizing, rotating or resuming keeps them.
    pub render_pass: vk::RenderPass,
    /// The swapchain format `render_pass` was made for.
    pub render_pass_format: vk::Format,
    /// The device's pipeline cache, kept between runs (`pipelinecache.rs`).
    pub pipeline_cache: vk::PipelineCache,
    /// The larger of the device's `minUniformBufferOffsetAlignment` and
    /// `minStorageBufferOffsetAlignment`: uniform blocks and instance data of a frame start at
    /// multiples of it.
    pub min_dynamic_alignment: u64,
    // Framebuffers
    pub framebuffers: Vec<vk::Framebuffer>,
    // Command Pool
    pub command_pool: vk::CommandPool,
    // Color
    pub color_image: vk::Image,
    pub color_image_memory: vk::DeviceMemory,
    pub color_image_view: vk::ImageView,
    // Depth
    pub depth_image: vk::Image,
    pub depth_image_memory: vk::DeviceMemory,
    pub depth_image_view: vk::ImageView,
    /// GPU state of each rendered scene, by `Scene::get_id`. It is keyed by the scene's
    /// handles, so each scene has its own; it is released when the scene is no longer
    /// rendered.
    pub scenes: HashMap<u64, SceneGpuState>,
    // Textures
    /// Sampler used for every texture.
    pub texture_sampler: vk::Sampler,
    /// The sampler of scene textures: like `texture_sampler`, but clamping.
    pub scene_texture_sampler: vk::Sampler,
    /// 1x1 dark grey: what a mirror shows when there is no reflection to show.
    pub blank_mirror: Option<GpuImage>,
    /// 1x1 magenta image bound to samplers without a valid texture.
    pub fallback_texture: Option<GpuImage>,
    /// The same as a cube map, for `samplerCube`s.
    pub fallback_cube: Option<GpuImage>,
    /// The shadow pass's render pass, pipeline and sampler.
    pub shadow_renderer: Option<ShadowRenderer>,
    /// 1x1 white image bound to shadow map samplers of scenes without a shadow light: lit
    /// everywhere.
    pub fallback_shadow_map: Option<GpuImage>,
    // Buffers
    /// Uniform data of each swapchain image's frame; created and grown when needed.
    pub frame_uniforms: Vec<Option<FrameUniformBuffer>>,
    /// Data of new mesh buffers, submitted at the end of `App::sync_gpu_state`.
    pub mesh_uploads: MeshUploads,
    /// Removed mesh buffers and finished uploads, until no frame uses them.
    pub retired: RetiredQueue<Retired>,
    // Command Buffers
    pub command_buffers: Vec<vk::CommandBuffer>,
    /// Times the frames on the GPU, while there is a swapchain; `None` when the GPU has no
    /// timestamps.
    pub gpu_timer: Option<GpuTimer>,
    // Sync Objects
    pub image_available_semaphores: Vec<vk::Semaphore>,
    pub render_finished_semaphores: Vec<vk::Semaphore>,
    pub in_flight_fences: Vec<vk::Fence>,
    /// The number of the frame last drawn to each swapchain image: what belongs to the image
    /// (command buffer, uniforms, queries) is in use until that frame is done
    /// (`syncobjects::image_wait_slot`).
    pub image_frames: Vec<Option<u64>>,
}

/// The GPU state of one rendered scene.
#[derive(Default)]
pub struct SceneGpuState {
    /// Pipelines of the scene's shaders, by shader handle, transparency, sky or not, and kind of target (a
    /// scene may be drawn into the window and into textures in one frame). Created when first
    /// needed; destroyed when the window's format changes.
    pub shader_pipelines: HashMap<PipelineKey, ShaderPipeline>,
    /// Pipelines that could not be created; their nodes are not drawn.
    pub failed_pipelines: HashSet<PipelineKey>,
    /// Uniform problems already logged, per shader handle, so each is logged once.
    pub reported_uniform_issues: HashSet<(usize, UniformIssue)>,
    /// Instanced shaders (by handle) whose nodes were drawn apart because of values outside
    /// the instance struct, already logged.
    pub reported_instance_splits: HashSet<usize>,
    /// Shaders (by handle) already hinted at: their nodes would be drawn together with an
    /// instance block (`scene::repeated_draws`).
    pub hinted_shaders: HashSet<usize>,
    /// Frames this scene was drawn, for the instancing hint's interval.
    pub frames_drawn: u64,
    /// Mesh buffers on the GPU, by mesh buffer handle.
    pub gpu_mesh_buffers: HashMap<usize, GpuMeshBuffer>,
    /// Atlases on the GPU, by atlas handle.
    pub gpu_atlases: HashMap<usize, GpuImage>,
    /// Atlases that could not be uploaded; their textures show the fallback texture.
    pub failed_atlases: HashSet<usize>,
    /// The shadow map, while the scene has a shadow light.
    pub shadow_map: Option<ShadowMap>,
    /// Whether the scene not having a camera was logged (once until it has one again).
    pub warned_no_camera: bool,
    /// Whether a sky not being drawn through an orthographic camera was logged (once until
    /// it is drawn).
    pub warned_sky_camera: bool,
    /// The scene's scene textures (`Atlas::scene_texture`), by atlas handle, while it is one
    /// of the window's scenes.
    pub scene_textures: HashMap<usize, SceneTextureGpu>,
    /// Whether a problem with this texture scene's target was logged (once until it is fixed).
    pub warned_texture_target: bool,
    /// Mirrors (by handle) whose problem was logged (once until it is fixed).
    pub warned_mirrors: HashSet<usize>,
}

impl SceneGpuState {
    /// Destroys the pipelines (they depend on the window's format); they are recreated when needed.
    /// The GPU must not be using them.
    pub unsafe fn destroy_pipelines(&mut self, device: &Device) {
        self.shader_pipelines
            .drain()
            .for_each(|(_, p)| p.destroy(device));
        self.failed_pipelines.clear();
    }

    /// Destroys everything. The GPU must not be using any of it.
    pub unsafe fn destroy(&mut self, device: &Device) {
        self.destroy_pipelines(device);
        self.gpu_atlases
            .drain()
            .for_each(|(_, a)| a.destroy(device));
        self.gpu_mesh_buffers
            .drain()
            .for_each(|(_, b)| b.destroy(device));
        if let Some(map) = self.shadow_map.take() {
            map.destroy(device);
        }
        self.scene_textures
            .drain()
            .for_each(|(_, t)| t.destroy(device));
    }
}
