use std::collections::HashMap;

use anyhow::Result;
use vulkanalia::bytecode::Bytecode;
use vulkanalia::prelude::v1_0::*;

use super::appdata::AppData;
use super::dephobjects::get_depth_format;
use super::shader::Shader;
use super::shaderlayout::{ShaderLayout, ShaderStages};
use super::vertex::Vertex;

//================================================
// Pipeline
//================================================

pub unsafe fn create_render_pass(
    instance: &Instance,
    device: &Device,
    data: &mut AppData,
) -> Result<()> {
    // Attachments
    //
    // Multisampled: a multisampled colour image (attachment 0) resolved into the swapchain
    // image (attachment 2). With 1 sample there is nothing to resolve: the swapchain image is
    // the colour attachment and the pass has only two attachments (`create_framebuffers`).

    let multisampled = data.msaa_samples != vk::SampleCountFlags::_1;

    let color_attachment = vk::AttachmentDescription::builder()
        .format(data.swapchain.swapchain_format)
        .samples(data.msaa_samples)
        .load_op(vk::AttachmentLoadOp::CLEAR)
        // Multisampled, only its resolve (the swapchain image) is read afterwards: not storing
        // the multisampled image saves writing it to memory every frame on tile-based GPUs.
        .store_op(if multisampled {
            vk::AttachmentStoreOp::DONT_CARE
        } else {
            vk::AttachmentStoreOp::STORE
        })
        .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
        .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
        .initial_layout(vk::ImageLayout::UNDEFINED)
        .final_layout(if multisampled {
            vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL
        } else {
            vk::ImageLayout::PRESENT_SRC_KHR
        });

    let depth_stencil_attachment = vk::AttachmentDescription::builder()
        .format(get_depth_format(instance, data)?)
        .samples(data.msaa_samples)
        .load_op(vk::AttachmentLoadOp::CLEAR)
        .store_op(vk::AttachmentStoreOp::DONT_CARE)
        .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
        .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
        .initial_layout(vk::ImageLayout::UNDEFINED)
        .final_layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL);

    let color_resolve_attachment = vk::AttachmentDescription::builder()
        .format(data.swapchain.swapchain_format)
        .samples(vk::SampleCountFlags::_1)
        .load_op(vk::AttachmentLoadOp::DONT_CARE)
        .store_op(vk::AttachmentStoreOp::STORE)
        .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
        .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
        .initial_layout(vk::ImageLayout::UNDEFINED)
        .final_layout(vk::ImageLayout::PRESENT_SRC_KHR);

    // Subpasses

    let color_attachment_ref = vk::AttachmentReference::builder()
        .attachment(0)
        .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL);

    let depth_stencil_attachment_ref = vk::AttachmentReference::builder()
        .attachment(1)
        .layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL);

    let color_resolve_attachment_ref = vk::AttachmentReference::builder()
        .attachment(2)
        .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL);

    let color_attachments = &[color_attachment_ref];
    let resolve_attachments = &[color_resolve_attachment_ref];
    let mut subpass = vk::SubpassDescription::builder()
        .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
        .color_attachments(color_attachments)
        .depth_stencil_attachment(&depth_stencil_attachment_ref);
    if multisampled {
        subpass = subpass.resolve_attachments(resolve_attachments);
    }

    // Dependencies

    // The frame before may still be drawn, and the colour (multisampled) and depth images are
    // shared by all frames: wait for its writes to them.
    let dependency = vk::SubpassDependency::builder()
        .src_subpass(vk::SUBPASS_EXTERNAL)
        .dst_subpass(0)
        .src_stage_mask(
            vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
                | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
        )
        .src_access_mask(
            vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
        )
        .dst_stage_mask(
            vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
                | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
        )
        .dst_access_mask(
            vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_READ
                | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
        );

    // Create

    let all = [
        color_attachment,
        depth_stencil_attachment,
        color_resolve_attachment,
    ];
    let attachments = if multisampled { &all[..] } else { &all[..2] };
    let subpasses = &[subpass];
    let dependencies = &[dependency];
    let info = vk::RenderPassCreateInfo::builder()
        .attachments(attachments)
        .subpasses(subpasses)
        .dependencies(dependencies);

    data.render_pass = device.create_render_pass(&info, None)?;

    Ok(())
}

