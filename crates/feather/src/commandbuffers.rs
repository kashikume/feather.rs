use std::ops::Range;

use anyhow::Result;
use vulkanalia::prelude::v1_0::*;

use super::appdata::AppData;
use super::clip::PixelRect;
use super::featherapp::BindCounts;
use super::pipeline::{DescriptorSets, PipelineKey, SamplerBindings};
use super::scenetexture::{record_texture_pass, TexturePass};
use super::shaderlayout::MAX_INSTANCES_PER_DRAW;
use super::shadowpass::{record_shadow_pass, ShadowPass};

//================================================
// Command Buffers
//================================================

/// One draw call with the Vulkan objects it uses.
pub struct GpuDraw {
    /// `Scene::get_id` of the draw's scene, whose GPU state has the pipeline.
    pub scene: u64,
    /// The pipeline (shader and transparency); it provides the descriptor sets.
    pub pipeline_key: PipelineKey,
    /// Whether to clear the depth buffer before this draw, so it and the draws after it are
    /// drawn over everything before (the first draw of every scene but the first).
    pub clear_depth: bool,
    /// Image view and sampler bound to each sampler of the shader.
    pub textures: SamplerBindings,
    pub pipeline: vk::Pipeline,
    pub pipeline_layout: vk::PipelineLayout,
    /// The pipeline's descriptor sets for this draw (set 0, 1, ...); filled in once the
    /// frame's uniform buffer is ready.
    pub descriptor_sets: DescriptorSets,
    /// Offsets of the draw's uniform blocks in the frame's uniform buffer.
    pub dynamic_offsets: Vec<u32>,
    pub push_constants: Vec<u8>,
    pub push_constant_stages: vk::ShaderStageFlags,
    pub vertex_buffer: vk::Buffer,
    pub index_buffer: vk::Buffer,
    pub first_index: u32,
    pub index_count: u32,
    pub vertex_offset: i32,
    /// The pixels drawn in, when a clip leaves only a part of the target (see `clip`).
    pub scissor: Option<PixelRect>,
    /// How many nodes the draw draws: more than 1 for an instanced shader's nodes drawn
    /// together, each with its entry in the instance data.
    pub instance_count: u32,
}

impl GpuDraw {
    /// The triangles drawn, of all its instances.
    pub fn triangles(&self) -> usize {
        self.index_count as usize / 3 * self.instance_count as usize
    }

    /// Whether `next` draws the same as this draw but for its instance data, so that it can
    /// be drawn as another instance of it: the same scene, pipeline, textures, uniform blocks
    /// (offsets, so the same bytes), push constants, mesh and scissor, and room for one more
    /// instance.
    /// Only the instance data's offset may differ: it isn't placed yet.
    pub fn takes_instance_of(&self, next: &GpuDraw, offset_index: usize) -> bool {
        let other_offsets = |d: &GpuDraw| {
            d.dynamic_offsets
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != offset_index)
                .map(|(_, o)| *o)
                .collect::<Vec<_>>()
        };
        self.instance_count < MAX_INSTANCES_PER_DRAW
            && self.scene == next.scene
            && self.pipeline_key == next.pipeline_key
            && !next.clear_depth
            && self.textures == next.textures
            && self.vertex_buffer == next.vertex_buffer
            && self.index_buffer == next.index_buffer
            && self.first_index == next.first_index
            && self.index_count == next.index_count
            && self.vertex_offset == next.vertex_offset
            && self.scissor == next.scissor
            && self.push_constants == next.push_constants
            && other_offsets(self) == other_offsets(next)
    }

    /// Whether `next` would be another instance of this draw if not for its uniform blocks or
    /// push constants: values outside the instance struct that differ between the nodes.
    pub fn differs_only_in_uniforms(&self, next: &GpuDraw) -> bool {
        self.instance_count < MAX_INSTANCES_PER_DRAW
            && self.scene == next.scene
            && self.pipeline_key == next.pipeline_key
            && self.textures == next.textures
            && self.vertex_buffer == next.vertex_buffer
            && self.index_buffer == next.index_buffer
            && self.first_index == next.first_index
            && self.index_count == next.index_count
            && self.vertex_offset == next.vertex_offset
            && self.scissor == next.scissor
    }
}

