use std::path::{Path, PathBuf};

use ash::{Device, vk};

use crate::core::read_shader_bytes;
use crate::renderer::buffers::{SkinnedVertex, Vertex};
use crate::renderer::debug_draw::DebugVertex;
use crate::renderer::hud::HudVertex;

pub const PUSH_CONSTANT_SIZE: u32 = 64;
pub const SHADOW_PUSH_CONSTANT_SIZE: u32 = 64;
pub const POST_PUSH_CONSTANT_SIZE: u32 = 32;
pub const HUD_PUSH_CONSTANT_SIZE: u32 = 8;
pub const DEBUG_PUSH_CONSTANT_SIZE: u32 = 64;

pub const CACHE_HEADER_SIZE: usize = 40;
const CACHE_MAGIC: [u8; 4] = *b"RGPC";
const CACHE_VERSION: u32 = 1;
const MAX_CACHE_BYTES: usize = 512 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CacheKey {
    pub vendor_id: u32,
    pub device_id: u32,
    pub pipeline_cache_uuid: [u8; 16],
}

/// Encode a pipeline cache file with a validating header.
pub fn encode_pipeline_cache_file(key: &CacheKey, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(CACHE_HEADER_SIZE + data.len());
    out.extend_from_slice(&CACHE_MAGIC);
    out.extend_from_slice(&CACHE_VERSION.to_le_bytes());
    out.extend_from_slice(&key.vendor_id.to_le_bytes());
    out.extend_from_slice(&key.device_id.to_le_bytes());
    out.extend_from_slice(&key.pipeline_cache_uuid);
    out.extend_from_slice(&(data.len() as u64).to_le_bytes());
    out.extend_from_slice(data);
    out
}

/// Decode and validate a pipeline cache file. Returns `None` on a bad magic,
/// version, driver/device change, or truncated/oversized data.
pub fn decode_pipeline_cache_file(bytes: &[u8], expected: &CacheKey) -> Option<Vec<u8>> {
    if bytes.len() < CACHE_HEADER_SIZE {
        return None;
    }
    if bytes[0..4] != CACHE_MAGIC {
        return None;
    }
    let read_u32 = |offset: usize| {
        u32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ])
    };
    let version = read_u32(4);
    if version != CACHE_VERSION {
        return None;
    }
    let vendor_id = read_u32(8);
    let device_id = read_u32(12);
    if vendor_id != expected.vendor_id || device_id != expected.device_id {
        return None;
    }
    let mut uuid = [0u8; 16];
    uuid.copy_from_slice(&bytes[16..32]);
    if uuid != expected.pipeline_cache_uuid {
        return None;
    }
    let len_bytes: [u8; 8] = bytes[32..40].try_into().ok()?;
    let data_len = u64::from_le_bytes(len_bytes) as usize;
    if data_len > MAX_CACHE_BYTES {
        return None;
    }
    if bytes.len() != CACHE_HEADER_SIZE.checked_add(data_len)? {
        return None;
    }
    Some(bytes[CACHE_HEADER_SIZE..].to_vec())
}

pub fn load_pipeline_cache_file(path: &Path, key: &CacheKey) -> Option<Vec<u8>> {
    let bytes = std::fs::read(path).ok()?;
    decode_pipeline_cache_file(&bytes, key)
}

