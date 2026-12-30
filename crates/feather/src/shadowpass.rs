//! The shadow pass on the GPU: drawing shadow casters from a scene's shadow light into its
//! shadow map, before the frame's main render pass. See `shadow` for how shaders use it.

use std::collections::HashMap;

use anyhow::{anyhow, Result};
use vulkanalia::bytecode::Bytecode;
use vulkanalia::prelude::v1_0::*;

use super::images::{create_image, create_image_view};
use super::math::Mat4;
use super::shaderlayout::MAX_INSTANCES_PER_DRAW;
use super::uniformdata::UniformArena;
use super::vertex::Vertex;

/// The shadow pass's vertex shader (`shaders/shadow.vert`).
const SHADOW_VERT: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/engine_shaders/shadow.vert.spv"));

/// Size of the shadow pass's push constants: the light's matrix.
const PUSH_CONSTANTS_SIZE: u32 = 64;

/// Bytes of one caster's model matrix in the frame's buffer.
const MODEL_SIZE: usize = 64;

/// Bytes the model matrices' descriptor covers from a draw's offset.
const MODELS_RANGE: usize = MODEL_SIZE * MAX_INSTANCES_PER_DRAW as usize;

/// Most swapchain images the shadow pass has descriptor sets for.
const MAX_FRAME_SETS: u32 = 16;

/// What every shadow pass uses: the depth format, the render pass, the depth-only pipeline and
/// the sampler shaders read shadow maps with. Independent of the swapchain.
pub struct ShadowRenderer {
    pub format: vk::Format,
    pub render_pass: vk::RenderPass,
    /// One storage buffer, dynamic: the casters' model matrices in the frame's buffer.
    set_layout: vk::DescriptorSetLayout,
    pub layout: vk::PipelineLayout,
    pub pipeline: vk::Pipeline,
    /// Nearest filtering, and a white border: places outside the map are lit.
    pub sampler: vk::Sampler,
    descriptor_pool: vk::DescriptorPool,
    /// The descriptor set of each swapchain image, and the id of the frame buffer it points
    /// at (`FrameUniformBuffer::id`).
    sets: HashMap<usize, (vk::DescriptorSet, u64)>,
}

impl ShadowRenderer {
    pub unsafe fn create(
        instance: &Instance,
        device: &Device,
        physical_device: vk::PhysicalDevice,
        cache: vk::PipelineCache,
    ) -> Result<Self> {
        let format = shadow_format(instance, physical_device)?;
        let mut renderer = Self {
            format,
            render_pass: vk::RenderPass::null(),
            set_layout: vk::DescriptorSetLayout::null(),
            layout: vk::PipelineLayout::null(),
            pipeline: vk::Pipeline::null(),
            sampler: vk::Sampler::null(),
            descriptor_pool: vk::DescriptorPool::null(),
            sets: HashMap::new(),
        };
        if let Err(e) = renderer.create_objects(device, cache) {
            renderer.destroy(device);
            return Err(e);
        }
        Ok(renderer)
    }

