use anyhow::{bail, Result};
use vulkanalia::prelude::v1_0::*;

use super::buffers::create_buffer;
use super::gpuimage::UploadContext;
use super::math::{Vec2, Vec3};
use super::mesh::Mesh;
use super::meshbuffer::MeshBuffer;
use super::meshuploads::MeshUploads;
use super::objdb::ObjDB;
use super::vertex::Vertex;

/// A `MeshBuffer` on the GPU: device-local vertex and index buffers.
pub struct GpuMeshBuffer {
    /// `MeshBuffer::get_id` of the uploaded buffer.
    pub id: u64,
    pub vertex_buffer: vk::Buffer,
    vertex_memory: vk::DeviceMemory,
    pub index_buffer: vk::Buffer,
    index_memory: vk::DeviceMemory,
}

impl GpuMeshBuffer {
    /// Buffers for the vertices and indices of the meshes in `buffer`, whose data is added to
    /// `uploads`: it is there for draws submitted after `MeshUploads::submit`. Slots of removed meshes are
    /// filled with zeros, so the other meshes stay where `MeshBufferData` says they are.
    pub unsafe fn upload(
        ctx: &UploadContext,
        uploads: &mut MeshUploads,
        buffer: &MeshBuffer,
        meshes: &ObjDB<Mesh>,
    ) -> Result<Self> {
        let mut vertices: Vec<Vertex> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();
        for slot in buffer.get_slots() {
            let Some(handle) = slot.mesh else {
                let zero = Vertex::new(
                    Vec3::new(0.0, 0.0, 0.0),
                    Vec3::new(0.0, 0.0, 0.0),
                    Vec2::new(0.0, 0.0),
                );
                vertices.resize(vertices.len() + slot.num_vertexes, zero);
                indices.resize(indices.len() + slot.num_indexes, 0);
                continue;
            };
            let Some(mesh) = meshes.get(handle) else {
                bail!("mesh {handle} of the mesh buffer doesn't exist");
            };
            vertices.extend_from_slice(&mesh.vertices);
            indices.extend_from_slice(&mesh.indices);
        }
        if buffer.is_empty() || vertices.is_empty() || indices.is_empty() {
            bail!("the mesh buffer is empty");
        }

        let (vertex_buffer, vertex_memory) =
            upload_slice(ctx, uploads, &vertices, vk::BufferUsageFlags::VERTEX_BUFFER)?;
        let (index_buffer, index_memory) =
            match upload_slice(ctx, uploads, &indices, vk::BufferUsageFlags::INDEX_BUFFER) {
                Ok(index) => index,
                Err(e) => {
                    ctx.device.destroy_buffer(vertex_buffer, None);
                    ctx.device.free_memory(vertex_memory, None);
                    return Err(e);
                }
            };
        Ok(Self {
            id: buffer.get_id(),
            vertex_buffer,
            vertex_memory,
            index_buffer,
            index_memory,
        })
    }

    pub unsafe fn destroy(&self, device: &Device) {
        device.destroy_buffer(self.vertex_buffer, None);
        device.free_memory(self.vertex_memory, None);
        device.destroy_buffer(self.index_buffer, None);
        device.free_memory(self.index_memory, None);
    }
}

/// A new device-local buffer that will hold `data` once `uploads` is submitted.
unsafe fn upload_slice<T: Copy>(
    ctx: &UploadContext,
    uploads: &mut MeshUploads,
    data: &[T],
    usage: vk::BufferUsageFlags,
) -> Result<(vk::Buffer, vk::DeviceMemory)> {
    let (buffer, memory) = create_buffer(
        ctx.instance,
        ctx.device,
        &ctx.physical_device,
        std::mem::size_of_val(data) as u64,
        vk::BufferUsageFlags::TRANSFER_DST | usage,
        vk::MemoryPropertyFlags::DEVICE_LOCAL,
    )?;
    uploads.add(data, buffer);
    Ok((buffer, memory))
}
