use std::path::Path;

use ash::{Device, Instance, vk};

use crate::renderer::buffers::{GpuBuffer, begin_single_time_commands, end_single_time_commands, find_memory_type};

#[derive(Clone, Debug)]
pub struct TextureData {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub srgb: bool,
}

pub fn load_texture_file(path: &Path) -> Result<TextureData, String> {
    let image = image::open(path).map_err(|err| format!("image decode failed: {err}"))?;
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    if width == 0 || height == 0 {
        return Err("texture has zero dimensions".to_string());
    }
    Ok(TextureData {
        width,
        height,
        rgba: rgba.into_raw(),
        srgb: true,
    })
}

pub fn load_texture_bytes(bytes: &[u8]) -> Result<TextureData, String> {
    let image = image::load_from_memory(bytes).map_err(|err| format!("image decode failed: {err}"))?;
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    if width == 0 || height == 0 {
        return Err("texture has zero dimensions".to_string());
    }
    Ok(TextureData {
        width,
        height,
        rgba: rgba.into_raw(),
        srgb: true,
    })
}

pub fn white_1x1() -> TextureData {
    TextureData {
        width: 1,
        height: 1,
        rgba: vec![255, 255, 255, 255],
        srgb: true,
    }
}

pub fn checkerboard(size: u32, cell_size: u32, color_a: [u8; 4], color_b: [u8; 4]) -> TextureData {
    let size = size.max(1);
    let cell_size = cell_size.max(1);
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let checker = ((x / cell_size) + (y / cell_size)) % 2 == 0;
            let color = if checker { color_a } else { color_b };
            rgba.extend_from_slice(&color);
        }
    }
    TextureData {
        width: size,
        height: size,
        rgba,
        srgb: true,
    }
}

pub struct GpuTexture {
    pub image: vk::Image,
    pub memory: vk::DeviceMemory,
    pub view: vk::ImageView,
    pub sampler: vk::Sampler,
    pub descriptor_set: vk::DescriptorSet,
}

impl GpuTexture {
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn from_data(
        device: &Device,
        instance: &Instance,
        physical_device: vk::PhysicalDevice,
        queue: vk::Queue,
        command_pool: vk::CommandPool,
        descriptor_pool: vk::DescriptorPool,
        descriptor_layout: vk::DescriptorSetLayout,
        data: &TextureData,
        anisotropy_supported: bool,
        max_anisotropy: f32,
    ) -> Result<Self, String> {
        unsafe {
            Self::from_data_filtered(
                device,
                instance,
                physical_device,
                queue,
                command_pool,
                descriptor_pool,
                descriptor_layout,
                data,
                anisotropy_supported,
                max_anisotropy,
                vk::Filter::LINEAR,
                vk::SamplerAddressMode::REPEAT,
            )
        }
    }