/// Has the depth of the whole target cleared before `scene_draws`, the draws of a scene drawn
/// over others. What clips leave out isn't among them, so the first one there is does it; a scene
/// with none needs nothing cleared.
pub fn clear_depth_first(scene_draws: &mut [GpuDraw]) {
    if let Some(draw) = scene_draws.first_mut() {
        draw.clear_depth = true;
    }
}

/// Allocates one command buffer per framebuffer. They are recorded every frame by
/// `record_command_buffer`.
pub unsafe fn create_command_buffers(device: &Device, data: &mut AppData) -> Result<()> {
    if !data.command_buffers.is_empty() {
        device.free_command_buffers(data.command_pool, &data.command_buffers);
        data.command_buffers.clear();
    }

    let allocate_info = vk::CommandBufferAllocateInfo::builder()
        .command_pool(data.command_pool)
        .level(vk::CommandBufferLevel::PRIMARY)
        .command_buffer_count(data.framebuffers.len() as u32);

    data.command_buffers = device.allocate_command_buffers(&allocate_info)?;

    Ok(())
}

/// Records the command buffer of swapchain image `image_index`: the scenes' shadow passes,
/// the texture scenes' passes (each with its range of `draws`), then the main pass, which
/// clears the image and issues `draws[window_draws]` (best sorted by pipeline). The command
/// buffer must not be in use by the GPU.
pub unsafe fn record_command_buffer(
    device: &Device,
    data: &AppData,
    image_index: usize,
    shadow_passes: &[ShadowPass],
    texture_passes: &[TexturePass],
    draws: &[GpuDraw],
    window_draws: Range<usize>,
) -> Result<BindCounts> {
    let command_buffer = data.command_buffers[image_index];
    let mut binds = BindCounts::default();

    device.reset_command_buffer(command_buffer, vk::CommandBufferResetFlags::empty())?;

    let info =
        vk::CommandBufferBeginInfo::builder().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);

    device.begin_command_buffer(command_buffer, &info)?;

    let timer = data.gpu_timer.as_ref();
    if let Some(timer) = timer {
        timer.begin(device, command_buffer, image_index);
    }
    if let Some(renderer) = &data.shadow_renderer {
        for pass in shadow_passes {
            record_shadow_pass(device, command_buffer, renderer, pass);
        }
    }
    if let Some(timer) = timer {
        timer.after_shadows(device, command_buffer, image_index);
    }
    for pass in texture_passes {
        binds += record_texture_pass(device, command_buffer, pass, draws);
    }
    if let Some(timer) = timer {
        timer.after_textures(device, command_buffer, image_index);
    }

    let render_area = vk::Rect2D::builder()
        .offset(vk::Offset2D::default())
        .extent(data.swapchain.swapchain_extent);

    let color_clear_value = vk::ClearValue {
        color: vk::ClearColorValue {
            float32: [0.0, 0.0, 0.0, 1.0],
        },
    };

    let depth_clear_value = vk::ClearValue {
        depth_stencil: vk::ClearDepthStencilValue {
            depth: 1.0,
            stencil: 0,
        },
    };

    let clear_values = &[color_clear_value, depth_clear_value];
    let info = vk::RenderPassBeginInfo::builder()
        .render_pass(data.render_pass)
        .framebuffer(data.framebuffers[image_index])
        .render_area(render_area)
        .clear_values(clear_values);

    device.cmd_begin_render_pass(command_buffer, &info, vk::SubpassContents::INLINE);

    binds += record_draws(device, command_buffer, &draws[window_draws], *render_area);

    device.cmd_end_render_pass(command_buffer);
    if let Some(timer) = timer {
        timer.after_main(device, command_buffer, image_index);
    }
    device.end_command_buffer(command_buffer)?;

    Ok(binds)
}