    unsafe fn create_objects(&mut self, device: &Device, cache: vk::PipelineCache) -> Result<()> {
        self.render_pass = create_shadow_render_pass(device, self.format)?;

        let ranges = &[vk::PushConstantRange::builder()
            .stage_flags(vk::ShaderStageFlags::VERTEX)
            .offset(0)
            .size(PUSH_CONSTANTS_SIZE)
            .build()];
        let bindings = &[vk::DescriptorSetLayoutBinding::builder()
            .binding(0)
            .descriptor_type(vk::DescriptorType::STORAGE_BUFFER_DYNAMIC)
            .descriptor_count(1)
            .stage_flags(vk::ShaderStageFlags::VERTEX)
            .build()];
        let info = vk::DescriptorSetLayoutCreateInfo::builder().bindings(bindings);
        self.set_layout = device.create_descriptor_set_layout(&info, None)?;
        let set_layouts = &[self.set_layout];
        let info = vk::PipelineLayoutCreateInfo::builder()
            .set_layouts(set_layouts)
            .push_constant_ranges(ranges);
        self.layout = device.create_pipeline_layout(&info, None)?;
        let sizes = &[vk::DescriptorPoolSize::builder()
            .type_(vk::DescriptorType::STORAGE_BUFFER_DYNAMIC)
            .descriptor_count(MAX_FRAME_SETS)
            .build()];
        let info = vk::DescriptorPoolCreateInfo::builder()
            .pool_sizes(sizes)
            .max_sets(MAX_FRAME_SETS);
        self.descriptor_pool = device.create_descriptor_pool(&info, None)?;
        self.pipeline = create_shadow_pipeline(device, self.render_pass, self.layout, cache)?;

        let info = vk::SamplerCreateInfo::builder()
            .mag_filter(vk::Filter::NEAREST)
            .min_filter(vk::Filter::NEAREST)
            .mipmap_mode(vk::SamplerMipmapMode::NEAREST)
            .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_BORDER)
            .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_BORDER)
            .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_BORDER)
            .border_color(vk::BorderColor::FLOAT_OPAQUE_WHITE)
            .compare_enable(false)
            .min_lod(0.0)
            .max_lod(0.0);
        self.sampler = device.create_sampler(&info, None)?;
        Ok(())
    }

    /// The descriptor set of swapchain image `image`, pointing at `buffer` (the frame's
    /// buffer, whose `id` tells it apart): created on first use, rewritten when the buffer was
    /// replaced. The image's previous frame must be finished.
    pub unsafe fn descriptor_set(
        &mut self,
        device: &Device,
        image: usize,
        buffer: vk::Buffer,
        id: u64,
    ) -> Result<vk::DescriptorSet> {
        let set = match self.sets.get(&image) {
            Some(&(set, written)) if written == id => return Ok(set),
            Some(&(set, _)) => set,
            None => {
                anyhow::ensure!(
                    self.sets.len() < MAX_FRAME_SETS as usize,
                    "the shadow pass supports at most {MAX_FRAME_SETS} swapchain images"
                );
                let layouts = &[self.set_layout];
                let info = vk::DescriptorSetAllocateInfo::builder()
                    .descriptor_pool(self.descriptor_pool)
                    .set_layouts(layouts);
                device.allocate_descriptor_sets(&info)?[0]
            }
        };
        let buffer_info = &[vk::DescriptorBufferInfo::builder()
            .buffer(buffer)
            .offset(0)
            .range(MODELS_RANGE as u64)
            .build()];
        let write = vk::WriteDescriptorSet::builder()
            .dst_set(set)
            .dst_binding(0)
            .descriptor_type(vk::DescriptorType::STORAGE_BUFFER_DYNAMIC)
            .buffer_info(buffer_info);
        device.update_descriptor_sets(&[write], &[] as &[vk::CopyDescriptorSet]);
        self.sets.insert(image, (set, id));
        Ok(set)
    }

    pub unsafe fn destroy(&self, device: &Device) {
        if self.descriptor_pool != vk::DescriptorPool::null() {
            device.destroy_descriptor_pool(self.descriptor_pool, None);
        }
        if self.set_layout != vk::DescriptorSetLayout::null() {
            device.destroy_descriptor_set_layout(self.set_layout, None);
        }
        if self.sampler != vk::Sampler::null() {
            device.destroy_sampler(self.sampler, None);
        }
        if self.pipeline != vk::Pipeline::null() {
            device.destroy_pipeline(self.pipeline, None);
        }
        if self.layout != vk::PipelineLayout::null() {
            device.destroy_pipeline_layout(self.layout, None);
        }
        if self.render_pass != vk::RenderPass::null() {
            device.destroy_render_pass(self.render_pass, None);
        }
    }
}

/// A depth format that can be rendered to and sampled.
unsafe fn shadow_format(
    instance: &Instance,
    physical_device: vk::PhysicalDevice,
) -> Result<vk::Format> {
    let features =
        vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT | vk::FormatFeatureFlags::SAMPLED_IMAGE;
    [vk::Format::D32_SFLOAT, vk::Format::D16_UNORM]
        .into_iter()
        .find(|&format| {
            instance
                .get_physical_device_format_properties(physical_device, format)
                .optimal_tiling_features
                .contains(features)
        })
        .ok_or_else(|| anyhow!("no depth format can be used for shadow maps"))
}