    /// Create a texture with nearest filtering and clamped coordinates.
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn from_data_nearest(
        device: &Device,
        instance: &Instance,
        physical_device: vk::PhysicalDevice,
        queue: vk::Queue,
        command_pool: vk::CommandPool,
        descriptor_pool: vk::DescriptorPool,
        descriptor_layout: vk::DescriptorSetLayout,
        data: &TextureData,
        anisotropy_supported: bool,
        max_anisotropy: f32,
    ) -> Result<Self, String> {
        unsafe {
            Self::from_data_filtered(
                device,
                instance,
                physical_device,
                queue,
                command_pool,
                descriptor_pool,
                descriptor_layout,
                data,
                anisotropy_supported,
                max_anisotropy,
                vk::Filter::NEAREST,
                vk::SamplerAddressMode::CLAMP_TO_EDGE,
            )
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn from_data_filtered(
        device: &Device,
        instance: &Instance,
        physical_device: vk::PhysicalDevice,
        queue: vk::Queue,
        command_pool: vk::CommandPool,
        descriptor_pool: vk::DescriptorPool,
        descriptor_layout: vk::DescriptorSetLayout,
        data: &TextureData,
        anisotropy_supported: bool,
        max_anisotropy: f32,
        filter: vk::Filter,
        address_mode: vk::SamplerAddressMode,
    ) -> Result<Self, String> {
        unsafe {
            if data.width == 0 || data.height == 0 {
                return Err("texture has zero dimensions".to_string());
            }
            let expected = (data.width as usize)
                .checked_mul(data.height as usize)
                .and_then(|v| v.checked_mul(4))
                .ok_or_else(|| "texture dimensions overflow".to_string())?;
            if data.rgba.len() < expected {
                return Err("texture pixel data is too small".to_string());
            }

            let format = if data.srgb {
                vk::Format::R8G8B8A8_SRGB
            } else {
                vk::Format::R8G8B8A8_UNORM
            };
            let extent = vk::Extent3D {
                width: data.width,
                height: data.height,
                depth: 1,
            };

            let staging = GpuBuffer::new(
                device,
                instance,
                physical_device,
                &data.rgba,
                vk::BufferUsageFlags::TRANSFER_SRC,
            );

            let image_info = vk::ImageCreateInfo::default()
                .image_type(vk::ImageType::TYPE_2D)
                .format(format)
                .extent(extent)
                .mip_levels(1)
                .array_layers(1)
                .samples(vk::SampleCountFlags::TYPE_1)
                .tiling(vk::ImageTiling::OPTIMAL)
                .usage(vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED)
                .sharing_mode(vk::SharingMode::EXCLUSIVE)
                .initial_layout(vk::ImageLayout::UNDEFINED);
            let image = match device.create_image(&image_info, None) {
                Ok(image) => image,
                Err(err) => {
                    staging.destroy(device);
                    return Err(format!("create_image failed: {err:?}"));
                }
            };
            let requirements = device.get_image_memory_requirements(image);
            let memory_type = find_memory_type(
                &instance.get_physical_device_memory_properties(physical_device),
                requirements.memory_type_bits,
                vk::MemoryPropertyFlags::DEVICE_LOCAL,
            );
            let alloc_info = vk::MemoryAllocateInfo::default()
                .allocation_size(requirements.size)
                .memory_type_index(memory_type);
            let memory = match device.allocate_memory(&alloc_info, None) {
                Ok(memory) => memory,
                Err(err) => {
                    device.destroy_image(image, None);
                    staging.destroy(device);
                    return Err(format!("allocate_memory failed: {err:?}"));
                }
            };
            if let Err(err) = device.bind_image_memory(image, memory, 0) {
                device.free_memory(memory, None);
                device.destroy_image(image, None);
                staging.destroy(device);
                return Err(format!("bind_image_memory failed: {err:?}"));
            }

            let upload_result = upload_texture_commands(
                device,
                queue,
                command_pool,
                staging.buffer,
                image,
                extent,
            );
            staging.destroy(device);
            if let Err(err) = upload_result {
                device.destroy_image(image, None);
                device.free_memory(memory, None);
                return Err(err);
            }

            let range = vk::ImageSubresourceRange::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .base_mip_level(0)
                .level_count(1)
                .base_array_layer(0)
                .layer_count(1);
            let view_info = vk::ImageViewCreateInfo::default()
                .image(image)
                .view_type(vk::ImageViewType::TYPE_2D)
                .format(format)
                .subresource_range(range);
            let view = match device.create_image_view(&view_info, None) {
                Ok(view) => view,
                Err(err) => {
                    device.destroy_image(image, None);
                    device.free_memory(memory, None);
                    return Err(format!("create_image_view failed: {err:?}"));
                }
            };

            let anisotropy = filter == vk::Filter::LINEAR && anisotropy_supported && max_anisotropy > 1.0;
            let sampler_info = vk::SamplerCreateInfo::default()
                .mag_filter(filter)
                .min_filter(filter)
                .mipmap_mode(vk::SamplerMipmapMode::LINEAR)
                .address_mode_u(address_mode)
                .address_mode_v(address_mode)
                .address_mode_w(address_mode)
                .anisotropy_enable(anisotropy)
                .max_anisotropy(if anisotropy { max_anisotropy.min(16.0) } else { 1.0 })
                .min_lod(0.0)
                .max_lod(0.0)
                .border_color(vk::BorderColor::FLOAT_OPAQUE_BLACK);
            let sampler = match device.create_sampler(&sampler_info, None) {
                Ok(sampler) => sampler,
                Err(err) => {
                    device.destroy_image_view(view, None);
                    device.destroy_image(image, None);
                    device.free_memory(memory, None);
                    return Err(format!("create_sampler failed: {err:?}"));
                }
            };

            let layouts = [descriptor_layout];
            let set_info = vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(descriptor_pool)
                .set_layouts(&layouts);
            let descriptor_set = match device.allocate_descriptor_sets(&set_info) {
                Ok(mut sets) => sets
                    .pop()
                    .ok_or_else(|| "no texture descriptor set allocated".to_string()),
                Err(err) => Err(format!("allocate_descriptor_sets failed: {err:?}")),
            };
            let descriptor_set = match descriptor_set {
                Ok(set) => set,
                Err(err) => {
                    device.destroy_sampler(sampler, None);
                    device.destroy_image_view(view, None);
                    device.destroy_image(image, None);
                    device.free_memory(memory, None);
                    return Err(err);
                }
            };

            let image_info = [vk::DescriptorImageInfo::default()
                .sampler(sampler)
                .image_view(view)
                .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
            let write = vk::WriteDescriptorSet::default()
                .dst_set(descriptor_set)
                .dst_binding(0)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .image_info(&image_info);
            device.update_descriptor_sets(&[write], &[]);

            Ok(Self {
                image,
                memory,
                view,
                sampler,
                descriptor_set,
            })
        }
    }

    pub unsafe fn destroy(&self, device: &Device) {
        unsafe {
            device.destroy_sampler(self.sampler, None);
            device.destroy_image_view(self.view, None);
            device.destroy_image(self.image, None);
            device.free_memory(self.memory, None);
        }
    }
}

unsafe fn upload_texture_commands(
    device: &Device,
    queue: vk::Queue,
    command_pool: vk::CommandPool,
    staging_buffer: vk::Buffer,
    image: vk::Image,
    extent: vk::Extent3D,
) -> Result<(), String> {
    unsafe {
        let command_buffer = begin_single_time_commands(device, command_pool)?;
        let range = vk::ImageSubresourceRange::default()
            .aspect_mask(vk::ImageAspectFlags::COLOR)
            .base_mip_level(0)
            .level_count(1)
            .base_array_layer(0)
            .layer_count(1);

        let to_transfer = vk::ImageMemoryBarrier::default()
            .old_layout(vk::ImageLayout::UNDEFINED)
            .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .image(image)
            .subresource_range(range)
            .src_access_mask(vk::AccessFlags::empty())
            .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE);
        device.cmd_pipeline_barrier(
            command_buffer,
            vk::PipelineStageFlags::TOP_OF_PIPE,
            vk::PipelineStageFlags::TRANSFER,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &[to_transfer],
        );

        let subresource = vk::ImageSubresourceLayers::default()
            .aspect_mask(vk::ImageAspectFlags::COLOR)
            .mip_level(0)
            .base_array_layer(0)
            .layer_count(1);
        let copy_region = vk::BufferImageCopy::default()
            .buffer_offset(0)
            .buffer_row_length(0)
            .buffer_image_height(0)
            .image_subresource(subresource)
            .image_offset(vk::Offset3D { x: 0, y: 0, z: 0 })
            .image_extent(extent);
        device.cmd_copy_buffer_to_image(
            command_buffer,
            staging_buffer,
            image,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            &[copy_region],
        );

        let to_shader = vk::ImageMemoryBarrier::default()
            .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .image(image)
            .subresource_range(range)
            .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
            .dst_access_mask(vk::AccessFlags::SHADER_READ);
        device.cmd_pipeline_barrier(
            command_buffer,
            vk::PipelineStageFlags::TRANSFER,
            vk::PipelineStageFlags::FRAGMENT_SHADER,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &[to_shader],
        );

        end_single_time_commands(device, command_pool, queue, command_buffer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn procedural_textures_are_rgba() {
        let white = white_1x1();
        assert_eq!(white.width, 1);
        assert_eq!(white.rgba, vec![255, 255, 255, 255]);
        let checker = checkerboard(4, 2, [0, 0, 0, 255], [255, 255, 255, 255]);
        assert_eq!(checker.width, 4);
        assert_eq!(checker.rgba.len(), 4 * 4 * 4);
        assert_eq!(&checker.rgba[0..4], &[0, 0, 0, 255]);
        assert_eq!(&checker.rgba[(1 * 4 + 1) * 4..(1 * 4 + 1) * 4 + 4], &[0, 0, 0, 255]);
        assert_eq!(&checker.rgba[(2 * 4 + 1) * 4..(2 * 4 + 1) * 4 + 4], &[255, 255, 255, 255]);
    }

    #[test]
    fn bad_bytes_return_error() {
        assert!(load_texture_bytes(b"not an image").is_err());
    }
}
