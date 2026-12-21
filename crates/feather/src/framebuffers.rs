use anyhow::Result;
use vulkanalia::prelude::v1_0::*;

use super::appdata::AppData;

//================================================
// Framebuffers
//================================================

pub unsafe fn create_framebuffers(device: &Device, data: &mut AppData) -> Result<()> {
    data.framebuffers = data
        .swapchain
        .swapchain_image_views
        .iter()
        .map(|i| {
            // Must match `create_render_pass`: with 1 sample the swapchain image is the
            // colour attachment and there is no resolve.
            let multisampled = [data.color_image_view, data.depth_image_view, *i];
            let single = [*i, data.depth_image_view];
            let attachments = if data.msaa_samples != vk::SampleCountFlags::_1 {
                &multisampled[..]
            } else {
                &single[..]
            };
            let create_info = vk::FramebufferCreateInfo::builder()
                .render_pass(data.render_pass)
                .attachments(attachments)
                .width(data.swapchain.swapchain_extent.width)
                .height(data.swapchain.swapchain_extent.height)
                .layers(1);

            device.create_framebuffer(&create_info, None)
        })
        .collect::<Result<Vec<_>, _>>()?;

    Ok(())
}