/// Write the pipeline cache atomically (temp file + rename). Errors are
/// ignored so read-only cache directories are safe.
pub fn write_pipeline_cache_file(path: &Path, key: &CacheKey, data: &[u8]) {
    let encoded = encode_pipeline_cache_file(key, data);
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    let mut tmp_os = path.as_os_str().to_os_string();
    tmp_os.push(".tmp");
    let tmp = PathBuf::from(tmp_os);
    if std::fs::write(&tmp, &encoded).is_ok() && std::fs::rename(&tmp, path).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

fn read_spv(file_name: &str) -> Vec<u32> {
    let bytes = read_shader_bytes(file_name).unwrap_or_else(|err| {
        panic!("{err}. Run ./build_shaders.sh first.");
    });
    assert!(
        bytes.len() % 4 == 0,
        "SPIR-V size must be a multiple of 4 bytes"
    );
    bytes
        .chunks_exact(4)
        .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

pub struct Pipeline {
    pub cache: vk::PipelineCache,
    pub swapchain_render_pass: vk::RenderPass,
    pub hdr_render_pass: vk::RenderPass,
    pub shadow_render_pass: vk::RenderPass,
    pub bloom_render_pass: vk::RenderPass,
    pub scene_set_layout: vk::DescriptorSetLayout,
    pub material_set_layout: vk::DescriptorSetLayout,
    pub hud_font_set_layout: vk::DescriptorSetLayout,
    pub post_set_layout: vk::DescriptorSetLayout,
    pub bloom_set_layout: vk::DescriptorSetLayout,
    pub particle_set_layout: vk::DescriptorSetLayout,
    pub particle_depth_set_layout: vk::DescriptorSetLayout,
    pub scene_layout: vk::PipelineLayout,
    pub shadow_layout: vk::PipelineLayout,
    pub sky_layout: vk::PipelineLayout,
    pub post_layout: vk::PipelineLayout,
    pub bloom_layout: vk::PipelineLayout,
    pub hud_layout: vk::PipelineLayout,
    pub debug_layout: vk::PipelineLayout,
    pub particle_layout: vk::PipelineLayout,
    /// Indexed by `(blend as usize) | ((mask as usize) << 1) | ((double_sided as usize) << 2)`.
    pub standard: [vk::Pipeline; 8],
    /// Skinned variants (same fragment shader, dedicated skinned vertex layout).
    pub standard_skinned: [vk::Pipeline; 8],
    pub shadow: vk::Pipeline,
    pub shadow_double_sided: vk::Pipeline,
    pub shadow_skinned: vk::Pipeline,
    pub shadow_skinned_double_sided: vk::Pipeline,
    pub sky: vk::Pipeline,
    pub particle_compute: vk::Pipeline,
    pub particle_finalize: vk::Pipeline,
    pub particle_draw: vk::Pipeline,
    pub post: vk::Pipeline,
    pub bloom_downsample: vk::Pipeline,
    pub bloom_upsample: vk::Pipeline,
    pub hud: vk::Pipeline,
    pub debug_line: vk::Pipeline,
}

pub struct PipelineConfig {
    pub swapchain_format: vk::Format,
    pub hdr_format: vk::Format,
    pub depth_format: vk::Format,
    pub particle_workgroup_size: u32,
}

impl Pipeline {
    pub fn standard_pipeline(&self, blend: bool, mask: bool, double_sided: bool) -> vk::Pipeline {
        let index = (blend as usize) | ((mask as usize) << 1) | ((double_sided as usize) << 2);
        self.standard[index]
    }

    pub fn standard_skinned_pipeline(
        &self,
        blend: bool,
        mask: bool,
        double_sided: bool,
    ) -> vk::Pipeline {
        let index = (blend as usize) | ((mask as usize) << 1) | ((double_sided as usize) << 2);
        self.standard_skinned[index]
    }

    pub unsafe fn new(
        device: &Device,
        config: &PipelineConfig,
        initial_cache_data: Option<&[u8]>,
    ) -> Self {
        unsafe {
            let cache = match initial_cache_data {
                Some(data) if !data.is_empty() => device
                    .create_pipeline_cache(
                        &vk::PipelineCacheCreateInfo::default().initial_data(data),
                        None,
                    )
                    .unwrap_or_else(|_| {
                        device
                            .create_pipeline_cache(&vk::PipelineCacheCreateInfo::default(), None)
                            .expect("Failed to create pipeline cache")
                    }),
                _ => device
                    .create_pipeline_cache(&vk::PipelineCacheCreateInfo::default(), None)
                    .expect("Failed to create pipeline cache"),
            };

            let make_set_layout = |bindings: &[vk::DescriptorSetLayoutBinding]| {
                device
                    .create_descriptor_set_layout(
                        &vk::DescriptorSetLayoutCreateInfo::default().bindings(bindings),
                        None,
                    )
                    .expect("Failed to create descriptor set layout")
            };

            let scene_set_layout = make_set_layout(&[
                vk::DescriptorSetLayoutBinding::default()
                    .binding(0)
                    .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT),
                vk::DescriptorSetLayoutBinding::default()
                    .binding(1)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::VERTEX),
                vk::DescriptorSetLayoutBinding::default()
                    .binding(2)
                    .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::FRAGMENT),
                // Dynamic joint palette SSBO for skinned vertex shaders. The
                // binding range covers one 128-matrix slot; the dynamic offset
                // (aligned to minStorageBufferOffsetAlignment) selects a slot.
                vk::DescriptorSetLayoutBinding::default()
                    .binding(3)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER_DYNAMIC)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::VERTEX),
            ]);
            let material_bindings: Vec<_> = (0..5)
                .map(|binding| {
                    vk::DescriptorSetLayoutBinding::default()
                        .binding(binding)
                        .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                        .descriptor_count(1)
                        .stage_flags(vk::ShaderStageFlags::FRAGMENT)
                })
                .collect();
            let material_set_layout = make_set_layout(&material_bindings);
            let hud_font_set_layout = make_set_layout(&[vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT)]);
            let post_set_layout = make_set_layout(&[
                vk::DescriptorSetLayoutBinding::default()
                    .binding(0)
                    .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::FRAGMENT),
                vk::DescriptorSetLayoutBinding::default()
                    .binding(1)
                    .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::FRAGMENT),
            ]);
            let bloom_set_layout = make_set_layout(&[vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT)]);
            let particle_set_layout = make_set_layout(&[
                vk::DescriptorSetLayoutBinding::default()
                    .binding(0)
                    .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::COMPUTE | vk::ShaderStageFlags::VERTEX),
                vk::DescriptorSetLayoutBinding::default()
                    .binding(1)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::COMPUTE | vk::ShaderStageFlags::VERTEX),
                vk::DescriptorSetLayoutBinding::default()
                    .binding(2)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::COMPUTE | vk::ShaderStageFlags::VERTEX),
                vk::DescriptorSetLayoutBinding::default()
                    .binding(3)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::COMPUTE),
                vk::DescriptorSetLayoutBinding::default()
                    .binding(4)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::COMPUTE),
                vk::DescriptorSetLayoutBinding::default()
                    .binding(5)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::COMPUTE),
                vk::DescriptorSetLayoutBinding::default()
                    .binding(6)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::COMPUTE),
            ]);
            let particle_depth_set_layout =
                make_set_layout(&[vk::DescriptorSetLayoutBinding::default()
                    .binding(0)
                    .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::COMPUTE)]);

            let make_pipeline_layout = |set_layouts: &[vk::DescriptorSetLayout],
                                        push: Option<(vk::ShaderStageFlags, u32)>| {
                let ranges: Vec<vk::PushConstantRange> = push
                    .into_iter()
                    .map(|(stage_flags, size)| {
                        vk::PushConstantRange::default()
                            .stage_flags(stage_flags)
                            .offset(0)
                            .size(size)
                    })
                    .collect();
                device
                    .create_pipeline_layout(
                        &vk::PipelineLayoutCreateInfo::default()
                            .set_layouts(set_layouts)
                            .push_constant_ranges(&ranges),
                        None,
                    )
                    .expect("Failed to create pipeline layout")
            };
            let scene_layout = make_pipeline_layout(
                &[scene_set_layout, material_set_layout],
                Some((
                    vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                    PUSH_CONSTANT_SIZE,
                )),
            );
            let shadow_layout = make_pipeline_layout(
                &[scene_set_layout],
                Some((vk::ShaderStageFlags::VERTEX, SHADOW_PUSH_CONSTANT_SIZE)),
            );
            let sky_layout = make_pipeline_layout(&[scene_set_layout], None);
            let post_layout = make_pipeline_layout(
                &[post_set_layout],
                Some((vk::ShaderStageFlags::FRAGMENT, POST_PUSH_CONSTANT_SIZE)),
            );
            let bloom_layout = make_pipeline_layout(
                &[bloom_set_layout],
                Some((vk::ShaderStageFlags::FRAGMENT, POST_PUSH_CONSTANT_SIZE)),
            );
            let hud_layout = make_pipeline_layout(
                &[hud_font_set_layout],
                Some((vk::ShaderStageFlags::VERTEX, HUD_PUSH_CONSTANT_SIZE)),
            );
            let debug_layout = make_pipeline_layout(
                &[],
                Some((vk::ShaderStageFlags::VERTEX, DEBUG_PUSH_CONSTANT_SIZE)),
            );
            let particle_layout = make_pipeline_layout(
                &[particle_set_layout, particle_depth_set_layout],
                None,
            );

            let swapchain_render_pass = create_swapchain_render_pass(device, config.swapchain_format);
            let hdr_render_pass =
                create_hdr_render_pass(device, config.hdr_format, config.depth_format);
            let shadow_render_pass = create_shadow_render_pass(device, config.depth_format);
            let bloom_render_pass = create_bloom_render_pass(device, config.hdr_format);

            let standard_vert = read_spv("standard.vert.spv");
            let standard_frag = read_spv("standard.frag.spv");
            let standard_vert_module = device
                .create_shader_module(
                    &vk::ShaderModuleCreateInfo::default().code(&standard_vert),
                    None,
                )
                .unwrap();
            let standard_frag_module = device
                .create_shader_module(
                    &vk::ShaderModuleCreateInfo::default().code(&standard_frag),
                    None,
                )
                .unwrap();

            let binding = Vertex::binding_description();
            let attributes = Vertex::attribute_descriptions();
            let vertex_input = vk::PipelineVertexInputStateCreateInfo::default()
                .vertex_binding_descriptions(std::slice::from_ref(&binding))
                .vertex_attribute_descriptions(&attributes);
            let skinned_binding = SkinnedVertex::binding_description();
            let skinned_attributes = SkinnedVertex::attribute_descriptions();
            let skinned_vertex_input = vk::PipelineVertexInputStateCreateInfo::default()
                .vertex_binding_descriptions(std::slice::from_ref(&skinned_binding))
                .vertex_attribute_descriptions(&skinned_attributes);
            let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
                .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
            let viewport_state = vk::PipelineViewportStateCreateInfo::default()
                .viewport_count(1)
                .scissor_count(1);
            let multisampling = vk::PipelineMultisampleStateCreateInfo::default()
                .rasterization_samples(vk::SampleCountFlags::TYPE_1);
            let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
            let dynamic_state =
                vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);
            let color_write_mask = vk::ColorComponentFlags::R
                | vk::ColorComponentFlags::G
                | vk::ColorComponentFlags::B
                | vk::ColorComponentFlags::A;
            let opaque_attachment = vk::PipelineColorBlendAttachmentState::default()
                .color_write_mask(color_write_mask)
                .blend_enable(false);
            let opaque_blending = vk::PipelineColorBlendStateCreateInfo::default()
                .attachments(std::slice::from_ref(&opaque_attachment));
            let blend_attachment = vk::PipelineColorBlendAttachmentState::default()
                .color_write_mask(color_write_mask)
                .blend_enable(true)
                .src_color_blend_factor(vk::BlendFactor::SRC_ALPHA)
                .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
                .color_blend_op(vk::BlendOp::ADD)
                .src_alpha_blend_factor(vk::BlendFactor::ONE)
                .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
                .alpha_blend_op(vk::BlendOp::ADD);
            let blend_blending = vk::PipelineColorBlendStateCreateInfo::default()
                .attachments(std::slice::from_ref(&blend_attachment));
            let additive_attachment = vk::PipelineColorBlendAttachmentState::default()
                .color_write_mask(color_write_mask)
                .blend_enable(true)
                .src_color_blend_factor(vk::BlendFactor::ONE)
                .dst_color_blend_factor(vk::BlendFactor::ONE)
                .color_blend_op(vk::BlendOp::ADD)
                .src_alpha_blend_factor(vk::BlendFactor::ONE)
                .dst_alpha_blend_factor(vk::BlendFactor::ONE)
                .alpha_blend_op(vk::BlendOp::ADD);
            let additive_blending = vk::PipelineColorBlendStateCreateInfo::default()
                .attachments(std::slice::from_ref(&additive_attachment));
            let no_color_blending =
                vk::PipelineColorBlendStateCreateInfo::default().attachments(&[]);

            let depth_opaque = vk::PipelineDepthStencilStateCreateInfo::default()
                .depth_test_enable(true)
                .depth_write_enable(true)
                .depth_compare_op(vk::CompareOp::LESS)
                .min_depth_bounds(0.0)
                .max_depth_bounds(1.0);
            let depth_blend = vk::PipelineDepthStencilStateCreateInfo::default()
                .depth_test_enable(true)
                .depth_write_enable(false)
                .depth_compare_op(vk::CompareOp::LESS)
                .min_depth_bounds(0.0)
                .max_depth_bounds(1.0);
            let depth_disabled = vk::PipelineDepthStencilStateCreateInfo::default()
                .depth_test_enable(false)
                .depth_write_enable(false)
                .depth_compare_op(vk::CompareOp::ALWAYS)
                .min_depth_bounds(0.0)
                .max_depth_bounds(1.0);

            let standard_skinned_vert = read_spv("standard_skinned.vert.spv");
            let standard_skinned_vert_module = device
                .create_shader_module(
                    &vk::ShaderModuleCreateInfo::default().code(&standard_skinned_vert),
                    None,
                )
                .unwrap();

            let make_standard = |vertex_input: &vk::PipelineVertexInputStateCreateInfo,
                                 vert_module: vk::ShaderModule,
                                 blend: bool,
                                 mask: bool,
                                 double_sided: bool| {
                let rasterization = vk::PipelineRasterizationStateCreateInfo::default()
                    .polygon_mode(vk::PolygonMode::FILL)
                    .cull_mode(if double_sided {
                        vk::CullModeFlags::NONE
                    } else {
                        vk::CullModeFlags::BACK
                    })
                    .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
                    .line_width(1.0);
                let mask_value: u32 = if mask { 1 } else { 0 };
                let spec_entries = [vk::SpecializationMapEntry::default()
                    .constant_id(0)
                    .offset(0)
                    .size(4)];
                let spec_bytes = std::slice::from_raw_parts(
                    &mask_value as *const u32 as *const u8,
                    4,
                );
                let specialization = vk::SpecializationInfo::default()
                    .map_entries(&spec_entries)
                    .data(spec_bytes);
                let vert_stage = vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::VERTEX)
                    .module(vert_module)
                    .name(c"main");
                let frag_stage = vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::FRAGMENT)
                    .module(standard_frag_module)
                    .name(c"main")
                    .specialization_info(&specialization);
                let stages = [vert_stage, frag_stage];
                let info = vk::GraphicsPipelineCreateInfo::default()
                    .stages(&stages)
                    .vertex_input_state(vertex_input)
                    .input_assembly_state(&input_assembly)
                    .viewport_state(&viewport_state)
                    .rasterization_state(&rasterization)
                    .multisample_state(&multisampling)
                    .depth_stencil_state(if blend { &depth_blend } else { &depth_opaque })
                    .color_blend_state(if blend { &blend_blending } else { &opaque_blending })
                    .dynamic_state(&dynamic_state)
                    .layout(scene_layout)
                    .render_pass(hdr_render_pass)
                    .subpass(0);
                device
                    .create_graphics_pipelines(cache, &[info], None)
                    .unwrap_or_else(|(_, err)| {
                        panic!("Failed to create standard pipeline: {err:?}")
                    })[0]
            };

            let mut standard = [vk::Pipeline::null(); 8];
            let mut standard_skinned = [vk::Pipeline::null(); 8];
            for blend in [false, true] {
                for mask in [false, true] {
                    for double_sided in [false, true] {
                        let index = (blend as usize)
                            | ((mask as usize) << 1)
                            | ((double_sided as usize) << 2);
                        standard[index] =
                            make_standard(&vertex_input, standard_vert_module, blend, mask, double_sided);
                        standard_skinned[index] = make_standard(
                            &skinned_vertex_input,
                            standard_skinned_vert_module,
                            blend,
                            mask,
                            double_sided,
                        );
                    }
                }
            }
            device.destroy_shader_module(standard_vert_module, None);
            device.destroy_shader_module(standard_skinned_vert_module, None);
            device.destroy_shader_module(standard_frag_module, None);

            // Shadow pipelines (depth only, cull-back and double-sided).
            let shadow_vert = read_spv("shadow.vert.spv");
            let shadow_frag = read_spv("shadow.frag.spv");
            let shadow_vert_module = device
                .create_shader_module(
                    &vk::ShaderModuleCreateInfo::default().code(&shadow_vert),
                    None,
                )
                .unwrap();
            let shadow_frag_module = device
                .create_shader_module(
                    &vk::ShaderModuleCreateInfo::default().code(&shadow_frag),
                    None,
                )
                .unwrap();
            let shadow_skinned_vert = read_spv("shadow_skinned.vert.spv");
            let shadow_skinned_vert_module = device
                .create_shader_module(
                    &vk::ShaderModuleCreateInfo::default().code(&shadow_skinned_vert),
                    None,
                )
                .unwrap();
            let depth_shadow = vk::PipelineDepthStencilStateCreateInfo::default()
                .depth_test_enable(true)
                .depth_write_enable(true)
                .depth_compare_op(vk::CompareOp::LESS)
                .min_depth_bounds(0.0)
                .max_depth_bounds(1.0);
            let empty_vertex_input = vk::PipelineVertexInputStateCreateInfo::default();
            let make_shadow = |vertex_input: &vk::PipelineVertexInputStateCreateInfo,
                               vert_module: vk::ShaderModule,
                               cull_mode: vk::CullModeFlags| {
                let vert_stage = vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::VERTEX)
                    .module(vert_module)
                    .name(c"main");
                let frag_stage = vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::FRAGMENT)
                    .module(shadow_frag_module)
                    .name(c"main");
                let stages = [vert_stage, frag_stage];
                let rasterization = vk::PipelineRasterizationStateCreateInfo::default()
                    .polygon_mode(vk::PolygonMode::FILL)
                    .cull_mode(cull_mode)
                    .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
                    .line_width(1.0)
                    .depth_bias_enable(true)
                    .depth_bias_constant_factor(1.25)
                    .depth_bias_clamp(0.0)
                    .depth_bias_slope_factor(1.75);
                let info = vk::GraphicsPipelineCreateInfo::default()
                    .stages(&stages)
                    .vertex_input_state(vertex_input)
                    .input_assembly_state(&input_assembly)
                    .viewport_state(&viewport_state)
                    .rasterization_state(&rasterization)
                    .multisample_state(&multisampling)
                    .depth_stencil_state(&depth_shadow)
                    .color_blend_state(&no_color_blending)
                    .dynamic_state(&dynamic_state)
                    .layout(shadow_layout)
                    .render_pass(shadow_render_pass)
                    .subpass(0);
                device
                    .create_graphics_pipelines(cache, &[info], None)
                    .unwrap_or_else(|(_, err)| panic!("Failed to create shadow pipeline: {err:?}"))[0]
            };
            let shadow = make_shadow(
                &vertex_input,
                shadow_vert_module,
                vk::CullModeFlags::BACK,
            );
            let shadow_double_sided = make_shadow(
                &vertex_input,
                shadow_vert_module,
                vk::CullModeFlags::NONE,
            );
            let shadow_skinned = make_shadow(
                &skinned_vertex_input,
                shadow_skinned_vert_module,
                vk::CullModeFlags::BACK,
            );
            let shadow_skinned_double_sided = make_shadow(
                &skinned_vertex_input,
                shadow_skinned_vert_module,
                vk::CullModeFlags::NONE,
            );
            device.destroy_shader_module(shadow_vert_module, None);
            device.destroy_shader_module(shadow_skinned_vert_module, None);
            device.destroy_shader_module(shadow_frag_module, None);

            // Sky fullscreen triangle.
            let sky_vert = read_spv("sky.vert.spv");
            let sky_frag = read_spv("sky.frag.spv");
            let sky = create_fullscreen_vertex_pipeline(
                device,
                cache,
                &sky_vert,
                "sky.vert.spv",
                &sky_frag,
                "sky.frag.spv",
                hdr_render_pass,
                sky_layout,
                &depth_disabled,
                &opaque_blending,
                false,
            );

            // Particle compute, finalize and draw.
            let particle_sim = read_spv("particle_sim.comp.spv");
            let particle_sim_module = device
                .create_shader_module(
                    &vk::ShaderModuleCreateInfo::default().code(&particle_sim),
                    None,
                )
                .unwrap();
            let workgroup_size = config.particle_workgroup_size.max(1);
            let wg_entries = [vk::SpecializationMapEntry::default()
                .constant_id(0)
                .offset(0)
                .size(4)];
            let wg_bytes =
                std::slice::from_raw_parts(&workgroup_size as *const u32 as *const u8, 4);
            let wg_spec = vk::SpecializationInfo::default()
                .map_entries(&wg_entries)
                .data(wg_bytes);
            let sim_stage = vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::COMPUTE)
                .module(particle_sim_module)
                .name(c"main")
                .specialization_info(&wg_spec);
            let particle_compute = device
                .create_compute_pipelines(
                    cache,
                    &[vk::ComputePipelineCreateInfo::default()
                        .stage(sim_stage)
                        .layout(particle_layout)],
                    None,
                )
                .unwrap_or_else(|(_, err)| panic!("Failed to create particle compute pipeline: {err:?}"))[0];
            device.destroy_shader_module(particle_sim_module, None);

            let particle_finalize_spv = read_spv("particle_finalize.comp.spv");
            let particle_finalize_module = device
                .create_shader_module(
                    &vk::ShaderModuleCreateInfo::default().code(&particle_finalize_spv),
                    None,
                )
                .unwrap();
            let finalize_stage = vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::COMPUTE)
                .module(particle_finalize_module)
                .name(c"main");
            let particle_finalize = device
                .create_compute_pipelines(
                    cache,
                    &[vk::ComputePipelineCreateInfo::default()
                        .stage(finalize_stage)
                        .layout(particle_layout)],
                    None,
                )
                .unwrap_or_else(|(_, err)| panic!("Failed to create particle finalize pipeline: {err:?}"))[0];
            device.destroy_shader_module(particle_finalize_module, None);

            let particle_vert = read_spv("particle.vert.spv");
            let particle_frag = read_spv("particle.frag.spv");
            let particle_draw = create_fullscreen_vertex_pipeline(
                device,
                cache,
                &particle_vert,
                "particle.vert.spv",
                &particle_frag,
                "particle.frag.spv",
                hdr_render_pass,
                particle_layout,
                &depth_blend,
                &additive_blending,
                false,
            );

            // Post composite and bloom.
            let post_vert = read_spv("fullscreen.vert.spv");
            let bloom_down_frag = read_spv("bloom_downsample.frag.spv");
            let bloom_up_frag = read_spv("bloom_upsample.frag.spv");
            let post_frag = read_spv("post.frag.spv");
            let post = create_fullscreen_vertex_pipeline(
                device,
                cache,
                &post_vert,
                "fullscreen.vert.spv",
                &post_frag,
                "post.frag.spv",
                swapchain_render_pass,
                post_layout,
                &depth_disabled,
                &opaque_blending,
                false,
            );
            let bloom_downsample = create_fullscreen_vertex_pipeline(
                device,
                cache,
                &post_vert,
                "fullscreen.vert.spv",
                &bloom_down_frag,
                "bloom_downsample.frag.spv",
                bloom_render_pass,
                bloom_layout,
                &depth_disabled,
                &opaque_blending,
                false,
            );
            let bloom_upsample = create_fullscreen_vertex_pipeline(
                device,
                cache,
                &post_vert,
                "fullscreen.vert.spv",
                &bloom_up_frag,
                "bloom_upsample.frag.spv",
                bloom_render_pass,
                bloom_layout,
                &depth_disabled,
                &additive_blending,
                false,
            );

            // HUD overlay in the swapchain pass, after tone mapping.
            let hud_vert = read_spv("hud.vert.spv");
            let hud_frag = read_spv("hud.frag.spv");
            let hud_binding = HudVertex::binding_description();
            let hud_attributes = HudVertex::attribute_descriptions();
            let hud_vertex_input = vk::PipelineVertexInputStateCreateInfo::default()
                .vertex_binding_descriptions(std::slice::from_ref(&hud_binding))
                .vertex_attribute_descriptions(&hud_attributes);
            let hud_rasterization = vk::PipelineRasterizationStateCreateInfo::default()
                .polygon_mode(vk::PolygonMode::FILL)
                .cull_mode(vk::CullModeFlags::NONE)
                .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
                .line_width(1.0);
            let hud = create_vertex_pipeline(
                device,
                cache,
                &hud_vert,
                "hud.vert.spv",
                &hud_frag,
                "hud.frag.spv",
                swapchain_render_pass,
                hud_layout,
                &hud_vertex_input,
                &hud_rasterization,
                &depth_disabled,
                &blend_blending,
                vk::PrimitiveTopology::TRIANGLE_LIST,
            );

            // Debug line overlay: one LINE_LIST draw, depth off, swapchain pass.
            let debug_vert = read_spv("debug_line.vert.spv");
            let debug_frag = read_spv("debug_line.frag.spv");
            let debug_binding = DebugVertex::binding_description();
            let debug_attributes = DebugVertex::attribute_descriptions();
            let debug_vertex_input = vk::PipelineVertexInputStateCreateInfo::default()
                .vertex_binding_descriptions(std::slice::from_ref(&debug_binding))
                .vertex_attribute_descriptions(&debug_attributes);
            let debug_rasterization = vk::PipelineRasterizationStateCreateInfo::default()
                .polygon_mode(vk::PolygonMode::LINE)
                .cull_mode(vk::CullModeFlags::NONE)
                .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
                .line_width(1.0);
            let debug_line = create_vertex_pipeline(
                device,
                cache,
                &debug_vert,
                "debug_line.vert.spv",
                &debug_frag,
                "debug_line.frag.spv",
                swapchain_render_pass,
                debug_layout,
                &debug_vertex_input,
                &debug_rasterization,
                &depth_disabled,
                &blend_blending,
                vk::PrimitiveTopology::LINE_LIST,
            );
            let _ = empty_vertex_input;

            Self {
                cache,
                swapchain_render_pass,
                hdr_render_pass,
                shadow_render_pass,
                bloom_render_pass,
                scene_set_layout,
                material_set_layout,
                hud_font_set_layout,
                post_set_layout,
                bloom_set_layout,
                particle_set_layout,
                particle_depth_set_layout,
                scene_layout,
                shadow_layout,
                sky_layout,
                post_layout,
                bloom_layout,
                hud_layout,
                debug_layout,
                particle_layout,
                standard,
                standard_skinned,
                shadow,
                shadow_double_sided,
                shadow_skinned,
                shadow_skinned_double_sided,
                sky,
                particle_compute,
                particle_finalize,
                particle_draw,
                post,
                bloom_downsample,
                bloom_upsample,
                hud,
                debug_line,
            }
        }
    }

    pub unsafe fn save_cache_to_file(&self, device: &Device, path: &Path, key: &CacheKey) {
        unsafe {
            if let Ok(data) = device.get_pipeline_cache_data(self.cache) {
                write_pipeline_cache_file(path, key, &data);
            }
        }
    }

    pub unsafe fn destroy(&self, device: &Device) {
        unsafe {
            device.destroy_pipeline(self.debug_line, None);
            device.destroy_pipeline(self.hud, None);
            device.destroy_pipeline(self.bloom_upsample, None);
            device.destroy_pipeline(self.bloom_downsample, None);
            device.destroy_pipeline(self.post, None);
            device.destroy_pipeline(self.particle_draw, None);
            device.destroy_pipeline(self.particle_finalize, None);
            device.destroy_pipeline(self.particle_compute, None);
            device.destroy_pipeline(self.sky, None);
            device.destroy_pipeline(self.shadow_skinned_double_sided, None);
            device.destroy_pipeline(self.shadow_skinned, None);
            device.destroy_pipeline(self.shadow_double_sided, None);
            device.destroy_pipeline(self.shadow, None);
            for pipeline in self.standard_skinned {
                device.destroy_pipeline(pipeline, None);
            }
            for pipeline in self.standard {
                device.destroy_pipeline(pipeline, None);
            }
            device.destroy_pipeline_layout(self.particle_layout, None);
            device.destroy_pipeline_layout(self.debug_layout, None);
            device.destroy_pipeline_layout(self.hud_layout, None);
            device.destroy_pipeline_layout(self.bloom_layout, None);
            device.destroy_pipeline_layout(self.post_layout, None);
            device.destroy_pipeline_layout(self.sky_layout, None);
            device.destroy_pipeline_layout(self.shadow_layout, None);
            device.destroy_pipeline_layout(self.scene_layout, None);
            device.destroy_descriptor_set_layout(self.particle_depth_set_layout, None);
            device.destroy_descriptor_set_layout(self.particle_set_layout, None);
            device.destroy_descriptor_set_layout(self.bloom_set_layout, None);
            device.destroy_descriptor_set_layout(self.post_set_layout, None);
            device.destroy_descriptor_set_layout(self.hud_font_set_layout, None);
            device.destroy_descriptor_set_layout(self.material_set_layout, None);
            device.destroy_descriptor_set_layout(self.scene_set_layout, None);
            device.destroy_render_pass(self.bloom_render_pass, None);
            device.destroy_render_pass(self.shadow_render_pass, None);
            device.destroy_render_pass(self.hdr_render_pass, None);
            device.destroy_render_pass(self.swapchain_render_pass, None);
            device.destroy_pipeline_cache(self.cache, None);
        }
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn create_vertex_pipeline(
    device: &Device,
    cache: vk::PipelineCache,
    vert_spv: &[u32],
    vert_name: &str,
    frag_spv: &[u32],
    frag_name: &str,
    render_pass: vk::RenderPass,
    layout: vk::PipelineLayout,
    vertex_input: &vk::PipelineVertexInputStateCreateInfo,
    rasterization: &vk::PipelineRasterizationStateCreateInfo,
    depth_stencil: &vk::PipelineDepthStencilStateCreateInfo,
    color_blending: &vk::PipelineColorBlendStateCreateInfo,
    topology: vk::PrimitiveTopology,
) -> vk::Pipeline {
    unsafe {
        let vert_module = device
            .create_shader_module(
                &vk::ShaderModuleCreateInfo::default().code(vert_spv),
                None,
            )
            .unwrap_or_else(|err| panic!("Failed to create shader module {vert_name}: {err:?}"));
        let frag_module = device
            .create_shader_module(
                &vk::ShaderModuleCreateInfo::default().code(frag_spv),
                None,
            )
            .unwrap_or_else(|err| panic!("Failed to create shader module {frag_name}: {err:?}"));
        let stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(vert_module)
                .name(c"main"),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(frag_module)
                .name(c"main"),
        ];
        let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(topology);
        let viewport_state = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);
        let multisampling = vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic_state =
            vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);
        let info = vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .vertex_input_state(vertex_input)
            .input_assembly_state(&input_assembly)
            .viewport_state(&viewport_state)
            .rasterization_state(rasterization)
            .multisample_state(&multisampling)
            .depth_stencil_state(depth_stencil)
            .color_blend_state(color_blending)
            .dynamic_state(&dynamic_state)
            .layout(layout)
            .render_pass(render_pass)
            .subpass(0);
        let pipeline = device
            .create_graphics_pipelines(cache, &[info], None)
            .unwrap_or_else(|(_, err)| panic!("Failed to create pipeline {vert_name}/{frag_name}: {err:?}"))[0];
        device.destroy_shader_module(vert_module, None);
        device.destroy_shader_module(frag_module, None);
        pipeline
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn create_fullscreen_vertex_pipeline(
    device: &Device,
    cache: vk::PipelineCache,
    vert_spv: &[u32],
    vert_name: &str,
    frag_spv: &[u32],
    frag_name: &str,
    render_pass: vk::RenderPass,
    layout: vk::PipelineLayout,
    depth_stencil: &vk::PipelineDepthStencilStateCreateInfo,
    color_blending: &vk::PipelineColorBlendStateCreateInfo,
    _unused: bool,
) -> vk::Pipeline {
    unsafe {
        let vertex_input = vk::PipelineVertexInputStateCreateInfo::default();
        let rasterization = vk::PipelineRasterizationStateCreateInfo::default()
            .polygon_mode(vk::PolygonMode::FILL)
            .cull_mode(vk::CullModeFlags::NONE)
            .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
            .line_width(1.0);
        create_vertex_pipeline(
            device,
            cache,
            vert_spv,
            vert_name,
            frag_spv,
            frag_name,
            render_pass,
            layout,
            &vertex_input,
            &rasterization,
            depth_stencil,
            color_blending,
            vk::PrimitiveTopology::TRIANGLE_LIST,
        )
    }
}

