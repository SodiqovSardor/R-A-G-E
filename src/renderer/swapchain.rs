use ash::{
    Device, Instance,
    khr::{surface, swapchain as khr_swapchain},
    vk,
};

use crate::renderer::config::{choose_composite_alpha, choose_present_mode, clamp_image_count};

pub fn choose_surface_format(
    surface_loader: &surface::Instance,
    physical_device: vk::PhysicalDevice,
    surface: vk::SurfaceKHR,
) -> vk::SurfaceFormatKHR {
    let formats = unsafe {
        surface_loader
            .get_physical_device_surface_formats(physical_device, surface)
            .unwrap_or_default()
    };
    if formats.is_empty() {
        return vk::SurfaceFormatKHR {
            format: vk::Format::B8G8R8A8_SRGB,
            color_space: vk::ColorSpaceKHR::SRGB_NONLINEAR,
        };
    }
    formats
        .iter()
        .copied()
        .find(|f| f.format == vk::Format::B8G8R8A8_SRGB)
        .or_else(|| {
            formats
                .iter()
                .copied()
                .find(|f| f.format == vk::Format::R8G8B8A8_SRGB)
        })
        .or_else(|| formats.iter().copied().find(|f| is_srgb_format(f.format)))
        .unwrap_or(formats[0])
}

pub fn is_srgb_format(format: vk::Format) -> bool {
    matches!(
        format,
        vk::Format::R8_SRGB
            | vk::Format::R8G8_SRGB
            | vk::Format::R8G8B8_SRGB
            | vk::Format::B8G8R8_SRGB
            | vk::Format::R8G8B8A8_SRGB
            | vk::Format::B8G8R8A8_SRGB
            | vk::Format::A8B8G8R8_SRGB_PACK32
            | vk::Format::BC1_RGB_SRGB_BLOCK
            | vk::Format::BC1_RGBA_SRGB_BLOCK
            | vk::Format::BC2_SRGB_BLOCK
            | vk::Format::BC3_SRGB_BLOCK
            | vk::Format::BC7_SRGB_BLOCK
            | vk::Format::ASTC_4X4_SRGB_BLOCK
            | vk::Format::ASTC_5X4_SRGB_BLOCK
            | vk::Format::ASTC_6X5_SRGB_BLOCK
            | vk::Format::ASTC_8X8_SRGB_BLOCK
            | vk::Format::ETC2_R8G8B8_SRGB_BLOCK
            | vk::Format::ETC2_R8G8B8A8_SRGB_BLOCK
    )
}

pub struct Swapchain {
    pub loader: khr_swapchain::Device,
    pub handle: vk::SwapchainKHR,
    pub images: Vec<vk::Image>,
    pub views: Vec<vk::ImageView>,
    pub framebuffers: Vec<vk::Framebuffer>,
    pub extent: vk::Extent2D,
    /// Public swapchain format metadata kept for games and tools.
    #[allow(dead_code)]
    pub format: vk::Format,
}

impl Swapchain {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        instance: &Instance,
        device: &Device,
        physical_device: vk::PhysicalDevice,
        surface_loader: &surface::Instance,
        surface: vk::SurfaceKHR,
        width: u32,
        height: u32,
        format: vk::SurfaceFormatKHR,
        render_pass: vk::RenderPass,
        old_swapchain: vk::SwapchainKHR,
    ) -> Self {
        unsafe {
            let caps = surface_loader
                .get_physical_device_surface_capabilities(physical_device, surface)
                .expect("Failed to query surface capabilities");

            let requested = vk::Extent2D {
                width: width.max(1).clamp(caps.min_image_extent.width, caps.max_image_extent.width),
                height: height
                    .max(1)
                    .clamp(caps.min_image_extent.height, caps.max_image_extent.height),
            };
            let extent = if caps.current_extent.width != u32::MAX
                && caps.current_extent.width > 0
                && caps.current_extent.height > 0
            {
                caps.current_extent
            } else {
                requested
            };

            let wanted = caps.min_image_count.saturating_add(1);
            let image_count = clamp_image_count(caps.min_image_count, caps.max_image_count, wanted);

            let present_modes = surface_loader
                .get_physical_device_surface_present_modes(physical_device, surface)
                .unwrap_or_default();
            let present_mode = choose_present_mode(&present_modes);
            let composite_alpha = choose_composite_alpha(caps.supported_composite_alpha);

            let loader = khr_swapchain::Device::new(instance, device);

            let swapchain_info = vk::SwapchainCreateInfoKHR::default()
                .surface(surface)
                .min_image_count(image_count)
                .image_format(format.format)
                .image_color_space(format.color_space)
                .image_extent(extent)
                .image_array_layers(1)
                .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT)
                .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
                .pre_transform(caps.current_transform)
                .composite_alpha(composite_alpha)
                .present_mode(present_mode)
                .clipped(true)
                .old_swapchain(old_swapchain);

            let handle = loader
                .create_swapchain(&swapchain_info, None)
                .expect("Failed to create swapchain");

            let images = loader
                .get_swapchain_images(handle)
                .expect("Failed to get swapchain images");

            let color_range = vk::ImageSubresourceRange::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .base_mip_level(0)
                .level_count(1)
                .base_array_layer(0)
                .layer_count(1);

            let views = images
                .iter()
                .map(|&image| {
                    let view_info = vk::ImageViewCreateInfo::default()
                        .image(image)
                        .view_type(vk::ImageViewType::TYPE_2D)
                        .format(format.format)
                        .subresource_range(color_range);
                    device.create_image_view(&view_info, None).unwrap()
                })
                .collect::<Vec<_>>();

            let framebuffers = views
                .iter()
                .map(|&view| {
                    let attachments = [view];
                    let fb_info = vk::FramebufferCreateInfo::default()
                        .render_pass(render_pass)
                        .attachments(&attachments)
                        .width(extent.width)
                        .height(extent.height)
                        .layers(1);
                    device.create_framebuffer(&fb_info, None).unwrap()
                })
                .collect::<Vec<_>>();

            Self {
                loader,
                handle,
                images,
                views,
                framebuffers,
                extent,
                format: format.format,
            }
        }
    }

    pub unsafe fn destroy(&self, device: &Device) {
        unsafe {
            for framebuffer in &self.framebuffers {
                device.destroy_framebuffer(*framebuffer, None);
            }
            for view in &self.views {
                device.destroy_image_view(*view, None);
            }
            self.loader.destroy_swapchain(self.handle, None);
        }
    }
}