/// What a pipeline renders into. Pipelines must be recreated when any of it changes (i.e.
/// with the swapchain).
pub struct PipelineTarget {
    pub kind: TargetKind,
    pub render_pass: vk::RenderPass,
    pub msaa_samples: vk::SampleCountFlags,
    /// Whether to shade per sample (`DeviceFeatures::sample_rate_shading`).
    pub sample_shading: bool,
    pub extent: vk::Extent2D,
    /// The device's pipeline cache (`pipelinecache.rs`).
    pub cache: vk::PipelineCache,
}

/// The kind of target a pipeline renders into. A pipeline works with every render pass that has
/// the same formats and samples: all scene textures with the same samples share theirs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TargetKind {
    Window,
    /// A scene texture drawn with this many samples per pixel.
    SceneTexture(vk::SampleCountFlags),
}

/// Identifies a pipeline: a shader drawn either opaque or transparent (`Node::is_transparent`),
/// as a sky or not, into the window or a scene texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PipelineKey {
    /// Handle of the shader in `Scene::shaders`.
    pub shader: usize,
    /// Alpha blending on and depth writes off.
    pub transparent: bool,
    /// Draws skies (`Node::is_sky`): no depth writes, both sides of the triangles.
    pub sky: bool,
    pub target: TargetKind,
}

/// The most samplers a shader may have: the material's textures and the shadow map, with room
/// to spare.
pub const MAX_SAMPLERS: usize = 8;
/// The most descriptor sets a shader may use (Vulkan guarantees 4 bound at once).
pub const MAX_SETS: usize = 4;

/// The image view and sampler bound to each sampler of a draw's shader, in
/// `ShaderLayout::samplers` order: a small inline array, so a draw's textures are kept, compared
/// and hashed (to find its descriptor sets) without allocating.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SamplerBindings {
    items: [(vk::ImageView, vk::Sampler); MAX_SAMPLERS],
    len: u8,
}

impl Default for SamplerBindings {
    fn default() -> Self {
        Self {
            items: [(vk::ImageView::null(), vk::Sampler::null()); MAX_SAMPLERS],
            len: 0,
        }
    }
}

impl SamplerBindings {
    pub fn as_slice(&self) -> &[(vk::ImageView, vk::Sampler)] {
        &self.items[..self.len as usize]
    }
}

impl FromIterator<(vk::ImageView, vk::Sampler)> for SamplerBindings {
    /// Panics past `MAX_SAMPLERS` (`ShaderPipeline::create` refuses such shaders).
    fn from_iter<I: IntoIterator<Item = (vk::ImageView, vk::Sampler)>>(iter: I) -> Self {
        let mut bindings = Self::default();
        for item in iter {
            bindings.items[bindings.len as usize] = item;
            bindings.len += 1;
        }
        bindings
    }
}

/// A draw's descriptor sets (set 0, 1, ...): a small inline array, copied without allocating.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DescriptorSets {
    sets: [vk::DescriptorSet; MAX_SETS],
    len: u8,
}

impl Default for DescriptorSets {
    fn default() -> Self {
        Self {
            sets: [vk::DescriptorSet::null(); MAX_SETS],
            len: 0,
        }
    }
}

impl DescriptorSets {
    fn new(sets: &[vk::DescriptorSet]) -> Self {
        let mut all = Self::default();
        all.sets[..sets.len()].copy_from_slice(sets);
        all.len = sets.len() as u8;
        all
    }

    pub fn as_slice(&self) -> &[vk::DescriptorSet] {
        &self.sets[..self.len as usize]
    }
}