fn create_swapchain_render_pass(device: &Device, format: vk::Format) -> vk::RenderPass {
    unsafe {
        let color = vk::AttachmentDescription::default()
            .format(format)
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::STORE)
            .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
            .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .final_layout(vk::ImageLayout::PRESENT_SRC_KHR);
        let color_ref = vk::AttachmentReference::default()
            .attachment(0)
            .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL);
        let subpass = vk::SubpassDescription::default()
            .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
            .color_attachments(std::slice::from_ref(&color_ref));
        let dependency = vk::SubpassDependency::default()
            .src_subpass(vk::SUBPASS_EXTERNAL)
            .dst_subpass(0)
            .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
            .dst_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
            .dst_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE);
        let attachments = [color];
        device
            .create_render_pass(
                &vk::RenderPassCreateInfo::default()
                    .attachments(&attachments)
                    .subpasses(std::slice::from_ref(&subpass))
                    .dependencies(std::slice::from_ref(&dependency)),
                None,
            )
            .expect("Failed to create swapchain render pass")
    }
}

fn create_hdr_render_pass(
    device: &Device,
    color_format: vk::Format,
    depth_format: vk::Format,
) -> vk::RenderPass {
    unsafe {
        let color = vk::AttachmentDescription::default()
            .format(color_format)
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::STORE)
            .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
            .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .final_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
        let depth = vk::AttachmentDescription::default()
            .format(depth_format)
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::STORE)
            .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
            .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
            .initial_layout(vk::ImageLayout::DEPTH_STENCIL_READ_ONLY_OPTIMAL)
            .final_layout(vk::ImageLayout::DEPTH_STENCIL_READ_ONLY_OPTIMAL);
        let color_ref = vk::AttachmentReference::default()
            .attachment(0)
            .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL);
        let depth_ref = vk::AttachmentReference::default()
            .attachment(1)
            .layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL);
        let subpass = vk::SubpassDescription::default()
            .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
            .color_attachments(std::slice::from_ref(&color_ref))
            .depth_stencil_attachment(&depth_ref);
        let dependency = vk::SubpassDependency::default()
            .src_subpass(vk::SUBPASS_EXTERNAL)
            .dst_subpass(0)
            .src_stage_mask(
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                    | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
                    | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
            )
            .dst_stage_mask(
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                    | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
                    | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
            )
            .dst_access_mask(
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                    | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
            );
        let attachments = [color, depth];
        device
            .create_render_pass(
                &vk::RenderPassCreateInfo::default()
                    .attachments(&attachments)
                    .subpasses(std::slice::from_ref(&subpass))
                    .dependencies(std::slice::from_ref(&dependency)),
                None,
            )
            .expect("Failed to create HDR render pass")
    }
}

