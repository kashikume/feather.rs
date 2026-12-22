use anyhow::Result;
use vulkanalia::prelude::v1_0::*;

use super::featherapp::GpuTimings;

/// Timestamps in a frame's command buffer, at the borders of its parts: before the shadow
/// passes, after them, after the texture scenes' passes and after the main pass.
const BORDERS: usize = 4;

/// Times the parts of each frame on the GPU (`FrameStats::gpu`), with timestamp queries.
///
/// Each swapchain image has queries of its own, like its command buffer: they are written by
/// the frame drawn to the image, and read when the image comes round again, after waiting for
/// that frame's fence. So reading never waits, and the times are those of an earlier frame.
///
/// All timestamps are written at `BOTTOM_OF_PIPE`: once everything before them has finished,
/// the previous frame included. So the parts add up to the frame's time, and none counts another
/// frame's work. What a part leaves out: `GpuTimings`.
pub struct GpuTimer {
    pool: vk::QueryPool,
    /// Whether an image's queries have been written, by image index.
    written: Vec<bool>,
    /// Bits of a timestamp that count; the others are zero.
    valid_bits: u32,
    /// Nanoseconds per tick.
    period: f32,
}

impl GpuTimer {
    /// A timer for `images` swapchain images. `None` when the queue family (`valid_bits`, its
    /// `timestampValidBits`) or the device (`period`, its `timestampPeriod`) has no timestamps.
    pub unsafe fn create(
        device: &Device,
        images: usize,
        valid_bits: u32,
        period: f32,
    ) -> Result<Option<Self>> {
        if valid_bits == 0 || period <= 0.0 {
            return Ok(None);
        }
        let info = vk::QueryPoolCreateInfo::builder()
            .query_type(vk::QueryType::TIMESTAMP)
            .query_count((images * BORDERS) as u32);
        Ok(Some(Self {
            pool: device.create_query_pool(&info, None)?,
            written: vec![false; images],
            valid_bits,
            period,
        }))
    }

    pub unsafe fn destroy(&self, device: &Device) {
        device.destroy_query_pool(self.pool, None);
    }

    /// The times of the last frame drawn to `image`. `None` when there is none, or the driver
    /// doesn't have them. The GPU must be done with that frame.
    pub unsafe fn read(&self, device: &Device, image: usize) -> Result<Option<GpuTimings>> {
        if !self.written[image] {
            return Ok(None);
        }
        const SIZE: usize = std::mem::size_of::<u64>();
        let mut ticks = [0u64; BORDERS];
        // Vulkan wants the results aligned to 8 bytes, as `ticks` is.
        let bytes = std::slice::from_raw_parts_mut(ticks.as_mut_ptr().cast::<u8>(), BORDERS * SIZE);
        let result = device.get_query_pool_results(
            self.pool,
            (image * BORDERS) as u32,
            BORDERS as u32,
            bytes,
            SIZE as u64,
            vk::QueryResultFlags::_64,
        )?;
        if result != vk::SuccessCode::SUCCESS {
            return Ok(None);
        }
        Ok(Some(timings(&ticks, self.valid_bits, self.period)))
    }

    /// Starts timing a frame drawn to `image`: resets the image's queries and writes the first
    /// border. Outside a render pass, before the frame's passes.
    pub unsafe fn begin(&self, device: &Device, command_buffer: vk::CommandBuffer, image: usize) {
        let first = (image * BORDERS) as u32;
        device.cmd_reset_query_pool(command_buffer, self.pool, first, BORDERS as u32);
        self.write(device, command_buffer, image, 0);
    }

    /// Writes the border after the shadow passes.
    pub unsafe fn after_shadows(
        &self,
        device: &Device,
        command_buffer: vk::CommandBuffer,
        image: usize,
    ) {
        self.write(device, command_buffer, image, 1);
    }

    /// Writes the border after the texture scenes' passes.
    pub unsafe fn after_textures(
        &self,
        device: &Device,
        command_buffer: vk::CommandBuffer,
        image: usize,
    ) {
        self.write(device, command_buffer, image, 2);
    }

    /// Writes the border after the main pass, the last one.
    pub unsafe fn after_main(
        &self,
        device: &Device,
        command_buffer: vk::CommandBuffer,
        image: usize,
    ) {
        self.write(device, command_buffer, image, 3);
    }

    /// The frame drawn to `image` was submitted: its times can be read once it is done.
    pub fn submitted(&mut self, image: usize) {
        self.written[image] = true;
    }

    unsafe fn write(
        &self,
        device: &Device,
        command_buffer: vk::CommandBuffer,
        image: usize,
        border: usize,
    ) {
        device.cmd_write_timestamp(
            command_buffer,
            vk::PipelineStageFlags::BOTTOM_OF_PIPE,
            self.pool,
            (image * BORDERS + border) as u32,
        );
    }
}

/// The parts' times from the timestamps at their borders.
fn timings(ticks: &[u64; BORDERS], valid_bits: u32, period: f32) -> GpuTimings {
    let part = |k: usize| seconds(ticks[k], ticks[k + 1], valid_bits, period);
    GpuTimings {
        shadows: part(0),
        textures: part(1),
        main: part(2),
    }
}

/// Seconds from timestamp `start` to `end`, of which the low `valid_bits` bits count (the
/// counter may have wrapped once between them), with ticks of `period` nanoseconds.
fn seconds(start: u64, end: u64, valid_bits: u32, period: f32) -> f32 {
    let mask = if valid_bits >= 64 {
        u64::MAX
    } else {
        (1 << valid_bits) - 1
    };
    let ticks = end.wrapping_sub(start) & mask;
    (ticks as f64 * period as f64 * 1e-9) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_become_seconds() {
        // 1,000,000 ticks of 52.0833 ns.
        assert!((seconds(500, 1_000_500, 48, 52.0833) - 0.0520833).abs() < 1e-7);
        assert_eq!(seconds(7, 7, 48, 52.0833), 0.0);
        assert_eq!(seconds(0, 1_000_000_000, 64, 1.0), 1.0);
    }

    #[test]
    fn a_counter_that_wrapped_gives_the_right_difference() {
        // 1,000 ticks before the end of the counter to 500 after its start.
        for bits in [36, 48, 64] {
            let end_of_counter = if bits == 64 {
                u64::MAX
            } else {
                (1 << bits) - 1
            };
            let s = seconds(end_of_counter - 999, 500, bits, 1000.0);
            assert!((s - 1500.0e-6).abs() < 1e-9, "{bits} bits: {s}");
        }
    }

    #[test]
    fn parts_are_the_differences_of_their_borders() {
        let t = timings(&[1000, 3000, 3500, 10_500], 48, 1000.0);
        assert!((t.shadows - 0.002).abs() < 1e-9);
        assert!((t.textures - 0.0005).abs() < 1e-9);
        assert!((t.main - 0.007).abs() < 1e-9);
        assert!((t.total() - 0.0095).abs() < 1e-8);
    }
}