/// Records `draws` inside a begun render pass covering `render_area`, binding pipelines,
/// descriptor sets (with their dynamic offsets) and buffers only when they change. Gives what
/// it bound.
pub unsafe fn record_draws(
    device: &Device,
    command_buffer: vk::CommandBuffer,
    draws: &[GpuDraw],
    render_area: vk::Rect2D,
) -> BindCounts {
    let mut binds = BindCounts::default();
    let mut bound_sets = None;
    // The layout, sets and dynamic offsets last bound: a draw sharing all of them (shared
    // uniform blocks, push constants for the rest) doesn't bind them again.
    let mut bound_binding: Option<(vk::PipelineLayout, DescriptorSets, &[u32])> = None;
    let depth_clear_value = vk::ClearValue {
        depth_stencil: vk::ClearDepthStencilValue {
            depth: 1.0,
            stencil: 0,
        },
    };
    let mut bound_pipeline = None;
    let mut bound_buffers = None;
    // Pipelines take the viewport and scissor from here (dynamic state).
    let viewport = vk::Viewport::builder()
        .x(0.0)
        .y(0.0)
        .width(render_area.extent.width as f32)
        .height(render_area.extent.height as f32)
        .min_depth(0.0)
        .max_depth(1.0)
        .build();
    device.cmd_set_viewport(command_buffer, 0, &[viewport]);
    device.cmd_set_scissor(command_buffer, 0, &[render_area]);
    let mut set_scissor = None;
    for draw in draws {
        if draw.clear_depth {
            // All of it: the scissor doesn't cut this.
            let attachment = vk::ClearAttachment::builder()
                .aspect_mask(vk::ImageAspectFlags::DEPTH)
                .clear_value(depth_clear_value)
                .build();
            let rect = vk::ClearRect::builder()
                .rect(render_area)
                .base_array_layer(0)
                .layer_count(1)
                .build();
            device.cmd_clear_attachments(command_buffer, &[attachment], &[rect]);
        }

        if set_scissor != draw.scissor {
            let area = draw.scissor.map_or(render_area, |s| {
                vk::Rect2D::builder()
                    .offset(vk::Offset2D {
                        x: s.left as i32,
                        y: s.top as i32,
                    })
                    .extent(vk::Extent2D {
                        width: (s.right - s.left) as u32,
                        height: (s.bottom - s.top) as u32,
                    })
                    .build()
            });
            device.cmd_set_scissor(command_buffer, 0, &[area]);
            set_scissor = draw.scissor;
        }

        if bound_pipeline != Some(draw.pipeline) {
            device.cmd_bind_pipeline(
                command_buffer,
                vk::PipelineBindPoint::GRAPHICS,
                draw.pipeline,
            );
            bound_pipeline = Some(draw.pipeline);
            binds.pipelines += 1;
        }

        if bound_sets != Some(draw.descriptor_sets) {
            bound_sets = Some(draw.descriptor_sets);
            binds.descriptor_sets += 1;
        }
        let binding = (
            draw.pipeline_layout,
            draw.descriptor_sets,
            draw.dynamic_offsets.as_slice(),
        );
        if !draw.descriptor_sets.as_slice().is_empty() && bound_binding != Some(binding) {
            bound_binding = Some(binding);
            binds.descriptor_set_calls += 1;
            device.cmd_bind_descriptor_sets(
                command_buffer,
                vk::PipelineBindPoint::GRAPHICS,
                draw.pipeline_layout,
                0,
                draw.descriptor_sets.as_slice(),
                &draw.dynamic_offsets,
            );
        }

        if !draw.push_constants.is_empty() {
            device.cmd_push_constants(
                command_buffer,
                draw.pipeline_layout,
                draw.push_constant_stages,
                0,
                &draw.push_constants,
            );
        }

        // Meshes sharing a mesh buffer don't need the buffers bound again.
        if bound_buffers != Some((draw.vertex_buffer, draw.index_buffer)) {
            device.cmd_bind_vertex_buffers(command_buffer, 0, &[draw.vertex_buffer], &[0]);
            device.cmd_bind_index_buffer(
                command_buffer,
                draw.index_buffer,
                0,
                vk::IndexType::UINT32,
            );
            bound_buffers = Some((draw.vertex_buffer, draw.index_buffer));
            binds.vertex_buffers += 1;
        }

        device.cmd_draw_indexed(
            command_buffer,
            draw.index_count,
            draw.instance_count,
            draw.first_index,
            draw.vertex_offset,
            0,
        );
    }
    binds
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::{PipelineKey, TargetKind};

    fn draw() -> GpuDraw {
        GpuDraw {
            scene: 1,
            pipeline_key: PipelineKey {
                shader: 2,
                transparent: false,
                sky: false,
                target: TargetKind::Window,
            },
            clear_depth: false,
            textures: SamplerBindings::default(),
            pipeline: vk::Pipeline::null(),
            pipeline_layout: vk::PipelineLayout::null(),
            descriptor_sets: DescriptorSets::default(),
            // Camera, the instances (not placed yet), Lighting.
            dynamic_offsets: vec![0, 0, 256],
            push_constants: Vec::new(),
            push_constant_stages: vk::ShaderStageFlags::empty(),
            vertex_buffer: vk::Buffer::null(),
            index_buffer: vk::Buffer::null(),
            first_index: 30,
            index_count: 36,
            vertex_offset: 0,
            scissor: None,
            instance_count: 1,
        }
    }

    fn clipped(left: u16) -> GpuDraw {
        GpuDraw {
            scissor: Some(PixelRect {
                left,
                top: 0,
                right: 50,
                bottom: 40,
            }),
            ..draw()
        }
    }

    #[test]
    fn a_scene_over_others_clears_the_depth_also_when_it_is_clipped() {
        // The first draw left, clipped or not, clears; the others don't.
        let mut draws = [clipped(10), clipped(20), draw()];
        clear_depth_first(&mut draws);
        assert_eq!(draws.map(|d| d.clear_depth), [true, false, false]);
        // Nothing left: nothing to clear for.
        clear_depth_first(&mut []);
    }

    #[test]
    fn triangles_of_all_instances_are_counted() {
        assert_eq!(draw().triangles(), 12);
        assert_eq!(
            GpuDraw {
                instance_count: 5,
                ..draw()
            }
            .triangles(),
            60
        );
    }

    #[test]
    fn draws_differing_only_in_instance_data_are_drawn_together() {
        let first = draw();
        assert!(first.takes_instance_of(&draw(), 1));
        // The instance offset doesn't matter.
        let placed = GpuDraw {
            dynamic_offsets: vec![0, 512, 256],
            ..draw()
        };
        assert!(placed.takes_instance_of(&draw(), 1));
        // Anything else does.
        let others = [
            GpuDraw { first_index: 66, ..draw() },
            GpuDraw { index_count: 6, ..draw() },
            GpuDraw { vertex_offset: 4, ..draw() },
            GpuDraw { scene: 2, ..draw() },
            GpuDraw {
                pipeline_key: PipelineKey { transparent: true, ..draw().pipeline_key },
                ..draw()
            },
            GpuDraw { clear_depth: true, ..draw() },
            GpuDraw { push_constants: vec![1, 2, 3, 4], ..draw() },
            GpuDraw { dynamic_offsets: vec![0, 0, 512], ..draw() },
            clipped(10),
            GpuDraw {
                pipeline_key: PipelineKey { sky: true, ..draw().pipeline_key },
                ..draw()
            },
        ];
        for other in &others {
            assert!(!first.takes_instance_of(other, 1));
        }
        // Only uniform blocks or push constants differing: a split worth telling about.
        assert!(first.differs_only_in_uniforms(&others[6]));
        assert!(first.differs_only_in_uniforms(&others[7]));
        assert!(!first.differs_only_in_uniforms(&others[0]));
        assert!(!first.differs_only_in_uniforms(&others[8]));
        // The same clip, wherever it comes from, doesn't matter; another one does.
        assert!(clipped(10).takes_instance_of(&clipped(10), 1));
        assert!(!clipped(10).takes_instance_of(&clipped(11), 1));
        assert!(!clipped(10).takes_instance_of(&draw(), 1));
        // At most MAX_INSTANCES_PER_DRAW instances.
        let full = GpuDraw {
            instance_count: MAX_INSTANCES_PER_DRAW,
            ..draw()
        };
        assert!(!full.takes_instance_of(&draw(), 1));
    }
}
