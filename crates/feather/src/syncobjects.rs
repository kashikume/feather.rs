use super::appdata::AppData;
use anyhow::Result;
use vulkanalia::prelude::v1_0::*;

/// The maximum number of frames that can be processed concurrently.
const MAX_FRAMES_IN_FLIGHT: usize = 2;

/// Which of the `MAX_FRAMES_IN_FLIGHT` fences and semaphores frame number `frame` uses.
pub fn frame_slot(frame: u64) -> usize {
    (frame % MAX_FRAMES_IN_FLIGHT as u64) as usize
}

/// The last frame known to be done once frame `frame` has waited for its slot's fence: the one
/// that used the slot before it. Every earlier frame is done too, and so is everything submitted
/// to the queue before them. `None` when there is none yet.
pub fn last_done_frame(frame: u64) -> Option<u64> {
    frame.checked_sub(MAX_FRAMES_IN_FLIGHT as u64)
}

/// The fence (by slot) that frame `frame` has to wait for before it uses what belongs to a
/// swapchain image last drawn to by frame `last`, once it has waited for its own slot's fence.
/// `None` when that frame is done: only the last `MAX_FRAMES_IN_FLIGHT - 1` frames may not be.
/// An older one's fence is no longer its own: a later frame uses it, and waiting for it would
/// be waiting for that frame.
pub fn image_wait_slot(last: Option<u64>, frame: u64) -> Option<usize> {
    last.filter(|last| frame - last < MAX_FRAMES_IN_FLIGHT as u64)
        .map(frame_slot)
}

//================================================
// Sync Objects
//================================================

pub unsafe fn create_sync_objects(device: &Device, data: &mut AppData) -> Result<()> {
    let semaphore_info = vk::SemaphoreCreateInfo::builder();
    let fence_info = vk::FenceCreateInfo::builder().flags(vk::FenceCreateFlags::SIGNALED);

    for _ in 0..MAX_FRAMES_IN_FLIGHT {
        data.image_available_semaphores
            .push(device.create_semaphore(&semaphore_info, None)?);
        data.render_finished_semaphores
            .push(device.create_semaphore(&semaphore_info, None)?);

        data.in_flight_fences
            .push(device.create_fence(&fence_info, None)?);
    }

    data.image_frames = vec![None; data.swapchain.swapchain_images.len()];

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_wait_only_for_a_frame_still_in_flight() {
        // Nothing drawn to the image yet.
        assert_eq!(image_wait_slot(None, 0), None);
        // The frame before may still be in flight; older ones are done.
        assert_eq!(image_wait_slot(Some(6), 7), Some(frame_slot(6)));
        assert_eq!(image_wait_slot(Some(5), 7), None);
        assert_eq!(image_wait_slot(Some(4), 7), None);
    }

    #[test]
    fn a_slots_fence_covers_the_frame_that_used_it_last() {
        assert_eq!(last_done_frame(0), None);
        assert_eq!(last_done_frame(1), None);
        for frame in 2..20 {
            let done = last_done_frame(frame).unwrap();
            assert_eq!(frame_slot(done), frame_slot(frame));
            assert!((done + 1..frame).all(|f| frame_slot(f) != frame_slot(frame)));
        }
    }

    #[test]
    fn images_in_turn_never_make_a_frame_wait() {
        for images in 2..=5 {
            let mut last = vec![None; images];
            for frame in 0..20u64 {
                let image = frame as usize % images;
                assert_eq!(image_wait_slot(last[image], frame), None, "{images} images");
                last[image] = Some(frame);
            }
        }
    }

    /// Whatever order the images come in, no frame uses an image's things while the frame that
    /// used them last may still run.
    #[test]
    fn an_images_last_frame_is_always_done() {
        // The frames known to be done: a fence waited for covers the last frame of its slot
        // and that slot's earlier ones.
        for pattern in [&[0usize, 0, 1, 2, 2, 2, 1, 0][..], &[0, 1, 0, 0, 2, 1][..]] {
            let mut last = [None; 3];
            let mut done = Vec::new();
            for frame in 0..40u64 {
                let slot = frame_slot(frame);
                done.extend((0..frame).filter(|&f| frame_slot(f) == slot));
                let image = pattern[frame as usize % pattern.len()];
                if let Some(wait) = image_wait_slot(last[image], frame) {
                    done.extend((0..frame).filter(|&f| frame_slot(f) == wait));
                }
                if let Some(last) = last[image] {
                    assert!(done.contains(&last), "frame {frame} uses frame {last}'s");
                }
                last[image] = Some(frame);
            }
        }
    }
}