/// One depth attachment, cleared to 1 and left ready to be sampled by the main pass.
unsafe fn create_shadow_render_pass(device: &Device, format: vk::Format) -> Result<vk::RenderPass> {
    let attachment = vk::AttachmentDescription::builder()
        .format(format)
        .samples(vk::SampleCountFlags::_1)
        .load_op(vk::AttachmentLoadOp::CLEAR)
        .store_op(vk::AttachmentStoreOp::STORE)
        .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
        .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
        .initial_layout(vk::ImageLayout::UNDEFINED)
        .final_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
    let depth_ref = vk::AttachmentReference::builder()
        .attachment(0)
        .layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL);
    let subpass = vk::SubpassDescription::builder()
        .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
        .depth_stencil_attachment(&depth_ref);

    let dependencies = &[
        // Earlier frames' fragment shaders may still read the map: wait for them before writing.
        vk::SubpassDependency::builder()
            .src_subpass(vk::SUBPASS_EXTERNAL)
            .dst_subpass(0)
            .src_stage_mask(vk::PipelineStageFlags::FRAGMENT_SHADER)
            .src_access_mask(vk::AccessFlags::SHADER_READ)
            .dst_stage_mask(
                vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
                    | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
            )
            .dst_access_mask(vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE)
            .build(),
        // The main pass's fragment shaders read the map once it is written.
        vk::SubpassDependency::builder()
            .src_subpass(0)
            .dst_subpass(vk::SUBPASS_EXTERNAL)
            .src_stage_mask(vk::PipelineStageFlags::LATE_FRAGMENT_TESTS)
            .src_access_mask(vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE)
            .dst_stage_mask(vk::PipelineStageFlags::FRAGMENT_SHADER)
            .dst_access_mask(vk::AccessFlags::SHADER_READ)
            .build(),
    ];

    let attachments = &[attachment];
    let subpasses = &[subpass];
    let info = vk::RenderPassCreateInfo::builder()
        .attachments(attachments)
        .subpasses(subpasses)
        .dependencies(dependencies);
    Ok(device.create_render_pass(&info, None)?)
}