/// Descriptor sets for one swapchain image and one combination of textures.
struct CachedSets {
    sets: DescriptorSets,
    /// The uniform buffer the sets' uniform blocks point at (`FrameUniformBuffer::id`: handles
    /// may be reused for a new buffer).
    uniform_buffer_id: u64,
}

/// Number of descriptor set groups (all sets of the shader) each descriptor pool holds.
const SET_GROUPS_PER_POOL: u32 = 16;

/// The Vulkan pipeline of one `Shader`, with layouts and descriptor sets created from the
/// shader's reflected `ShaderLayout`.
///
/// Every uniform block is a `UNIFORM_BUFFER_DYNAMIC` descriptor: all blocks of a frame live in
/// one buffer, and each draw passes the offsets of its own blocks. Samplers are bound per
/// draw, so descriptor sets are cached for each swapchain image and combination of textures.
pub struct ShaderPipeline {
    pub layout_info: ShaderLayout,
    /// One per descriptor set the shader uses (`ShaderLayout::set_count`).
    pub set_layouts: Vec<vk::DescriptorSetLayout>,
    pub layout: vk::PipelineLayout,
    pub pipeline: vk::Pipeline,
    /// Stages that read the push constants (empty if the shader has none).
    pub push_constant_stages: vk::ShaderStageFlags,
    /// Pools the descriptor sets come from; a new one is added when the last is full.
    descriptor_pools: Vec<vk::DescriptorPool>,
    /// How many groups of sets (one set per layout) the last pool has given out; it holds
    /// `SET_GROUPS_PER_POOL`.
    groups_in_last_pool: u32,
    /// Descriptor sets (set 0, 1, ...) by (swapchain image, image view of each sampler).
    descriptor_sets: HashMap<(usize, SamplerBindings), CachedSets>,
}

impl ShaderPipeline {
    /// Creates the pipeline of `shader` for `key`. A `transparent` pipeline blends the shader's output
    /// over the framebuffer by its alpha (`src * a + dst * (1 - a)`) and tests depth without
    /// writing it, so transparent surfaces don't hide each other.
    pub unsafe fn create(
        device: &Device,
        target: &PipelineTarget,
        shader: &Shader,
        key: PipelineKey,
    ) -> Result<Self> {
        let shader_layout = shader.get_layout();
        let mut pipeline = Self {
            layout_info: shader_layout.clone(),
            set_layouts: Vec::new(),
            layout: vk::PipelineLayout::null(),
            pipeline: vk::Pipeline::null(),
            push_constant_stages: shader_layout
                .push_constants
                .as_ref()
                .map_or(vk::ShaderStageFlags::empty(), |p| stage_flags(p.stages)),
            descriptor_pools: Vec::new(),
            groups_in_last_pool: 0,
            descriptor_sets: HashMap::new(),
        };
        // On error, destroy whatever was created so far.
        match pipeline.create_objects(device, target, shader, key) {
            Ok(()) => Ok(pipeline),
            Err(e) => {
                pipeline.destroy(device);
                Err(e)
            }
        }
    }

