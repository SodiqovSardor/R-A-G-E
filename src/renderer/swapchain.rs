use ash::{
    Device, Instance,
    khr::{surface, swapchain as khr_swapchain},
    vk,
};

use crate::renderer::buffers::find_memory_type;

pub const DEPTH_FORMAT: vk::Format = vk::Format::D32_SFLOAT;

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
        .unwrap_or(formats[0])
}

pub struct Swapchain {
    pub loader: khr_swapchain::Device,
    pub handle: vk::SwapchainKHR,
    pub images: Vec<vk::Image>,
    pub views: Vec<vk::ImageView>,
    pub depth_image: vk::Image,
    pub depth_memory: vk::DeviceMemory,
    pub depth_view: vk::ImageView,
    pub framebuffers: Vec<vk::Framebuffer>,
    pub extent: vk::Extent2D,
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

            let mut image_count = caps.min_image_count.saturating_add(1);
            if caps.max_image_count > 0 && image_count > caps.max_image_count {
                image_count = caps.max_image_count;
            }
            image_count = image_count.max(1);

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
                .composite_alpha(vk::CompositeAlphaFlagsKHR::OPAQUE)
                .present_mode(vk::PresentModeKHR::FIFO)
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

            let depth_info = vk::ImageCreateInfo::default()
                .image_type(vk::ImageType::TYPE_2D)
                .format(DEPTH_FORMAT)
                .extent(vk::Extent3D {
                    width: extent.width,
                    height: extent.height,
                    depth: 1,
                })
                .mip_levels(1)
                .array_layers(1)
                .samples(vk::SampleCountFlags::TYPE_1)
                .tiling(vk::ImageTiling::OPTIMAL)
                .usage(vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT)
                .sharing_mode(vk::SharingMode::EXCLUSIVE)
                .initial_layout(vk::ImageLayout::UNDEFINED);
            let depth_image = device.create_image(&depth_info, None).unwrap();

            let depth_req = device.get_image_memory_requirements(depth_image);
            let memory_type = find_memory_type(
                &instance.get_physical_device_memory_properties(physical_device),
                depth_req.memory_type_bits,
                vk::MemoryPropertyFlags::DEVICE_LOCAL,
            );
            let alloc_info = vk::MemoryAllocateInfo::default()
                .allocation_size(depth_req.size)
                .memory_type_index(memory_type);
            let depth_memory = device.allocate_memory(&alloc_info, None).unwrap();
            device
                .bind_image_memory(depth_image, depth_memory, 0)
                .unwrap();

            let depth_range = vk::ImageSubresourceRange::default()
                .aspect_mask(vk::ImageAspectFlags::DEPTH)
                .base_mip_level(0)
                .level_count(1)
                .base_array_layer(0)
                .layer_count(1);
            let depth_view_info = vk::ImageViewCreateInfo::default()
                .image(depth_image)
                .view_type(vk::ImageViewType::TYPE_2D)
                .format(DEPTH_FORMAT)
                .subresource_range(depth_range);
            let depth_view = device.create_image_view(&depth_view_info, None).unwrap();

            let framebuffers = views
                .iter()
                .map(|&view| {
                    let attachments = [view, depth_view];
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
                depth_image,
                depth_memory,
                depth_view,
                framebuffers,
                extent,
            }
        }
    }

    pub unsafe fn destroy(&self, device: &Device) {
        unsafe {
            for framebuffer in &self.framebuffers {
                device.destroy_framebuffer(*framebuffer, None);
            }
            device.destroy_image_view(self.depth_view, None);
            device.destroy_image(self.depth_image, None);
            device.free_memory(self.depth_memory, None);
            for view in &self.views {
                device.destroy_image_view(*view, None);
            }
            self.loader.destroy_swapchain(self.handle, None);
        }
    }
}