/// Depth only: positions from the vertex buffer, no fragment shader, both faces drawn (so
/// open meshes like planes cast shadows too), with a depth bias against shadow acne.
unsafe fn create_shadow_pipeline(
    device: &Device,
    render_pass: vk::RenderPass,
    layout: vk::PipelineLayout,
    cache: vk::PipelineCache,
) -> Result<vk::Pipeline> {
    let bytecode = Bytecode::new(SHADOW_VERT)?;
    let info = vk::ShaderModuleCreateInfo::builder()
        .code_size(bytecode.code_size())
        .code(bytecode.code());
    let module = device.create_shader_module(&info, None)?;

    let stages = &[vk::PipelineShaderStageCreateInfo::builder()
        .stage(vk::ShaderStageFlags::VERTEX)
        .module(module)
        .name(b"main\0")
        .build()];
    let bindings = &[Vertex::binding_description()];
    let attributes = &[Vertex::attribute_descriptions()[0]];
    let vertex_input_state = vk::PipelineVertexInputStateCreateInfo::builder()
        .vertex_binding_descriptions(bindings)
        .vertex_attribute_descriptions(attributes);
    let input_assembly_state = vk::PipelineInputAssemblyStateCreateInfo::builder()
        .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
    // The map's size varies: viewport and scissor are set when recording.
    let viewport_state = vk::PipelineViewportStateCreateInfo::builder()
        .viewport_count(1)
        .scissor_count(1);
    let rasterization_state = vk::PipelineRasterizationStateCreateInfo::builder()
        .polygon_mode(vk::PolygonMode::FILL)
        .line_width(1.0)
        .cull_mode(vk::CullModeFlags::NONE)
        .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
        .depth_bias_enable(true)
        .depth_bias_constant_factor(1.5)
        .depth_bias_slope_factor(2.0);
    let multisample_state = vk::PipelineMultisampleStateCreateInfo::builder()
        .rasterization_samples(vk::SampleCountFlags::_1);
    let depth_stencil_state = vk::PipelineDepthStencilStateCreateInfo::builder()
        .depth_test_enable(true)
        .depth_write_enable(true)
        .depth_compare_op(vk::CompareOp::LESS);
    let dynamic_states = &[vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
    let dynamic_state =
        vk::PipelineDynamicStateCreateInfo::builder().dynamic_states(dynamic_states);

    let info = vk::GraphicsPipelineCreateInfo::builder()
        .stages(stages)
        .vertex_input_state(&vertex_input_state)
        .input_assembly_state(&input_assembly_state)
        .viewport_state(&viewport_state)
        .rasterization_state(&rasterization_state)
        .multisample_state(&multisample_state)
        .depth_stencil_state(&depth_stencil_state)
        .dynamic_state(&dynamic_state)
        .layout(layout)
        .render_pass(render_pass)
        .subpass(0);
    let result = device.create_graphics_pipelines(cache, &[info], None);
    device.destroy_shader_module(module, None);
    Ok(result?.0[0])
}

/// A scene's shadow map: a square depth image with its framebuffer.
pub struct ShadowMap {
    pub size: u32,
    image: vk::Image,
    memory: vk::DeviceMemory,
    pub view: vk::ImageView,
    pub framebuffer: vk::Framebuffer,
}

impl ShadowMap {
    pub unsafe fn create(
        instance: &Instance,
        device: &Device,
        physical_device: vk::PhysicalDevice,
        renderer: &ShadowRenderer,
        size: u32,
    ) -> Result<Self> {
        let (image, memory) = create_image(
            instance,
            device,
            physical_device,
            size,
            size,
            1,
            vk::SampleCountFlags::_1,
            renderer.format,
            vk::ImageTiling::OPTIMAL,
            vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT | vk::ImageUsageFlags::SAMPLED,
            vk::MemoryPropertyFlags::DEVICE_LOCAL,
        )?;
        let mut map = Self {
            size,
            image,
            memory,
            view: vk::ImageView::null(),
            framebuffer: vk::Framebuffer::null(),
        };
        let result = (|| -> Result<()> {
            map.view = create_image_view(
                device,
                image,
                renderer.format,
                vk::ImageAspectFlags::DEPTH,
                1,
            )?;
            let attachments = &[map.view];
            let info = vk::FramebufferCreateInfo::builder()
                .render_pass(renderer.render_pass)
                .attachments(attachments)
                .width(size)
                .height(size)
                .layers(1);
            map.framebuffer = device.create_framebuffer(&info, None)?;
            Ok(())
        })();
        if let Err(e) = result {
            map.destroy(device);
            return Err(e);
        }
        Ok(map)
    }

    /// The GPU must not be using it.
    pub unsafe fn destroy(&self, device: &Device) {
        if self.framebuffer != vk::Framebuffer::null() {
            device.destroy_framebuffer(self.framebuffer, None);
        }
        if self.view != vk::ImageView::null() {
            device.destroy_image_view(self.view, None);
        }
        device.destroy_image(self.image, None);
        device.free_memory(self.memory, None);
    }
}

/// One shadow caster: its model matrix and its mesh range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowCaster {
    pub model: Mat4,
    pub mesh: ShadowMesh,
}

/// What a shadow draw draws: casters with the same one are drawn together.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ShadowMesh {
    pub vertex_buffer: vk::Buffer,
    pub index_buffer: vk::Buffer,
    pub first_index: u32,
    pub index_count: u32,
    pub vertex_offset: i32,
}

/// One draw call of the shadow pass: `instance_count` casters with the same mesh, whose model
/// matrices start at `models_offset` in the frame's buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShadowDraw {
    pub mesh: ShadowMesh,
    pub models_offset: u32,
    pub instance_count: u32,
}

impl ShadowDraw {
    /// The triangles drawn, of all its instances.
    pub fn triangles(&self) -> usize {
        self.mesh.index_count as usize / 3 * self.instance_count as usize
    }
}

/// The shadow pass of one scene.
pub struct ShadowPass {
    pub framebuffer: vk::Framebuffer,
    pub size: u32,
    pub light: Mat4,
    pub draws: Vec<ShadowDraw>,
    /// Points at the frame's buffer; filled in once it is ready.
    pub descriptor_set: vk::DescriptorSet,
}

