//! GPU resources no longer needed, destroyed once no frame uses them.

use std::collections::VecDeque;

use vulkanalia::prelude::v1_0::*;

use super::gpumeshbuffer::GpuMeshBuffer;
use super::meshuploads::SubmittedUploads;
use super::syncobjects::last_done_frame;

/// A resource that frames in flight may still use.
pub enum Retired {
    MeshBuffer(GpuMeshBuffer),
    Uploads(SubmittedUploads),
}

impl Retired {
    /// Destroys the resource. The GPU must not be using it.
    pub unsafe fn destroy(self, device: &Device, command_pool: vk::CommandPool) {
        match self {
            Retired::MeshBuffer(buffer) => buffer.destroy(device),
            Retired::Uploads(uploads) => uploads.destroy(device, command_pool),
        }
    }
}

/// Things waiting for the frames that may use them to be done, instead of the CPU waiting for
/// the GPU to be idle.
pub struct RetiredQueue<T> {
    /// With the last frame that may use each, oldest first.
    items: VecDeque<(u64, T)>,
}

impl<T> Default for RetiredQueue<T> {
    fn default() -> Self {
        Self {
            items: VecDeque::new(),
        }
    }
}

impl<T> RetiredQueue<T> {
    /// Keeps `item` until frame `frame`, the one being prepared, is done. Frames are given in
    /// order.
    pub fn retire(&mut self, frame: u64, item: T) {
        debug_assert!(self.items.back().is_none_or(|(last, _)| *last <= frame));
        self.items.push_back((frame, item));
    }

    /// Takes the next item no frame uses any more, once frame `frame` has waited for its slot's
    /// fence.
    pub fn take_done(&mut self, frame: u64) -> Option<T> {
        let done = last_done_frame(frame)?;
        self.items.pop_front_if(|(last, _)| *last <= done).map(|(_, item)| item)
    }

    /// Takes everything: for when the GPU is idle.
    pub fn take_all(&mut self) -> impl Iterator<Item = T> + '_ {
        self.items.drain(..).map(|(_, item)| item)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn done(queue: &mut RetiredQueue<u32>, frame: u64) -> Vec<u32> {
        std::iter::from_fn(|| queue.take_done(frame)).collect()
    }

    #[test]
    fn items_are_kept_until_their_frame_is_done() {
        let mut queue = RetiredQueue::default();
        queue.retire(0, 10);
        queue.retire(0, 11);
        assert!(done(&mut queue, 0).is_empty());
        queue.retire(1, 12);
        // Frame 0 may still run while frame 1 is made.
        assert!(done(&mut queue, 1).is_empty());
        assert_eq!(done(&mut queue, 2), [10, 11]);
        assert_eq!(done(&mut queue, 3), [12]);
        assert!(done(&mut queue, 4).is_empty());
    }

    /// A frame given up (the swapchain is out of date) is made again under the same number.
    #[test]
    fn a_frame_made_again_keeps_its_items() {
        let mut queue = RetiredQueue::default();
        queue.retire(5, 1);
        assert!(done(&mut queue, 5).is_empty());
        queue.retire(5, 2);
        assert!(done(&mut queue, 5).is_empty());
        assert!(done(&mut queue, 6).is_empty());
        assert_eq!(done(&mut queue, 7), [1, 2]);
    }

    #[test]
    fn everything_goes_when_the_gpu_is_idle() {
        let mut queue = RetiredQueue::default();
        queue.retire(3, 1);
        queue.retire(4, 2);
        assert_eq!(queue.take_all().collect::<Vec<_>>(), [1, 2]);
        assert!(done(&mut queue, 100).is_empty());
    }
}