    unsafe fn create_objects(
        &mut self,
        device: &Device,
        target: &PipelineTarget,
        shader: &Shader,
        key: PipelineKey,
    ) -> Result<()> {
        let shader_layout = shader.get_layout();
        anyhow::ensure!(
            shader_layout.set_count() as usize <= MAX_SETS
                && shader_layout.samplers.len() <= MAX_SAMPLERS,
            "the shader uses {} descriptor sets and {} samplers; at most {MAX_SETS} and {MAX_SAMPLERS} are supported",
            shader_layout.set_count(),
            shader_layout.samplers.len()
        );

        // Descriptor set layouts

        for set in 0..shader_layout.set_count() {
            let blocks = shader_layout
                .uniform_blocks
                .iter()
                .filter(|b| b.set == set)
                .map(|b| {
                    (
                        b.binding,
                        vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC,
                        b.stages,
                    )
                });
            let samplers = shader_layout
                .samplers
                .iter()
                .filter(|s| s.set == set)
                .map(|s| {
                    (
                        s.binding,
                        vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                        s.stages,
                    )
                });
            let instances = shader_layout
                .instances
                .iter()
                .filter(|i| i.set == set)
                .map(|i| {
                    (
                        i.binding,
                        vk::DescriptorType::STORAGE_BUFFER_DYNAMIC,
                        i.stages,
                    )
                });
            let bindings: Vec<_> = blocks
                .chain(samplers)
                .chain(instances)
                .map(|(binding, descriptor_type, stages)| {
                    vk::DescriptorSetLayoutBinding::builder()
                        .binding(binding)
                        .descriptor_type(descriptor_type)
                        .descriptor_count(1)
                        .stage_flags(stage_flags(stages))
                        .build()
                })
                .collect();
            let info = vk::DescriptorSetLayoutCreateInfo::builder().bindings(&bindings);
            self.set_layouts
                .push(device.create_descriptor_set_layout(&info, None)?);
        }

        // Pipeline layout

        let push_constant_ranges: Vec<_> = shader_layout
            .push_constants
            .iter()
            .map(|p| {
                vk::PushConstantRange::builder()
                    .stage_flags(stage_flags(p.stages))
                    .offset(0)
                    .size(p.size)
                    .build()
            })
            .collect();
        let layout_info = vk::PipelineLayoutCreateInfo::builder()
            .set_layouts(&self.set_layouts)
            .push_constant_ranges(&push_constant_ranges);
        self.layout = device.create_pipeline_layout(&layout_info, None)?;

        self.pipeline = create_graphics_pipeline(device, target, shader, self.layout, key)?;
        Ok(())
    }

    /// The descriptor sets (set 0, 1, ...) for a draw on swapchain image `image`: uniform
    /// blocks and the instance block point at `uniform_buffer` (draws add their dynamic
    /// offsets), sampler `i` at
    /// image view and sampler `textures[i]`. Sets are created on first use and reused
    /// afterwards. The image's previous frame must be finished, and the sets must be fetched
    /// before recording the frame.
    pub unsafe fn descriptor_sets(
        &mut self,
        device: &Device,
        image: usize,
        textures: &SamplerBindings,
        uniform_buffer: vk::Buffer,
        uniform_buffer_id: u64,
    ) -> Result<DescriptorSets> {
        if self.set_layouts.is_empty() {
            return Ok(DescriptorSets::default());
        }
        let key = (image, *textures);
        if let Some(cached) = self.descriptor_sets.get_mut(&key) {
            if cached.uniform_buffer_id != uniform_buffer_id {
                // The frame's uniform buffer was replaced (it grew).
                write_descriptor_sets(
                    device,
                    &self.layout_info,
                    cached.sets.as_slice(),
                    uniform_buffer,
                    None,
                );
                cached.uniform_buffer_id = uniform_buffer_id;
            }
            return Ok(cached.sets);
        }

        let sets = DescriptorSets::new(&self.allocate_sets(device)?);
        write_descriptor_sets(
            device,
            &self.layout_info,
            sets.as_slice(),
            uniform_buffer,
            Some(textures.as_slice()),
        );
        self.descriptor_sets.insert(
            key,
            CachedSets {
                sets,
                uniform_buffer_id,
            },
        );
        Ok(sets)
    }