/// Turns `casters` into the shadow pass's draws, writing their model matrices into `arena`.
/// With `instancing`, casters with the same mesh are drawn together (in any order: the pass
/// only writes depth), up to `MAX_INSTANCES_PER_DRAW` a draw; without it, one draw a caster.
pub fn shadow_draws(
    mut casters: Vec<ShadowCaster>,
    instancing: bool,
    arena: &mut UniformArena,
) -> Vec<ShadowDraw> {
    if instancing {
        casters.sort_unstable_by_key(|c| {
            let m = &c.mesh;
            (
                m.vertex_buffer.as_raw(),
                m.index_buffer.as_raw(),
                m.first_index,
                m.index_count,
                m.vertex_offset,
            )
        });
    }
    let mut draws = Vec::new();
    let mut start = 0;
    while start < casters.len() {
        let mesh = casters[start].mesh;
        let mut end = start + 1;
        while instancing
            && end < casters.len()
            && casters[end].mesh == mesh
            && end - start < MAX_INSTANCES_PER_DRAW as usize
        {
            end += 1;
        }
        let size = (end - start) * MODEL_SIZE;
        let offset = arena.alloc_instances(size, MODELS_RANGE);
        let bytes = arena.bytes_mut(offset, size);
        for (chunk, caster) in bytes.chunks_exact_mut(MODEL_SIZE).zip(&casters[start..end]) {
            write_matrix(chunk, &caster.model);
        }
        draws.push(ShadowDraw {
            mesh,
            models_offset: offset as u32,
            instance_count: (end - start) as u32,
        });
        start = end;
    }
    draws
}

/// Records `pass` into `command_buffer`, outside any render pass.
pub unsafe fn record_shadow_pass(
    device: &Device,
    command_buffer: vk::CommandBuffer,
    renderer: &ShadowRenderer,
    pass: &ShadowPass,
) {
    let extent = vk::Extent2D {
        width: pass.size,
        height: pass.size,
    };
    let render_area = vk::Rect2D::builder()
        .offset(vk::Offset2D::default())
        .extent(extent)
        .build();
    let clear_values = &[vk::ClearValue {
        depth_stencil: vk::ClearDepthStencilValue {
            depth: 1.0,
            stencil: 0,
        },
    }];
    let info = vk::RenderPassBeginInfo::builder()
        .render_pass(renderer.render_pass)
        .framebuffer(pass.framebuffer)
        .render_area(render_area)
        .clear_values(clear_values);
    device.cmd_begin_render_pass(command_buffer, &info, vk::SubpassContents::INLINE);
    device.cmd_bind_pipeline(
        command_buffer,
        vk::PipelineBindPoint::GRAPHICS,
        renderer.pipeline,
    );
    let viewport = vk::Viewport::builder()
        .width(pass.size as f32)
        .height(pass.size as f32)
        .min_depth(0.0)
        .max_depth(1.0)
        .build();
    device.cmd_set_viewport(command_buffer, 0, &[viewport]);
    device.cmd_set_scissor(command_buffer, 0, &[render_area]);

    let mut push_constants = [0u8; PUSH_CONSTANTS_SIZE as usize];
    write_matrix(&mut push_constants, &pass.light);
    device.cmd_push_constants(
        command_buffer,
        renderer.layout,
        vk::ShaderStageFlags::VERTEX,
        0,
        &push_constants,
    );
    let mut bound_buffers = None;
    for draw in &pass.draws {
        device.cmd_bind_descriptor_sets(
            command_buffer,
            vk::PipelineBindPoint::GRAPHICS,
            renderer.layout,
            0,
            &[pass.descriptor_set],
            &[draw.models_offset],
        );
        let mesh = &draw.mesh;
        if bound_buffers != Some((mesh.vertex_buffer, mesh.index_buffer)) {
            device.cmd_bind_vertex_buffers(command_buffer, 0, &[mesh.vertex_buffer], &[0]);
            device.cmd_bind_index_buffer(
                command_buffer,
                mesh.index_buffer,
                0,
                vk::IndexType::UINT32,
            );
            bound_buffers = Some((mesh.vertex_buffer, mesh.index_buffer));
        }
        device.cmd_draw_indexed(
            command_buffer,
            mesh.index_count,
            draw.instance_count,
            mesh.first_index,
            mesh.vertex_offset,
            0,
        );
    }
    device.cmd_end_render_pass(command_buffer);
}

