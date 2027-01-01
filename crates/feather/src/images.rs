use anyhow::{anyhow, Result};
use log::*;
use vulkanalia::prelude::v1_0::*;

use super::other::{
    begin_single_time_commands, end_single_time_commands, get_memory_type_index_preferring,
};

//================================================
// Shared (Images)
//================================================

/// How many layers an image has, and how shaders see them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageLayers {
    /// One: a `sampler2D`.
    One,
    /// The six faces of a cube map, in Vulkan's order (+X, -X, +Y, -Y, +Z, -Z): a `samplerCube`.
    Cube,
}

impl ImageLayers {
    pub fn count(self) -> u32 {
        match self {
            ImageLayers::One => 1,
            ImageLayers::Cube => 6,
        }
    }
}

/// An image with one layer (see `create_layered_image`).
pub unsafe fn create_image(
    instance: &Instance,
    device: &Device,
    physical_device: vk::PhysicalDevice,
    width: u32,
    height: u32,
    mip_levels: u32,
    samples: vk::SampleCountFlags,
    format: vk::Format,
    tiling: vk::ImageTiling,
    usage: vk::ImageUsageFlags,
    properties: vk::MemoryPropertyFlags,
) -> Result<(vk::Image, vk::DeviceMemory)> {
    create_layered_image(
        instance,
        device,
        physical_device,
        width,
        height,
        ImageLayers::One,
        mip_levels,
        samples,
        format,
        tiling,
        usage,
        properties,
    )
}

pub unsafe fn create_layered_image(
    instance: &Instance,
    device: &Device,
    physical_device: vk::PhysicalDevice,
    width: u32,
    height: u32,
    layers: ImageLayers,
    mip_levels: u32,
    samples: vk::SampleCountFlags,
    format: vk::Format,
    tiling: vk::ImageTiling,
    usage: vk::ImageUsageFlags,
    properties: vk::MemoryPropertyFlags,
) -> Result<(vk::Image, vk::DeviceMemory)> {
    // Image

    let info = vk::ImageCreateInfo::builder()
        .flags(match layers {
            ImageLayers::One => vk::ImageCreateFlags::empty(),
            ImageLayers::Cube => vk::ImageCreateFlags::CUBE_COMPATIBLE,
        })
        .image_type(vk::ImageType::_2D)
        .extent(vk::Extent3D {
            width,
            height,
            depth: 1,
        })
        .mip_levels(mip_levels)
        .array_layers(layers.count())
        .format(format)
        .tiling(tiling)
        .initial_layout(vk::ImageLayout::UNDEFINED)
        .usage(usage)
        .sharing_mode(vk::SharingMode::EXCLUSIVE)
        .samples(samples);

    let image = device.create_image(&info, None)?;

    // Memory

    let requirements = device.get_image_memory_requirements(image);

    // Transient attachments (MSAA color, depth) live only in tile memory on tile-based GPUs:
    // lazily allocated memory, when the device has it, is only committed if ever needed.
    let preferred = if usage.contains(vk::ImageUsageFlags::TRANSIENT_ATTACHMENT) {
        properties | vk::MemoryPropertyFlags::LAZILY_ALLOCATED
    } else {
        properties
    };
    let memory_type_index = get_memory_type_index_preferring(
        instance,
        &physical_device,
        preferred,
        properties,
        requirements,
    )?;
    if preferred != properties {
        let memory = instance.get_physical_device_memory_properties(physical_device);
        let lazy = memory.memory_types[memory_type_index as usize]
            .property_flags
            .contains(vk::MemoryPropertyFlags::LAZILY_ALLOCATED);
        info!(
            "Transient {}x{} image ({:?}, {:?}): {} memory, {} bytes.",
            width,
            height,
            format,
            samples,
            if lazy {
                "lazily allocated"
            } else {
                "device-local"
            },
            requirements.size
        );
    }

    let info = vk::MemoryAllocateInfo::builder()
        .allocation_size(requirements.size)
        .memory_type_index(memory_type_index);

    let image_memory = device.allocate_memory(&info, None)?;

    device.bind_image_memory(image, image_memory, 0)?;

    Ok((image, image_memory))
}

/// A view of an image with one layer (see `create_layered_image_view`).
pub unsafe fn create_image_view(
    device: &Device,
    image: vk::Image,
    format: vk::Format,
    aspects: vk::ImageAspectFlags,
    mip_levels: u32,
) -> Result<vk::ImageView> {
    create_layered_image_view(device, image, ImageLayers::One, format, aspects, mip_levels)
}

