//! Copies of new mesh buffers' data to the GPU, submitted together, without waiting for them.

use std::ptr::copy_nonoverlapping;

use anyhow::Result;
use vulkanalia::prelude::v1_0::*;

use super::buffers::create_buffer;
use super::gpuimage::UploadContext;
use super::other::begin_single_time_commands;

/// Data for new device-local buffers, gathered while the scenes are brought up to date and
/// copied by one submission through one staging buffer (`submit`).
#[derive(Default)]
pub struct MeshUploads {
    bytes: Vec<u8>,
    copies: Vec<Copy>,
}

/// `size` bytes from `offset` of the gathered data go to `destination`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Copy {
    destination: vk::Buffer,
    offset: u64,
    size: u64,
}

impl MeshUploads {
    /// Adds a copy of `data` to the start of `destination`, which must have room for it and
    /// `TRANSFER_DST` usage. `T` must have no padding.
    pub fn add<T: std::marker::Copy>(&mut self, data: &[T], destination: vk::Buffer) {
        let size = std::mem::size_of_val(data);
        self.copies.push(Copy {
            destination,
            offset: self.bytes.len() as u64,
            size: size as u64,
        });
        // SAFETY: plain values without padding, read as bytes.
        let bytes = unsafe { std::slice::from_raw_parts(data.as_ptr().cast::<u8>(), size) };
        self.bytes.extend_from_slice(bytes);
    }

    /// Submits the copies gathered since the last call, if any. Draws submitted later to the same
    /// queue read the buffers after the copies; nothing waits on the CPU. The result must be kept
    /// until the GPU is done with it: a fence signalled by a later submission covers it.
    pub unsafe fn submit(&mut self, ctx: &UploadContext) -> Result<Option<SubmittedUploads>> {
        if self.copies.is_empty() {
            return Ok(None);
        }
        let Self { bytes, copies } = std::mem::take(self);
        let device = ctx.device;
        let size = bytes.len() as u64;
        let (staging_buffer, staging_memory) = create_buffer(
            ctx.instance,
            device,
            &ctx.physical_device,
            size,
            vk::BufferUsageFlags::TRANSFER_SRC,
            vk::MemoryPropertyFlags::HOST_COHERENT | vk::MemoryPropertyFlags::HOST_VISIBLE,
        )?;
        let mut uploads = SubmittedUploads {
            staging_buffer,
            staging_memory,
            command_buffer: vk::CommandBuffer::null(),
        };
        match uploads.record_and_submit(ctx, &bytes, &copies) {
            Ok(()) => Ok(Some(uploads)),
            Err(e) => {
                uploads.destroy(device, ctx.command_pool);
                Err(e)
            }
        }
    }
}

/// What a submission of `MeshUploads` uses until it is done.
pub struct SubmittedUploads {
    staging_buffer: vk::Buffer,
    staging_memory: vk::DeviceMemory,
    command_buffer: vk::CommandBuffer,
}

impl SubmittedUploads {
    unsafe fn record_and_submit(
        &mut self,
        ctx: &UploadContext,
        bytes: &[u8],
        copies: &[Copy],
    ) -> Result<()> {
        let device = ctx.device;
        let size = bytes.len() as u64;
        let memory =
            device.map_memory(self.staging_memory, 0, size, vk::MemoryMapFlags::empty())?;
        copy_nonoverlapping(bytes.as_ptr(), memory.cast(), bytes.len());
        device.unmap_memory(self.staging_memory);

        self.command_buffer = begin_single_time_commands(device, &ctx.command_pool)?;
        for copy in copies {
            let region = vk::BufferCopy::builder()
                .src_offset(copy.offset)
                .size(copy.size);
            device.cmd_copy_buffer(
                self.command_buffer,
                self.staging_buffer,
                copy.destination,
                &[region],
            );
        }
        // Later draws, also of later submissions, read what was copied.
        let barrier = vk::MemoryBarrier::builder()
            .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
            .dst_access_mask(vk::AccessFlags::VERTEX_ATTRIBUTE_READ | vk::AccessFlags::INDEX_READ);
        device.cmd_pipeline_barrier(
            self.command_buffer,
            vk::PipelineStageFlags::TRANSFER,
            vk::PipelineStageFlags::VERTEX_INPUT,
            vk::DependencyFlags::empty(),
            &[barrier],
            &[] as &[vk::BufferMemoryBarrier],
            &[] as &[vk::ImageMemoryBarrier],
        );
        device.end_command_buffer(self.command_buffer)?;

        let command_buffers = &[self.command_buffer];
        let info = vk::SubmitInfo::builder().command_buffers(command_buffers);
        device.queue_submit(ctx.queue, &[info], vk::Fence::null())?;
        Ok(())
    }

    /// The GPU must be done with the submission.
    pub unsafe fn destroy(self, device: &Device, command_pool: vk::CommandPool) {
        if self.command_buffer != vk::CommandBuffer::null() {
            device.free_command_buffers(command_pool, &[self.command_buffer]);
        }
        device.destroy_buffer(self.staging_buffer, None);
        device.free_memory(self.staging_memory, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_are_placed_one_after_another() {
        let mut uploads = MeshUploads::default();
        let (a, b) = (vk::Buffer::from_raw(1), vk::Buffer::from_raw(2));
        uploads.add(&[1.0f32, 2.0], a);
        uploads.add(&[7u32], b);
        let copy = |destination, offset, size| Copy {
            destination,
            offset,
            size,
        };
        assert_eq!(uploads.copies, [copy(a, 0, 8), copy(b, 8, 4)]);
        assert_eq!(uploads.bytes[4..8], 2.0f32.to_ne_bytes());
        assert_eq!(uploads.bytes[8..], 7u32.to_ne_bytes());
    }
}
