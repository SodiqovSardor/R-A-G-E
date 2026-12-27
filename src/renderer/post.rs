use ash::{Device, Instance, vk};

use crate::renderer::buffers::{
    begin_single_time_commands, end_single_time_commands, find_memory_type,
};

pub const MAX_BLOOM_MIPS: usize = 5;

#[allow(clippy::too_many_arguments)]
pub unsafe fn create_image_2d(
    device: &Device,
    instance: &Instance,
    physical_device: vk::PhysicalDevice,
    format: vk::Format,
    extent: vk::Extent2D,
    usage: vk::ImageUsageFlags,
    aspect: vk::ImageAspectFlags,
) -> (vk::Image, vk::DeviceMemory, vk::ImageView) {
    unsafe {
        let image_info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(format)
            .extent(vk::Extent3D {
                width: extent.width.max(1),
                height: extent.height.max(1),
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(usage)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED);
        let image = device
            .create_image(&image_info, None)
            .expect("Failed to create image");
        let requirements = device.get_image_memory_requirements(image);
        let memory_type = find_memory_type(
            &instance.get_physical_device_memory_properties(physical_device),
            requirements.memory_type_bits,
            vk::MemoryPropertyFlags::DEVICE_LOCAL,
        );
        let alloc_info = vk::MemoryAllocateInfo::default()
            .allocation_size(requirements.size)
            .memory_type_index(memory_type);
        let memory = device
            .allocate_memory(&alloc_info, None)
            .expect("Failed to allocate image memory");
        device
            .bind_image_memory(image, memory, 0)
            .expect("Failed to bind image memory");

        let view_info = vk::ImageViewCreateInfo::default()
            .image(image)
            .view_type(vk::ImageViewType::TYPE_2D)
            .format(format)
            .subresource_range(
                vk::ImageSubresourceRange::default()
                    .aspect_mask(aspect)
                    .base_mip_level(0)
                    .level_count(1)
                    .base_array_layer(0)
                    .layer_count(1),
            );
        let view = device
            .create_image_view(&view_info, None)
            .expect("Failed to create image view");
        (image, memory, view)
    }
}

pub unsafe fn destroy_image_2d(
    device: &Device,
    image: vk::Image,
    memory: vk::DeviceMemory,
    view: vk::ImageView,
) {
    unsafe {
        device.destroy_image_view(view, None);
        device.destroy_image(image, None);
        device.free_memory(memory, None);
    }
}

pub unsafe fn create_depth_target(
    device: &Device,
    instance: &Instance,
    physical_device: vk::PhysicalDevice,
    format: vk::Format,
    extent: vk::Extent2D,
) -> (vk::Image, vk::DeviceMemory, vk::ImageView) {
    unsafe {
        create_image_2d(
            device,
            instance,
            physical_device,
            format,
            extent,
            vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT | vk::ImageUsageFlags::SAMPLED,
            vk::ImageAspectFlags::DEPTH,
        )
    }
}

pub unsafe fn destroy_depth_target(
    device: &Device,
    image: vk::Image,
    memory: vk::DeviceMemory,
    view: vk::ImageView,
) {
    unsafe {
        destroy_image_2d(device, image, memory, view);
    }
}

#[allow(clippy::too_many_arguments)]
pub unsafe fn transition_image_layout(
    device: &Device,
    queue: vk::Queue,
    command_pool: vk::CommandPool,
    image: vk::Image,
    aspect: vk::ImageAspectFlags,
    old_layout: vk::ImageLayout,
    new_layout: vk::ImageLayout,
    src_stage: vk::PipelineStageFlags,
    dst_stage: vk::PipelineStageFlags,
    src_access: vk::AccessFlags,
    dst_access: vk::AccessFlags,
) {
    unsafe {
        let Ok(command_buffer) = begin_single_time_commands(device, command_pool) else {
            return;
        };
        let barrier = vk::ImageMemoryBarrier::default()
            .old_layout(old_layout)
            .new_layout(new_layout)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .image(image)
            .subresource_range(
                vk::ImageSubresourceRange::default()
                    .aspect_mask(aspect)
                    .base_mip_level(0)
                    .level_count(1)
                    .base_array_layer(0)
                    .layer_count(1),
            )
            .src_access_mask(src_access)
            .dst_access_mask(dst_access);
        device.cmd_pipeline_barrier(
            command_buffer,
            src_stage,
            dst_stage,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            std::slice::from_ref(&barrier),
        );
        let _ = end_single_time_commands(device, command_pool, queue, command_buffer);
    }
}

pub struct HdrTarget {
    pub extent: vk::Extent2D,
    pub color_image: vk::Image,
    pub color_memory: vk::DeviceMemory,
    pub color_view: vk::ImageView,
    pub depth_image: vk::Image,
    pub depth_memory: vk::DeviceMemory,
    pub depth_view: vk::ImageView,
    pub framebuffer: vk::Framebuffer,
}

impl HdrTarget {
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn new(
        device: &Device,
        instance: &Instance,
        physical_device: vk::PhysicalDevice,
        queue: vk::Queue,
        command_pool: vk::CommandPool,
        color_format: vk::Format,
        depth_format: vk::Format,
        extent: vk::Extent2D,
        render_pass: vk::RenderPass,
    ) -> Self {
        unsafe {
            // No STORAGE usage on render targets; preserves tile compression.
            let (color_image, color_memory, color_view) = create_image_2d(
                device,
                instance,
                physical_device,
                color_format,
                extent,
                vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::SAMPLED,
                vk::ImageAspectFlags::COLOR,
            );
            let (depth_image, depth_memory, depth_view) = create_depth_target(
                device,
                instance,
                physical_device,
                depth_format,
                extent,
            );
            transition_image_layout(
                device,
                queue,
                command_pool,
                depth_image,
                vk::ImageAspectFlags::DEPTH,
                vk::ImageLayout::UNDEFINED,
                vk::ImageLayout::DEPTH_STENCIL_READ_ONLY_OPTIMAL,
                vk::PipelineStageFlags::TOP_OF_PIPE,
                vk::PipelineStageFlags::COMPUTE_SHADER
                    | vk::PipelineStageFlags::FRAGMENT_SHADER,
                vk::AccessFlags::empty(),
                vk::AccessFlags::SHADER_READ,
            );

            let attachments = [color_view, depth_view];
            let fb_info = vk::FramebufferCreateInfo::default()
                .render_pass(render_pass)
                .attachments(&attachments)
                .width(extent.width.max(1))
                .height(extent.height.max(1))
                .layers(1);
            let framebuffer = device
                .create_framebuffer(&fb_info, None)
                .expect("Failed to create HDR framebuffer");

            Self {
                extent,
                color_image,
                color_memory,
                color_view,
                depth_image,
                depth_memory,
                depth_view,
                framebuffer,
            }
        }
    }

    pub unsafe fn destroy(&self, device: &Device) {
        unsafe {
            device.destroy_framebuffer(self.framebuffer, None);
            destroy_depth_target(device, self.depth_image, self.depth_memory, self.depth_view);
            destroy_image_2d(device, self.color_image, self.color_memory, self.color_view);
        }
    }
}

pub struct BloomMip {
    pub image: vk::Image,
    pub memory: vk::DeviceMemory,
    pub view: vk::ImageView,
    pub framebuffer: vk::Framebuffer,
    pub extent: vk::Extent2D,
}

pub struct BloomChain {
    pub mips: Vec<BloomMip>,
    pub sampler: vk::Sampler,
    pub descriptor_sets: Vec<vk::DescriptorSet>,
}

impl BloomChain {
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn new(
        device: &Device,
        instance: &Instance,
        physical_device: vk::PhysicalDevice,
        queue: vk::Queue,
        command_pool: vk::CommandPool,
        descriptor_pool: vk::DescriptorPool,
        set_layout: vk::DescriptorSetLayout,
        color_format: vk::Format,
        base_extent: vk::Extent2D,
        render_pass: vk::RenderPass,
        linear_filter: bool,
        hdr_color_view: vk::ImageView,
    ) -> Self {
        unsafe {
            let filter = if linear_filter {
                vk::Filter::LINEAR
            } else {
                vk::Filter::NEAREST
            };
            let sampler_info = vk::SamplerCreateInfo::default()
                .mag_filter(filter)
                .min_filter(filter)
                .mipmap_mode(vk::SamplerMipmapMode::NEAREST)
                .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .anisotropy_enable(false)
                .min_lod(0.0)
                .max_lod(0.0);
            let sampler = device
                .create_sampler(&sampler_info, None)
                .expect("Failed to create bloom sampler");

            let mut mips = Vec::with_capacity(MAX_BLOOM_MIPS);
            for level in 0..MAX_BLOOM_MIPS {
                let divisor = 1u32 << (level + 1);
                let extent = vk::Extent2D {
                    width: (base_extent.width / divisor).max(1),
                    height: (base_extent.height / divisor).max(1),
                };
                let (image, memory, view) = create_image_2d(
                    device,
                    instance,
                    physical_device,
                    color_format,
                    extent,
                    vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::SAMPLED,
                    vk::ImageAspectFlags::COLOR,
                );
                transition_image_layout(
                    device,
                    queue,
                    command_pool,
                    image,
                    vk::ImageAspectFlags::COLOR,
                    vk::ImageLayout::UNDEFINED,
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                    vk::PipelineStageFlags::TOP_OF_PIPE,
                    vk::PipelineStageFlags::FRAGMENT_SHADER,
                    vk::AccessFlags::empty(),
                    vk::AccessFlags::SHADER_READ,
                );
                let attachments = [view];
                let fb_info = vk::FramebufferCreateInfo::default()
                    .render_pass(render_pass)
                    .attachments(&attachments)
                    .width(extent.width)
                    .height(extent.height)
                    .layers(1);
                let framebuffer = device
                    .create_framebuffer(&fb_info, None)
                    .expect("Failed to create bloom framebuffer");
                mips.push(BloomMip {
                    image,
                    memory,
                    view,
                    framebuffer,
                    extent,
                });
            }

            let layouts: Vec<vk::DescriptorSetLayout> = vec![set_layout; MAX_BLOOM_MIPS * 2];
            let set_info = vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(descriptor_pool)
                .set_layouts(&layouts);
            let descriptor_sets = device
                .allocate_descriptor_sets(&set_info)
                .expect("Failed to allocate bloom descriptor sets");
            // [0..MAX] downsample sources: hdr, mip0..mip3
            // [MAX..2*MAX] upsample sources: mip1..mip4, last valid mip
            let down_source_views = [
                hdr_color_view,
                mips[0].view,
                mips[1].view,
                mips[2].view,
                mips[3].view,
            ];
            let up_source_views = [
                mips[1].view,
                mips[2].view,
                mips[3].view,
                mips[4].view,
                mips[4].view,
            ];
            for (index, view) in down_source_views
                .iter()
                .chain(up_source_views.iter())
                .enumerate()
            {
                let image_info = [vk::DescriptorImageInfo::default()
                    .sampler(sampler)
                    .image_view(*view)
                    .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
                let write = vk::WriteDescriptorSet::default()
                    .dst_set(descriptor_sets[index])
                    .dst_binding(0)
                    .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                    .descriptor_count(1)
                    .image_info(&image_info);
                device.update_descriptor_sets(&[write], &[]);
            }

            Self {
                mips,
                sampler,
                descriptor_sets,
            }
        }
    }

    pub fn down_set(&self, index: usize) -> vk::DescriptorSet {
        self.descriptor_sets[index.min(MAX_BLOOM_MIPS - 1)]
    }

    pub fn up_set(&self, index: usize) -> vk::DescriptorSet {
        self.descriptor_sets[MAX_BLOOM_MIPS + index.min(MAX_BLOOM_MIPS - 1)]
    }

    pub unsafe fn destroy(&self, device: &Device, descriptor_pool: vk::DescriptorPool) {
        unsafe {
            if !self.descriptor_sets.is_empty() {
                let _ = device.free_descriptor_sets(descriptor_pool, &self.descriptor_sets);
            }
            device.destroy_sampler(self.sampler, None);
            for mip in &self.mips {
                device.destroy_framebuffer(mip.framebuffer, None);
                destroy_image_2d(device, mip.image, mip.memory, mip.view);
            }
        }
    }
}