    /// Allocates one descriptor set per set layout, adding a pool when the last one is full.
    ///
    /// Pools are never asked for more than they hold: without `VK_KHR_maintenance1` (Vulkan
    /// 1.0), allocating from a full pool is invalid rather than an error. Sets are never freed
    /// one by one, so counting what the last pool gave out is enough.
    unsafe fn allocate_sets(&mut self, device: &Device) -> Result<Vec<vk::DescriptorSet>> {
        if let Some(&pool) = self.descriptor_pools.last() {
            if self.groups_in_last_pool < SET_GROUPS_PER_POOL {
                let info = vk::DescriptorSetAllocateInfo::builder()
                    .descriptor_pool(pool)
                    .set_layouts(&self.set_layouts);
                let sets = device.allocate_descriptor_sets(&info)?;
                self.groups_in_last_pool += 1;
                return Ok(sets);
            }
        }

        let pool_sizes: Vec<_> = [
            (
                vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC,
                self.layout_info.uniform_blocks.len() as u32,
            ),
            (
                vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                self.layout_info.samplers.len() as u32,
            ),
            (
                vk::DescriptorType::STORAGE_BUFFER_DYNAMIC,
                self.layout_info.instances.is_some() as u32,
            ),
        ]
        .into_iter()
        .filter(|(_, count)| *count > 0)
        .map(|(type_, count)| {
            vk::DescriptorPoolSize::builder()
                .type_(type_)
                .descriptor_count(count * SET_GROUPS_PER_POOL)
                .build()
        })
        .collect();
        let info = vk::DescriptorPoolCreateInfo::builder()
            .pool_sizes(&pool_sizes)
            .max_sets(self.set_layouts.len() as u32 * SET_GROUPS_PER_POOL);
        let pool = device.create_descriptor_pool(&info, None)?;
        self.descriptor_pools.push(pool);
        self.groups_in_last_pool = 0;

        let info = vk::DescriptorSetAllocateInfo::builder()
            .descriptor_pool(pool)
            .set_layouts(&self.set_layouts);
        let sets = device.allocate_descriptor_sets(&info)?;
        self.groups_in_last_pool = 1;
        Ok(sets)
    }

    pub unsafe fn destroy(&self, device: &Device) {
        if self.pipeline != vk::Pipeline::null() {
            device.destroy_pipeline(self.pipeline, None);
        }
        self.descriptor_pools
            .iter()
            .for_each(|p| device.destroy_descriptor_pool(*p, None));
        if self.layout != vk::PipelineLayout::null() {
            device.destroy_pipeline_layout(self.layout, None);
        }
        self.set_layouts
            .iter()
            .for_each(|l| device.destroy_descriptor_set_layout(*l, None));
    }
}

/// Points the uniform blocks and the instance block of `sets` at `uniform_buffer` (the frame's
/// buffer holds both) and, when `textures` is given, sampler `i` at image view and sampler
/// `textures[i]`.
unsafe fn write_descriptor_sets(
    device: &Device,
    layout: &ShaderLayout,
    sets: &[vk::DescriptorSet],
    uniform_buffer: vk::Buffer,
    textures: Option<&[(vk::ImageView, vk::Sampler)]>,
) {
    let buffer_infos: Vec<_> = layout
        .uniform_blocks
        .iter()
        .map(|b| {
            [vk::DescriptorBufferInfo::builder()
                .buffer(uniform_buffer)
                .offset(0)
                .range(b.size as u64)
                .build()]
        })
        .collect();
    let mut writes: Vec<_> = layout
        .uniform_blocks
        .iter()
        .zip(&buffer_infos)
        .map(|(b, info)| {
            vk::WriteDescriptorSet::builder()
                .dst_set(sets[b.set as usize])
                .dst_binding(b.binding)
                .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC)
                .buffer_info(info)
                .build()
        })
        .collect();
    let instance_info = layout.instances.as_ref().map(|i| {
        [vk::DescriptorBufferInfo::builder()
            .buffer(uniform_buffer)
            .offset(0)
            .range(i.range())
            .build()]
    });
    if let (Some(instances), Some(info)) = (&layout.instances, &instance_info) {
        writes.push(
            vk::WriteDescriptorSet::builder()
                .dst_set(sets[instances.set as usize])
                .dst_binding(instances.binding)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER_DYNAMIC)
                .buffer_info(info)
                .build(),
        );
    }

    let image_infos: Vec<_> = textures
        .map(|textures| {
            textures
                .iter()
                .map(|&(view, sampler)| {
                    [vk::DescriptorImageInfo::builder()
                        .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                        .image_view(view)
                        .sampler(sampler)
                        .build()]
                })
                .collect()
        })
        .unwrap_or_default();
    writes.extend(layout.samplers.iter().zip(&image_infos).map(|(s, info)| {
        vk::WriteDescriptorSet::builder()
            .dst_set(sets[s.set as usize])
            .dst_binding(s.binding)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .image_info(info)
            .build()
    }));

    device.update_descriptor_sets(&writes, &[] as &[vk::CopyDescriptorSet]);
}