pub unsafe fn create_layered_image_view(
    device: &Device,
    image: vk::Image,
    layers: ImageLayers,
    format: vk::Format,
    aspects: vk::ImageAspectFlags,
    mip_levels: u32,
) -> Result<vk::ImageView> {
    let subresource_range = vk::ImageSubresourceRange::builder()
        .aspect_mask(aspects)
        .base_mip_level(0)
        .level_count(mip_levels)
        .base_array_layer(0)
        .layer_count(layers.count());

    let info = vk::ImageViewCreateInfo::builder()
        .image(image)
        .view_type(match layers {
            ImageLayers::One => vk::ImageViewType::_2D,
            ImageLayers::Cube => vk::ImageViewType::CUBE,
        })
        .format(format)
        .subresource_range(subresource_range);

    Ok(device.create_image_view(&info, None)?)
}

pub unsafe fn transition_image_layout(
    device: &Device,
    command_pool: vk::CommandPool,
    queue: vk::Queue,
    image: vk::Image,
    layers: ImageLayers,
    _format: vk::Format,
    old_layout: vk::ImageLayout,
    new_layout: vk::ImageLayout,
    mip_levels: u32,
) -> Result<()> {
    let (src_access_mask, dst_access_mask, src_stage_mask, dst_stage_mask) =
        match (old_layout, new_layout) {
            (vk::ImageLayout::UNDEFINED, vk::ImageLayout::TRANSFER_DST_OPTIMAL) => (
                vk::AccessFlags::empty(),
                vk::AccessFlags::TRANSFER_WRITE,
                vk::PipelineStageFlags::TOP_OF_PIPE,
                vk::PipelineStageFlags::TRANSFER,
            ),
            (vk::ImageLayout::TRANSFER_DST_OPTIMAL, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL) => (
                vk::AccessFlags::TRANSFER_WRITE,
                vk::AccessFlags::SHADER_READ,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::FRAGMENT_SHADER,
            ),
            _ => return Err(anyhow!("Unsupported image layout transition!")),
        };

    let command_buffer = begin_single_time_commands(device, &command_pool)?;

    let subresource = vk::ImageSubresourceRange::builder()
        .aspect_mask(vk::ImageAspectFlags::COLOR)
        .base_mip_level(0)
        .level_count(mip_levels)
        .base_array_layer(0)
        .layer_count(layers.count());

    let barrier = vk::ImageMemoryBarrier::builder()
        .old_layout(old_layout)
        .new_layout(new_layout)
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .image(image)
        .subresource_range(subresource)
        .src_access_mask(src_access_mask)
        .dst_access_mask(dst_access_mask);

    device.cmd_pipeline_barrier(
        command_buffer,
        src_stage_mask,
        dst_stage_mask,
        vk::DependencyFlags::empty(),
        &[] as &[vk::MemoryBarrier],
        &[] as &[vk::BufferMemoryBarrier],
        &[barrier],
    );

    end_single_time_commands(device, &command_pool, &queue, command_buffer)?;

    Ok(())
}

/// Copies `buffer`, which holds the layers one after the other, to mip level 0.
pub unsafe fn copy_buffer_to_image(
    device: &Device,
    command_pool: vk::CommandPool,
    queue: vk::Queue,
    buffer: vk::Buffer,
    image: vk::Image,
    layers: ImageLayers,
    width: u32,
    height: u32,
) -> Result<()> {
    let command_buffer = begin_single_time_commands(device, &command_pool)?;

    let subresource = vk::ImageSubresourceLayers::builder()
        .aspect_mask(vk::ImageAspectFlags::COLOR)
        .mip_level(0)
        .base_array_layer(0)
        .layer_count(layers.count());

    let region = vk::BufferImageCopy::builder()
        .buffer_offset(0)
        .buffer_row_length(0)
        .buffer_image_height(0)
        .image_subresource(subresource)
        .image_offset(vk::Offset3D { x: 0, y: 0, z: 0 })
        .image_extent(vk::Extent3D {
            width,
            height,
            depth: 1,
        });

    device.cmd_copy_buffer_to_image(
        command_buffer,
        buffer,
        image,
        vk::ImageLayout::TRANSFER_DST_OPTIMAL,
        &[region],
    );

    end_single_time_commands(device, &command_pool, &queue, command_buffer)?;

    Ok(())
}