fn create_shadow_render_pass(device: &Device, depth_format: vk::Format) -> vk::RenderPass {
    unsafe {
        let depth = vk::AttachmentDescription::default()
            .format(depth_format)
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::STORE)
            .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
            .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
            .initial_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
            .final_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
        let depth_ref = vk::AttachmentReference::default()
            .attachment(0)
            .layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL);
        let subpass = vk::SubpassDescription::default()
            .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
            .depth_stencil_attachment(&depth_ref);
        let dependency = vk::SubpassDependency::default()
            .src_subpass(vk::SUBPASS_EXTERNAL)
            .dst_subpass(0)
            .src_stage_mask(
                vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
                    | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
            )
            .dst_stage_mask(
                vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
                    | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
            )
            .dst_access_mask(vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE);
        let attachments = [depth];
        device
            .create_render_pass(
                &vk::RenderPassCreateInfo::default()
                    .attachments(&attachments)
                    .subpasses(std::slice::from_ref(&subpass))
                    .dependencies(std::slice::from_ref(&dependency)),
                None,
            )
            .expect("Failed to create shadow render pass")
    }
}

fn create_bloom_render_pass(device: &Device, format: vk::Format) -> vk::RenderPass {
    unsafe {
        let color = vk::AttachmentDescription::default()
            .format(format)
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(vk::AttachmentLoadOp::LOAD)
            .store_op(vk::AttachmentStoreOp::STORE)
            .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
            .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
            .initial_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
            .final_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
        let color_ref = vk::AttachmentReference::default()
            .attachment(0)
            .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL);
        let subpass = vk::SubpassDescription::default()
            .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
            .color_attachments(std::slice::from_ref(&color_ref));
        let dependency = vk::SubpassDependency::default()
            .src_subpass(vk::SUBPASS_EXTERNAL)
            .dst_subpass(0)
            .src_stage_mask(
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                    | vk::PipelineStageFlags::FRAGMENT_SHADER,
            )
            .dst_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
            .src_access_mask(
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE | vk::AccessFlags::SHADER_READ,
            )
            .dst_access_mask(
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                    | vk::AccessFlags::COLOR_ATTACHMENT_READ,
            );
        let attachments = [color];
        device
            .create_render_pass(
                &vk::RenderPassCreateInfo::default()
                    .attachments(&attachments)
                    .subpasses(std::slice::from_ref(&subpass))
                    .dependencies(std::slice::from_ref(&dependency)),
                None,
            )
            .expect("Failed to create bloom render pass")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> CacheKey {
        CacheKey {
            vendor_id: 0x1002,
            device_id: 0x73bf,
            pipeline_cache_uuid: [7u8; 16],
        }
    }

    #[test]
    fn pipeline_cache_roundtrips_and_rejects_bad_data() {
        let key = key();
        let encoded = encode_pipeline_cache_file(&key, b"driver-cache-bytes");
        assert_eq!(encode_pipeline_cache_file(&key, b"driver-cache-bytes").len(), CACHE_HEADER_SIZE + 18);
        assert_eq!(
            decode_pipeline_cache_file(&encoded, &key).as_deref(),
            Some(&b"driver-cache-bytes"[..])
        );
        assert!(decode_pipeline_cache_file(b"short", &key).is_none());
        let mut corrupt = encoded.clone();
        corrupt[0] = b'X';
        assert!(decode_pipeline_cache_file(&corrupt, &key).is_none());
        let mut truncated = encoded.clone();
        truncated.pop();
        assert!(decode_pipeline_cache_file(&truncated, &key).is_none());
        let mut other_key = key;
        other_key.device_id = 1;
        assert!(decode_pipeline_cache_file(&encoded, &other_key).is_none());
        other_key = key;
        other_key.pipeline_cache_uuid = [0u8; 16];
        assert!(decode_pipeline_cache_file(&encoded, &other_key).is_none());
    }

    #[test]
    fn pipeline_cache_write_ignores_read_only_or_missing_dirs() {
        let key = key();
        let dir = std::env::temp_dir().join(format!(
            "rage_cache_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let path = dir.join("rage_pipeline.cache");
        write_pipeline_cache_file(&path, &key, b"abc");
        assert_eq!(
            load_pipeline_cache_file(&path, &key).as_deref(),
            Some(&b"abc"[..])
        );
        // Writing to a path under a file fails quietly.
        let file_path = dir.join("blocker");
        std::fs::write(&file_path, b"x").unwrap();
        write_pipeline_cache_file(&file_path.join("child.cache"), &key, b"abc");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