fn stage_flags(stages: ShaderStages) -> vk::ShaderStageFlags {
    let mut flags = vk::ShaderStageFlags::empty();
    if stages.vertex {
        flags |= vk::ShaderStageFlags::VERTEX;
    }
    if stages.fragment {
        flags |= vk::ShaderStageFlags::FRAGMENT;
    }
    flags
}

unsafe fn create_graphics_pipeline(
    device: &Device,
    target: &PipelineTarget,
    shader: &Shader,
    layout: vk::PipelineLayout,
    key: PipelineKey,
) -> Result<vk::Pipeline> {
    let PipelineKey { transparent, sky, .. } = key;

    // Stages

    let vert_shader_module = create_shader_module(device, shader.get_vertex())?;
    let frag_shader_module = match create_shader_module(device, shader.get_fragment()) {
        Ok(module) => module,
        Err(e) => {
            device.destroy_shader_module(vert_shader_module, None);
            return Err(e);
        }
    };

    let vert_stage = vk::PipelineShaderStageCreateInfo::builder()
        .stage(vk::ShaderStageFlags::VERTEX)
        .module(vert_shader_module)
        .name(b"main\0");

    let frag_stage = vk::PipelineShaderStageCreateInfo::builder()
        .stage(vk::ShaderStageFlags::FRAGMENT)
        .module(frag_shader_module)
        .name(b"main\0");

    // Vertex Input State

    let binding_descriptions = &[Vertex::binding_description()];
    let attribute_descriptions = Vertex::attribute_descriptions();
    let vertex_input_state = vk::PipelineVertexInputStateCreateInfo::builder()
        .vertex_binding_descriptions(binding_descriptions)
        .vertex_attribute_descriptions(&attribute_descriptions);

    // Input Assembly State

    let input_assembly_state = vk::PipelineInputAssemblyStateCreateInfo::builder()
        .topology(vk::PrimitiveTopology::TRIANGLE_LIST)
        .primitive_restart_enable(false);

    // Viewport State

    // Viewport and scissor are dynamic (set by `record_draws` for the target's size), so a
    // pipeline outlives a resize.
    let viewport_state = vk::PipelineViewportStateCreateInfo::builder()
        .viewport_count(1)
        .scissor_count(1);
    let dynamic_states = &[vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let dynamic_state =
        vk::PipelineDynamicStateCreateInfo::builder().dynamic_states(dynamic_states);

    // Rasterization State

    let rasterization_state = vk::PipelineRasterizationStateCreateInfo::builder()
        .depth_clamp_enable(false)
        .rasterizer_discard_enable(false)
        .polygon_mode(vk::PolygonMode::FILL)
        .line_width(1.0)
        // A sky is seen from inside its mesh, whichever way that faces.
        .cull_mode(if sky {
            vk::CullModeFlags::NONE
        } else {
            vk::CullModeFlags::BACK
        })
        .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
        .depth_bias_enable(false);

    // Multisample State

    let multisample_state = vk::PipelineMultisampleStateCreateInfo::builder()
        .sample_shading_enable(target.sample_shading)
        .min_sample_shading(0.2)
        .rasterization_samples(target.msaa_samples);

    // Depth Stencil State

    let depth_stencil_state = vk::PipelineDepthStencilStateCreateInfo::builder()
        .depth_test_enable(true)
        // Skies are all at the same depth (see `sky`), each drawn over the ones before.
        .depth_write_enable(!transparent && !sky)
        .depth_compare_op(if sky {
            vk::CompareOp::LESS_OR_EQUAL
        } else {
            vk::CompareOp::LESS
        })
        .depth_bounds_test_enable(false)
        .stencil_test_enable(false);

    // Color Blend State

    let attachment = vk::PipelineColorBlendAttachmentState::builder()
        .color_write_mask(vk::ColorComponentFlags::all())
        .blend_enable(transparent)
        .src_color_blend_factor(vk::BlendFactor::SRC_ALPHA)
        .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
        .color_blend_op(vk::BlendOp::ADD)
        .src_alpha_blend_factor(vk::BlendFactor::ONE)
        .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
        .alpha_blend_op(vk::BlendOp::ADD);

    let attachments = &[attachment];
    let color_blend_state = vk::PipelineColorBlendStateCreateInfo::builder()
        .logic_op_enable(false)
        .logic_op(vk::LogicOp::COPY)
        .attachments(attachments)
        .blend_constants([0.0, 0.0, 0.0, 0.0]);

    // Create

    let stages = &[vert_stage, frag_stage];
    let info = vk::GraphicsPipelineCreateInfo::builder()
        .stages(stages)
        .vertex_input_state(&vertex_input_state)
        .input_assembly_state(&input_assembly_state)
        .viewport_state(&viewport_state)
        .rasterization_state(&rasterization_state)
        .multisample_state(&multisample_state)
        .depth_stencil_state(&depth_stencil_state)
        .color_blend_state(&color_blend_state)
        .dynamic_state(&dynamic_state)
        .layout(layout)
        .render_pass(target.render_pass)
        .subpass(0);

    let result = device.create_graphics_pipelines(target.cache, &[info], None);

    // Cleanup

    device.destroy_shader_module(vert_shader_module, None);
    device.destroy_shader_module(frag_shader_module, None);

    Ok(result?.0[0])
}

unsafe fn create_shader_module(device: &Device, bytecode: &[u8]) -> Result<vk::ShaderModule> {
    let bytecode = Bytecode::new(bytecode).unwrap();

    let info = vk::ShaderModuleCreateInfo::builder()
        .code_size(bytecode.code_size())
        .code(bytecode.code());

    Ok(device.create_shader_module(&info, None)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use vulkanalia::vk::Handle;

    fn binding(k: u64) -> (vk::ImageView, vk::Sampler) {
        (vk::ImageView::from_raw(k), vk::Sampler::from_raw(100 + k))
    }

    #[test]
    fn sampler_bindings_keep_their_items_and_key_by_them() {
        let a: SamplerBindings = [binding(1), binding(2)].into_iter().collect();
        assert_eq!(a.as_slice(), [binding(1), binding(2)]);
        let b: SamplerBindings = [binding(1), binding(2)].into_iter().collect();
        let c: SamplerBindings = [binding(1)].into_iter().collect();
        assert_eq!(a, b);
        assert_ne!(a, c);
        let keys: HashSet<_> = [(0, a), (0, b), (0, c), (1, a)].into_iter().collect();
        assert_eq!(keys.len(), 3);
        assert!(SamplerBindings::default().as_slice().is_empty());
    }

    #[test]
    fn descriptor_sets_hold_up_to_four() {
        let sets = [1, 2, 3].map(vk::DescriptorSet::from_raw);
        assert_eq!(DescriptorSets::new(&sets).as_slice(), sets);
        assert!(DescriptorSets::default().as_slice().is_empty());
        let all = [1, 2, 3, 4].map(vk::DescriptorSet::from_raw);
        assert_eq!(DescriptorSets::new(&all).as_slice(), all);
    }
}