/// Writes `matrix` column by column as 16 floats.
fn write_matrix(bytes: &mut [u8], matrix: &Mat4) {
    let values: &[f32; 16] = matrix.as_ref();
    for (chunk, value) in bytes.chunks_exact_mut(4).zip(values) {
        chunk.copy_from_slice(&value.to_ne_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cgmath::SquareMatrix;

    #[test]
    fn the_shadow_shader_is_valid_spirv() {
        assert!(Bytecode::new(SHADOW_VERT).is_ok());
    }

    fn caster(x: f32, first_index: u32) -> ShadowCaster {
        ShadowCaster {
            model: Mat4::from_translation(crate::math::Vec3::new(x, 0.0, 0.0)),
            mesh: ShadowMesh {
                vertex_buffer: vk::Buffer::null(),
                index_buffer: vk::Buffer::null(),
                first_index,
                index_count: 6,
                vertex_offset: 0,
            },
        }
    }

    fn model_x(arena: &UniformArena, offset: usize) -> f32 {
        // The translation's x is the 13th float of the matrix.
        let at = offset + 12 * 4;
        f32::from_ne_bytes(arena.bytes()[at..at + 4].try_into().unwrap())
    }

    #[test]
    fn casters_with_the_same_mesh_are_drawn_together() {
        let casters = vec![caster(1.0, 0), caster(2.0, 6), caster(3.0, 0), caster(4.0, 0)];
        let mut arena = UniformArena::new(256);
        let draws = shadow_draws(casters.clone(), true, &mut arena);
        assert_eq!(draws.len(), 2);
        assert_eq!(
            draws.iter().map(|d| (d.mesh.first_index, d.instance_count)).collect::<Vec<_>>(),
            [(0, 3), (6, 1)]
        );
        assert_eq!(
            draws.iter().map(|d| d.triangles()).collect::<Vec<_>>(),
            [6, 2]
        );
        // Each draw's model matrices one after the other, at aligned offsets.
        assert_eq!(draws[0].models_offset, 0);
        assert_eq!(draws[1].models_offset, 256);
        let mut first: Vec<f32> = (0..3).map(|i| model_x(&arena, i * 64)).collect();
        first.sort_by(f32::total_cmp);
        assert_eq!(first, [1.0, 3.0, 4.0]);
        assert_eq!(model_x(&arena, 256), 2.0);
        assert_eq!(arena.required_size(), 256 + MODELS_RANGE);

        // Without instancing: one draw a caster, in their order.
        let mut arena = UniformArena::new(256);
        let draws = shadow_draws(casters, false, &mut arena);
        assert_eq!(draws.len(), 4);
        assert!(draws.iter().all(|d| d.instance_count == 1));
        let xs: Vec<f32> = draws
            .iter()
            .map(|d| model_x(&arena, d.models_offset as usize))
            .collect();
        assert_eq!(xs, [1.0, 2.0, 3.0, 4.0]);
    }

    #[test]
    fn a_draw_takes_at_most_max_instances() {
        let n = MAX_INSTANCES_PER_DRAW as usize + 5;
        let casters = (0..n).map(|i| caster(i as f32, 0)).collect();
        let mut arena = UniformArena::new(64);
        let draws = shadow_draws(casters, true, &mut arena);
        assert_eq!(
            draws.iter().map(|d| d.instance_count).collect::<Vec<_>>(),
            [MAX_INSTANCES_PER_DRAW, 5]
        );
    }

    #[test]
    fn matrices_are_written_column_by_column() {
        let mut bytes = [0u8; 64];
        let m = Mat4::from_translation(crate::math::Vec3::new(1.0, 2.0, 3.0));
        write_matrix(&mut bytes, &m);
        let float = |bytes: &[u8], i: usize| {
            f32::from_ne_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap())
        };
        let floats = [0, 12, 13, 14].map(|i| float(&bytes, i));
        assert_eq!(floats, [1.0, 1.0, 2.0, 3.0]);
        write_matrix(&mut bytes, &Mat4::identity());
        assert_eq!(float(&bytes, 12), 0.0);
    }
}
