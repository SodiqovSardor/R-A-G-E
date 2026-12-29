pub mod buffers;
pub mod camera;
pub mod config;
pub mod debug_draw;
pub mod frustum;
pub mod hud;
pub mod particles;
pub mod pipeline;
pub mod post;
pub mod shadow;
pub mod swapchain;
pub mod vulkan_context;

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

use ash::{Device, vk};
use glam::{Mat4, Vec3};
use winit::window::Window;

use crate::assets::animation::{MAX_JOINTS_PER_SKIN, SkinnedRigData};
use crate::assets::mesh::{self, LoadedMaterial};
use crate::assets::texture::{self, GpuTexture, TextureData};
use crate::core::{asset_path, cache_path};
use crate::input::Input;
use crate::physics::Aabb;
use crate::renderer::buffers::{
    GpuBuffer, GpuMesh, MeshData, SkinnedMeshData, StagingBuffer, cube_mesh, plane_mesh,
    uv_sphere_mesh,
};
use crate::renderer::camera::Camera;
use crate::renderer::config::{
    HdrFormatChoice, RenderConfig, RenderPreset, Telemetry, choose_depth_format,
    choose_hdr_format,
};
use crate::renderer::debug_draw::{DebugDraw, DebugPushConstants, MAX_DEBUG_VERTICES};
use crate::renderer::frustum::Frustum;
use crate::renderer::hud::{Hud, HudPushConstants, HudVertex, MAX_HUD_QUADS, VERTICES_PER_QUAD};
use crate::renderer::particles::{Emitter, ParticleSystem};
use crate::renderer::pipeline::{CacheKey, Pipeline, PipelineConfig, load_pipeline_cache_file};
use crate::renderer::post::{BloomChain, HdrTarget, MAX_BLOOM_MIPS};
use crate::renderer::shadow::{
    ShadowTarget, directional_shadow_view_proj, shadow_uv_texel, SHADOW_CASTER_PADDING,
};
use crate::renderer::swapchain::{Swapchain, choose_surface_format, is_srgb_format};
use crate::renderer::vulkan_context::VulkanContext;
use crate::scene::entity::{
    Entity, MaterialOverride, MESH_KEY_CUBE, MESH_KEY_PLANE, MESH_KEY_SPHERE,
};
use crate::scene::world::{EnvironmentSettings, PointLight, World};

pub const CUBE_MESH: usize = 0;
pub const SPHERE_MESH: usize = 1;
pub const PLANE_MESH: usize = 2;
pub const MAX_FRAMES_IN_FLIGHT: usize = 2;
/// Maximum point lights uploadable per frame (matches `PointLightData[8]` in the shaders).
pub const MAX_POINT_LIGHTS: usize = 8;
pub const INSTANCE_STRESS_COUNT: usize = 20 * 16 * 16;
/// User-addressable skin palette slots (index 0..MAX_SKIN_SLOTS). One extra
/// identity slot is reserved for unbound/fallback skinned draws.
pub const MAX_SKIN_SLOTS: usize = 32;
const SKIN_IDENTITY_SLOT: usize = MAX_SKIN_SLOTS;
const TOTAL_SKIN_SLOTS: usize = MAX_SKIN_SLOTS + 1;
const SHADOW_HALF_EXTENT: f32 = 22.0;
const BLOOM_STRENGTH: f32 = 0.12;

const TEX_WHITE_SRGB: usize = 0;
const TEX_FLAT_NORMAL: usize = 1;
const TEX_DEFAULT_MR: usize = 2;
const TEX_WHITE_EMISSIVE: usize = 3;
const TEX_WHITE_OCCLUSION: usize = 4;
const TEX_CHECKER: usize = 5;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct PushConstants {
    pub base_color: [f32; 4],
    pub emissive_unlit: [f32; 4],
    pub surface_params: [f32; 4],
    pub extra: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct InstanceData {
    pub model: Mat4,
    pub tint: [f32; 4],
    /// x metallic override (< 0 keeps material), y roughness override (< 0 keeps
    /// material), z emissive override flag, w unused.
    pub surface_override: [f32; 4],
    /// Linear HDR emissive override when `surface_override.z > 0.5`.
    pub emissive_override: [f32; 4],
}

/// Align `value` up to a power-of-two alignment (0/1 means no padding).
pub fn align_up(value: usize, alignment: usize) -> usize {
    let alignment = alignment.max(1);
    let remainder = value % alignment;
    if remainder == 0 {
        value
    } else {
        value + (alignment - remainder)
    }
}

fn identity_palette_bytes() -> Vec<u8> {
    let identity = [Mat4::IDENTITY; MAX_JOINTS_PER_SKIN];
    unsafe {
        std::slice::from_raw_parts(
            identity.as_ptr() as *const u8,
            std::mem::size_of_val(&identity),
        )
        .to_vec()
    }
}

/// Convert an optional entity material override into the two instance columns.
/// Negative values mean "keep the mesh material value".
fn material_override_columns(
    material_override: Option<MaterialOverride>,
) -> ([f32; 4], [f32; 4]) {
    let Some(override_) = material_override else {
        return ([-1.0, -1.0, 0.0, 0.0], [0.0; 4]);
    };
    let metallic = override_
        .metallic
        .filter(|value| value.is_finite())
        .unwrap_or(-1.0);
    let roughness = override_
        .roughness
        .filter(|value| value.is_finite())
        .unwrap_or(-1.0);
    let emissive = override_
        .emissive
        .filter(|rgb| rgb.iter().all(|value| value.is_finite()));
    (
        [
            metallic,
            roughness,
            if emissive.is_some() { 1.0 } else { 0.0 },
            0.0,
        ],
        emissive
            .map(|rgb| [rgb[0], rgb[1], rgb[2], 0.0])
            .unwrap_or([0.0; 4]),
    )
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ShadowPushConstants {
    pub light_view_proj: Mat4,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct PostPushConstants {
    pub params: [f32; 4],
    /// x enabled, y inverse width, z inverse height, w unused.
    pub fxaa: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct PointLightUniform {
    pub pos_radius: [f32; 4],
    pub color_intensity: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct SceneUbo {
    pub view_proj: Mat4,
    pub inv_view_proj: Mat4,
    pub shadow_view_proj: Mat4,
    pub camera_pos: [f32; 4],
    pub sun_dir_intensity: [f32; 4],
    pub sun_color: [f32; 4],
    pub ambient_color: [f32; 4],
    pub fog_color_enabled: [f32; 4],
    pub fog_params: [f32; 4],
    pub light_count: [i32; 4],
    pub shadow_params: [f32; 4],
    pub sky_params: [f32; 4],
    pub point_lights: [PointLightUniform; MAX_POINT_LIGHTS],
}

impl Default for SceneUbo {
    fn default() -> Self {
        Self {
            view_proj: Mat4::IDENTITY,
            inv_view_proj: Mat4::IDENTITY,
            shadow_view_proj: Mat4::IDENTITY,
            camera_pos: [0.0; 4],
            sun_dir_intensity: [0.0, 1.0, 0.0, 0.0],
            sun_color: [1.0, 1.0, 1.0, 1.0],
            ambient_color: [0.2, 0.2, 0.2, 0.35],
            fog_color_enabled: [0.0; 4],
            fog_params: [0.0; 4],
            light_count: [0; 4],
            shadow_params: [0.0, 0.0, 0.0, 0.0],
            sky_params: [0.0; 4],
            point_lights: [PointLightUniform::default(); MAX_POINT_LIGHTS],
        }
    }
}

#[derive(Clone, Debug)]
pub struct Material {
    pub base_color: [f32; 4],
    pub emissive: [f32; 3],
    pub metallic: f32,
    pub roughness: f32,
    pub normal_scale: f32,
    pub occlusion_strength: f32,
    pub unlit: bool,
    pub blend: bool,
    pub mask: bool,
    pub alpha_cutoff: f32,
    pub double_sided: bool,
    pub descriptor_set: vk::DescriptorSet,
}

impl Material {
    pub fn push_constants(&self) -> PushConstants {
        PushConstants {
            base_color: self.base_color,
            emissive_unlit: [
                self.emissive[0],
                self.emissive[1],
                self.emissive[2],
                if self.unlit { 1.0 } else { 0.0 },
            ],
            surface_params: [
                self.metallic,
                self.roughness,
                self.normal_scale,
                self.occlusion_strength,
            ],
            extra: [self.alpha_cutoff, 0.0, 0.0, 0.0],
        }
    }
}

struct FrameResources {
    command_buffer: vk::CommandBuffer,
    in_flight: vk::Fence,
    image_available: vk::Semaphore,
    scene_ubo: GpuBuffer,
    scene_set: vk::DescriptorSet,
    instance_buffer: GpuBuffer,
    instance_capacity: usize,
    joint_palette_buffer: GpuBuffer,
    hud_vertex_buffer: GpuBuffer,
    debug_vertex_buffer: GpuBuffer,
}

struct DrawItem {
    mesh_id: usize,
    material_index: usize,
    model: Mat4,
    tint: [f32; 4],
    surface_override: [f32; 4],
    emissive_override: [f32; 4],
    /// Resolved palette slot when this is a skinned mesh; `None` = static path.
    skin_slot: Option<usize>,
}

struct DrawBatch {
    pipeline_key: (bool, bool, bool),
    material_index: usize,
    mesh_id: usize,
    base_instance: u32,
    count: u32,
    push: PushConstants,
    skin_slot: Option<usize>,
}

struct ShadowBatch {
    double_sided: bool,
    mesh_id: usize,
    base_instance: u32,
    count: u32,
    skin_slot: Option<usize>,
}

struct ShadowItem {
    double_sided: bool,
    mesh_id: usize,
    model: Mat4,
    tint: [f32; 4],
    skin_slot: Option<usize>,
}

pub fn draw_sort_key(pipeline_key: (bool, bool, bool), material: usize, mesh: usize) -> (u8, usize, usize) {
    // Tuple order is (blend, alpha_mask, double_sided). Blend sorts last.
    let pipeline = (pipeline_key.1 as u8)
        | ((pipeline_key.2 as u8) << 1)
        | ((pipeline_key.0 as u8) << 2);
    (pipeline, material, mesh)
}

fn update_material_set(
    device: &Device,
    descriptor_set: vk::DescriptorSet,
    textures: &[GpuTexture],
    indices: [usize; 5],
) {
    let fallback = |idx: usize| -> usize { idx.min(textures.len().saturating_sub(1)) };
    let image_infos = [
        textures[fallback(indices[0])].descriptor_info(),
        textures[fallback(indices[1])].descriptor_info(),
        textures[fallback(indices[2])].descriptor_info(),
        textures[fallback(indices[3])].descriptor_info(),
        textures[fallback(indices[4])].descriptor_info(),
    ];
    let writes: Vec<vk::WriteDescriptorSet> = (0..5)
        .map(|binding| {
            vk::WriteDescriptorSet::default()
                .dst_set(descriptor_set)
                .dst_binding(binding as u32)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .image_info(std::slice::from_ref(&image_infos[binding]))
        })
        .collect();
    unsafe {
        device.update_descriptor_sets(&writes, &[]);
    }
}

fn allocate_material_set(
    device: &Device,
    pool: vk::DescriptorPool,
    layout: vk::DescriptorSetLayout,
    textures: &[GpuTexture],
    indices: [usize; 5],
) -> vk::DescriptorSet {
    unsafe {
        let layouts = [layout];
        let set = device
            .allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(pool)
                    .set_layouts(&layouts),
            )
            .expect("Failed to allocate material descriptor set")[0];
        update_material_set(device, set, textures, indices);
        set
    }
}

fn update_post_set(
    device: &Device,
    descriptor_set: vk::DescriptorSet,
    sampler: vk::Sampler,
    hdr_view: vk::ImageView,
    bloom_view: vk::ImageView,
) {
    let image_infos = [
        vk::DescriptorImageInfo::default()
            .sampler(sampler)
            .image_view(hdr_view)
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL),
        vk::DescriptorImageInfo::default()
            .sampler(sampler)
            .image_view(bloom_view)
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL),
    ];
    let writes = [
        vk::WriteDescriptorSet::default()
            .dst_set(descriptor_set)
            .dst_binding(0)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .descriptor_count(1)
            .image_info(std::slice::from_ref(&image_infos[0])),
        vk::WriteDescriptorSet::default()
            .dst_set(descriptor_set)
            .dst_binding(1)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .descriptor_count(1)
            .image_info(std::slice::from_ref(&image_infos[1])),
    ];
    unsafe {
        device.update_descriptor_sets(&writes, &[]);
    }
}

#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_arguments)]
fn update_scene_set(
    device: &Device,
    descriptor_set: vk::DescriptorSet,
    ubo_buffer: vk::Buffer,
    instance_buffer: vk::Buffer,
    instance_size: vk::DeviceSize,
    joint_palette_buffer: vk::Buffer,
    joint_palette_slot_size: vk::DeviceSize,
    shadow_view: vk::ImageView,
    depth_sampler: vk::Sampler,
) {
    let ubo_info = [vk::DescriptorBufferInfo::default()
        .buffer(ubo_buffer)
        .offset(0)
        .range(std::mem::size_of::<SceneUbo>() as vk::DeviceSize)];
    let instance_info = [vk::DescriptorBufferInfo::default()
        .buffer(instance_buffer)
        .offset(0)
        .range(instance_size.max(1))];
    let image_info = [vk::DescriptorImageInfo::default()
        .sampler(depth_sampler)
        .image_view(shadow_view)
        .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
    let palette_info = [vk::DescriptorBufferInfo::default()
        .buffer(joint_palette_buffer)
        .offset(0)
        .range(joint_palette_slot_size.max(1))];
    let writes = [
        vk::WriteDescriptorSet::default()
            .dst_set(descriptor_set)
            .dst_binding(0)
            .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
            .descriptor_count(1)
            .buffer_info(std::slice::from_ref(&ubo_info[0])),
        vk::WriteDescriptorSet::default()
            .dst_set(descriptor_set)
            .dst_binding(1)
            .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
            .descriptor_count(1)
            .buffer_info(std::slice::from_ref(&instance_info[0])),
        vk::WriteDescriptorSet::default()
            .dst_set(descriptor_set)
            .dst_binding(2)
            .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .descriptor_count(1)
            .image_info(std::slice::from_ref(&image_info[0])),
        vk::WriteDescriptorSet::default()
            .dst_set(descriptor_set)
            .dst_binding(3)
            .descriptor_type(vk::DescriptorType::STORAGE_BUFFER_DYNAMIC)
            .descriptor_count(1)
            .buffer_info(std::slice::from_ref(&palette_info[0])),
    ];
    unsafe {
        device.update_descriptor_sets(&writes, &[]);
    }
}

pub struct Renderer {
    context: VulkanContext,
    swapchain: Swapchain,
    pipeline: Pipeline,
    command_pool: vk::CommandPool,
    frames: Vec<FrameResources>,
    render_finished: Vec<vk::Semaphore>,
    frame_cursor: usize,
    window_size: (u32, u32),
    surface_format: vk::SurfaceFormatKHR,
    swapchain_is_srgb: bool,
    depth_format: vk::Format,
    hdr_format: HdrFormatChoice,
    hdr_targets: Vec<HdrTarget>,
    bloom_chains: Vec<BloomChain>,
    shadow_targets: Vec<ShadowTarget>,
    shadow_enabled: bool,
    shadow_override: Option<u32>,
    bloom_override: Option<u32>,
    fxaa_override: Option<bool>,
    post_sets: Vec<vk::DescriptorSet>,
    depth_sampler: vk::Sampler,
    descriptor_pool: vk::DescriptorPool,
    staging: StagingBuffer,
    pipeline_cache_key: CacheKey,
    pipeline_cache_path: PathBuf,
    camera: Camera,
    meshes: Vec<GpuMesh>,
    mesh_materials: Vec<usize>,
    materials: Vec<Material>,
    textures: Vec<GpuTexture>,
    mesh_keys: HashMap<String, usize>,
    mesh_key_ids: HashMap<usize, String>,
    mesh_groups: HashMap<String, Vec<usize>>,
    mesh_bounds: HashMap<String, Aabb>,
    /// Conservative skinned culling radius (mesh-local) per mesh id.
    mesh_skinned_reach: Vec<Option<f32>>,
    /// Skeleton + clips for glTF skinned meshes, aligned with `meshes`.
    mesh_rigs: Vec<Option<SkinnedRigData>>,
    /// CPU-side joint palettes per user slot (padded to MAX_JOINTS_PER_SKIN).
    skin_palettes: Vec<Option<Vec<Mat4>>>,
    skin_slot_stride: usize,
    skin_warning_emitted: bool,
    hud: Hud,
    debug_draw: DebugDraw,
    hud_font: GpuTexture,
    hud_font_set: vk::DescriptorSet,
    particles: ParticleSystem,
    config: RenderConfig,
    telemetry: Telemetry,
    stress_test_enabled: bool,
    stress_phase: f32,
    model_mesh_ids: Vec<usize>,
    model_scale: f32,
    model_base_y: f32,
    last_draw_time: Option<Instant>,
    particle_dt_accum: [f32; 2],
    depth_collision_valid: [bool; 2],
}

impl Renderer {
    pub fn new(window: &Window) -> Self {
        unsafe {
            let context = VulkanContext::new(window);
            println!("Vulkan context ready");
            let size = window.inner_size();
            let window_size = (size.width, size.height);
            let width = size.width.max(1);
            let height = size.height.max(1);

            let surface_format = choose_surface_format(
                &context.surface_loader,
                context.physical_device,
                context.surface,
            );
            let depth_format = choose_depth_format(&context.instance, context.physical_device);
            let hdr_format = choose_hdr_format(&context.instance, context.physical_device);
            let swapchain_is_srgb = is_srgb_format(surface_format.format);
            println!(
                "Render formats: swapchain {:?}, depth {:?}, HDR {:?} (linear bloom filter: {})",
                surface_format.format, depth_format, hdr_format.format, hdr_format.linear_filter
            );

            let config = RenderConfig::default().sanitized();
            let workgroup_size = 256
                .min(context.limits.max_compute_work_group_invocations)
                .max(1);
            let workgroup_size = workgroup_size.min(1024);

            let props = context
                .instance
                .get_physical_device_properties(context.physical_device);
            let mut uuid = [0u8; 16];
            uuid.copy_from_slice(&props.pipeline_cache_uuid);
            let pipeline_cache_key = CacheKey {
                vendor_id: props.vendor_id,
                device_id: props.device_id,
                pipeline_cache_uuid: uuid,
            };
            let pipeline_cache_path = cache_path("rage_pipeline.cache");
            let initial_cache = load_pipeline_cache_file(&pipeline_cache_path, &pipeline_cache_key);

            let device = &context.device;
            let instance = &context.instance;
            let physical_device = context.physical_device;
            let queue = context.queue;

            let pipeline = Pipeline::new(
                device,
                &PipelineConfig {
                    swapchain_format: surface_format.format,
                    hdr_format: hdr_format.format,
                    depth_format,
                    particle_workgroup_size: workgroup_size,
                },
                initial_cache.as_deref(),
            );

            let pool_sizes = [
                vk::DescriptorPoolSize {
                    ty: vk::DescriptorType::UNIFORM_BUFFER,
                    descriptor_count: 32,
                },
                vk::DescriptorPoolSize {
                    ty: vk::DescriptorType::STORAGE_BUFFER,
                    descriptor_count: 64,
                },
                vk::DescriptorPoolSize {
                    ty: vk::DescriptorType::STORAGE_BUFFER_DYNAMIC,
                    descriptor_count: 16,
                },
                vk::DescriptorPoolSize {
                    ty: vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                    descriptor_count: 2048,
                },
            ];
            let palette_alignment = context
                .limits
                .min_storage_buffer_offset_alignment
                .max(1) as usize;
            let skin_slot_stride = align_up(MAX_JOINTS_PER_SKIN * 64, palette_alignment);
            let descriptor_pool = device
                .create_descriptor_pool(
                    &vk::DescriptorPoolCreateInfo::default()
                        .flags(vk::DescriptorPoolCreateFlags::FREE_DESCRIPTOR_SET)
                        .max_sets(1024)
                        .pool_sizes(&pool_sizes),
                    None,
                )
                .expect("Failed to create descriptor pool");

            let command_pool = device
                .create_command_pool(
                    &vk::CommandPoolCreateInfo::default()
                        .queue_family_index(context.queue_family_index)
                        .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER),
                    None,
                )
                .expect("Failed to create command pool");

            let depth_sampler = device
                .create_sampler(
                    &vk::SamplerCreateInfo::default()
                        .mag_filter(vk::Filter::NEAREST)
                        .min_filter(vk::Filter::NEAREST)
                        .mipmap_mode(vk::SamplerMipmapMode::NEAREST)
                        .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                        .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                        .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                        .anisotropy_enable(false)
                        .min_lod(0.0)
                        .max_lod(0.0)
                        .compare_enable(false),
                    None,
                )
                .expect("Failed to create depth sampler");

            let mut staging = StagingBuffer::new(
                device,
                instance,
                physical_device,
                256 * 1024,
            );

            let swapchain = Swapchain::new(
                instance,
                device,
                physical_device,
                &context.surface_loader,
                context.surface,
                width,
                height,
                surface_format,
                pipeline.swapchain_render_pass,
                vk::SwapchainKHR::null(),
            );
            let sem_info = vk::SemaphoreCreateInfo::default();
            let render_finished: Vec<vk::Semaphore> = (0..swapchain.images.len())
                .map(|_| device.create_semaphore(&sem_info, None).unwrap())
                .collect();

            let initial_shadow = if config.shadow_resolution == 0 {
                0
            } else {
                config.shadow_resolution
            };
            let mut shadow_targets = Vec::with_capacity(MAX_FRAMES_IN_FLIGHT);
            for _ in 0..MAX_FRAMES_IN_FLIGHT {
                shadow_targets.push(ShadowTarget::new(
                    device,
                    instance,
                    physical_device,
                    queue,
                    command_pool,
                    depth_format,
                    initial_shadow,
                    pipeline.shadow_render_pass,
                ));
            }

            let mut hdr_targets = Vec::with_capacity(MAX_FRAMES_IN_FLIGHT);
            let mut bloom_chains = Vec::with_capacity(MAX_FRAMES_IN_FLIGHT);
            for _ in 0..MAX_FRAMES_IN_FLIGHT {
                let hdr = HdrTarget::new(
                    device,
                    instance,
                    physical_device,
                    queue,
                    command_pool,
                    hdr_format.format,
                    depth_format,
                    swapchain.extent,
                    pipeline.hdr_render_pass,
                );
                let bloom = BloomChain::new(
                    device,
                    instance,
                    physical_device,
                    queue,
                    command_pool,
                    descriptor_pool,
                    pipeline.bloom_set_layout,
                    hdr_format.format,
                    hdr.extent,
                    pipeline.bloom_render_pass,
                    hdr_format.linear_filter,
                    hdr.color_view,
                );
                hdr_targets.push(hdr);
                bloom_chains.push(bloom);
            }

            let post_layouts = [pipeline.post_set_layout, pipeline.post_set_layout];
            let post_sets = device
                .allocate_descriptor_sets(
                    &vk::DescriptorSetAllocateInfo::default()
                        .descriptor_pool(descriptor_pool)
                        .set_layouts(&post_layouts),
                )
                .expect("Failed to allocate post descriptor sets");
            for parity in 0..MAX_FRAMES_IN_FLIGHT {
                update_post_set(
                    device,
                    post_sets[parity],
                    bloom_chains[parity].sampler,
                    hdr_targets[parity].color_view,
                    bloom_chains[parity].mips[0].view,
                );
            }

            let anisotropy = context.sampler_anisotropy_supported;
            let max_anisotropy = context.max_anisotropy;
            let mut textures: Vec<GpuTexture> = Vec::new();
            let fallback_data = [
                texture::white_1x1(),
                texture::flat_normal_1x1(),
                texture::default_metallic_roughness_1x1(),
                texture::white_1x1(),
                texture::white_unorm_1x1(),
                texture::checkerboard(64, 8, [225, 228, 235, 255], [74, 82, 98, 255]),
            ];
            for data in &fallback_data {
                let tex = GpuTexture::from_data(
                    device,
                    instance,
                    physical_device,
                    queue,
                    command_pool,
                    data,
                    anisotropy,
                    max_anisotropy,
                )
                .expect("Failed to create fallback texture");
                textures.push(tex);
            }

            let default_material = Material {
                base_color: [1.0, 1.0, 1.0, 1.0],
                emissive: [0.0, 0.0, 0.0],
                metallic: 0.0,
                roughness: 0.55,
                normal_scale: 1.0,
                occlusion_strength: 1.0,
                unlit: false,
                blend: false,
                mask: false,
                alpha_cutoff: 0.0,
                double_sided: false,
                descriptor_set: allocate_material_set(
                    device,
                    descriptor_pool,
                    pipeline.material_set_layout,
                    &textures,
                    [
                        TEX_WHITE_SRGB,
                        TEX_FLAT_NORMAL,
                        TEX_DEFAULT_MR,
                        TEX_WHITE_EMISSIVE,
                        TEX_WHITE_OCCLUSION,
                    ],
                ),
            };
            let floor_material = Material {
                base_color: [0.85, 0.88, 0.94, 1.0],
                roughness: 0.7,
                descriptor_set: allocate_material_set(
                    device,
                    descriptor_pool,
                    pipeline.material_set_layout,
                    &textures,
                    [
                        TEX_CHECKER,
                        TEX_FLAT_NORMAL,
                        TEX_DEFAULT_MR,
                        TEX_WHITE_EMISSIVE,
                        TEX_WHITE_OCCLUSION,
                    ],
                ),
                ..default_material.clone()
            };
            let materials = vec![default_material, floor_material];

            let builtin_meshes: [MeshData; 3] = [
                cube_mesh(),
                uv_sphere_mesh(0.5, 16, 24),
                plane_mesh(1.0, 8.0),
            ];
            let mut meshes = Vec::with_capacity(4);
            let mut mesh_materials = Vec::with_capacity(4);
            let mut mesh_skinned_reach: Vec<Option<f32>> = Vec::with_capacity(4);
            let mut mesh_rigs: Vec<Option<SkinnedRigData>> = Vec::with_capacity(4);
            for (index, data) in builtin_meshes.iter().enumerate() {
                let gpu_mesh = GpuMesh::from_data(
                    device,
                    instance,
                    physical_device,
                    queue,
                    command_pool,
                    &mut staging,
                    data,
                )
                .expect("Failed to upload builtin mesh");
                meshes.push(gpu_mesh);
                mesh_materials.push(if index == PLANE_MESH { 1 } else { 0 });
                mesh_skinned_reach.push(None);
                mesh_rigs.push(None);
            }

            let mut mesh_keys = HashMap::new();
            mesh_keys.insert(MESH_KEY_CUBE.to_string(), CUBE_MESH);
            mesh_keys.insert(MESH_KEY_SPHERE.to_string(), SPHERE_MESH);
            mesh_keys.insert(MESH_KEY_PLANE.to_string(), PLANE_MESH);
            let mut mesh_key_ids = HashMap::new();
            mesh_key_ids.insert(CUBE_MESH, MESH_KEY_CUBE.to_string());
            mesh_key_ids.insert(SPHERE_MESH, MESH_KEY_SPHERE.to_string());
            mesh_key_ids.insert(PLANE_MESH, MESH_KEY_PLANE.to_string());
            let mut mesh_groups = HashMap::new();
            mesh_groups.insert(MESH_KEY_CUBE.to_string(), vec![CUBE_MESH]);
            mesh_groups.insert(MESH_KEY_SPHERE.to_string(), vec![SPHERE_MESH]);
            mesh_groups.insert(MESH_KEY_PLANE.to_string(), vec![PLANE_MESH]);
            let mesh_bounds = HashMap::new();

            let hud_atlas = hud::font_atlas();
            let hud_font = GpuTexture::from_data_nearest(
                device,
                instance,
                physical_device,
                queue,
                command_pool,
                &hud_atlas,
                anisotropy,
                max_anisotropy,
            )
            .expect("Failed to create HUD font texture");
            let hud_layouts = [pipeline.hud_font_set_layout];
            let hud_font_set = device
                .allocate_descriptor_sets(
                    &vk::DescriptorSetAllocateInfo::default()
                        .descriptor_pool(descriptor_pool)
                        .set_layouts(&hud_layouts),
                )
                .expect("Failed to allocate HUD descriptor set")[0];
            {
                let info = [hud_font.descriptor_info()];
                let write = vk::WriteDescriptorSet::default()
                    .dst_set(hud_font_set)
                    .dst_binding(0)
                    .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                    .descriptor_count(1)
                    .image_info(&info);
                device.update_descriptor_sets(&[write], &[]);
            }

            let particle_storage_capacity = RenderPreset::Ultra
                .render_config()
                .max_particles
                .max(config.max_particles);
            let state_size = particle_storage_capacity as u64
                * std::mem::size_of::<particles::Particle>() as u64;
            let gpu_particles_supported = config.use_compute_particles
                && context.queue_supports_compute
                && context.limits.max_per_stage_descriptor_storage_buffers >= 2
                && context.limits.max_compute_work_group_invocations >= 1
                && state_size <= context.limits.max_storage_buffer_range as u64
                && context.limits.max_compute_work_group_count[0] > 0;
            let particle_capacity = particle_storage_capacity.max(1);
            let mut particles = ParticleSystem::new(
                device,
                instance,
                physical_device,
                queue,
                command_pool,
                descriptor_pool,
                pipeline.particle_set_layout,
                pipeline.particle_depth_set_layout,
                hdr_targets[0].depth_view,
                depth_sampler,
                particle_capacity,
                workgroup_size,
                gpu_particles_supported,
                config.depth_collision_enabled,
            );
            particles.set_render_limits(config.max_particles, config.depth_collision_enabled);

            let command_buffers = device
                .allocate_command_buffers(
                    &vk::CommandBufferAllocateInfo::default()
                        .command_pool(command_pool)
                        .level(vk::CommandBufferLevel::PRIMARY)
                        .command_buffer_count(MAX_FRAMES_IN_FLIGHT as u32),
                )
                .expect("Failed to allocate command buffers");

            let mut frames = Vec::with_capacity(MAX_FRAMES_IN_FLIGHT);
            for (slot, &command_buffer) in command_buffers.iter().enumerate() {
                let fence = device
                    .create_fence(
                        &vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED),
                        None,
                    )
                    .unwrap();
                let image_available = device.create_semaphore(&sem_info, None).unwrap();
                let scene_ubo = GpuBuffer::new_uniform(
                    device,
                    instance,
                    physical_device,
                    std::mem::size_of::<SceneUbo>() as vk::DeviceSize,
                );
                let scene_layouts = [pipeline.scene_set_layout];
                let scene_set = device
                    .allocate_descriptor_sets(
                        &vk::DescriptorSetAllocateInfo::default()
                            .descriptor_pool(descriptor_pool)
                            .set_layouts(&scene_layouts),
                    )
                    .expect("Failed to allocate scene descriptor set")[0];
                let instance_capacity = 16_384usize;
                let instance_buffer = GpuBuffer::new_mapped(
                    device,
                    instance,
                    physical_device,
                    (instance_capacity * std::mem::size_of::<InstanceData>()) as vk::DeviceSize,
                    vk::BufferUsageFlags::STORAGE_BUFFER,
                );
                let joint_palette_buffer = GpuBuffer::new_mapped(
                    device,
                    instance,
                    physical_device,
                    (TOTAL_SKIN_SLOTS * skin_slot_stride) as vk::DeviceSize,
                    vk::BufferUsageFlags::STORAGE_BUFFER,
                );
                {
                    // Initialize every slot with identity matrices so unset
                    // slots never collapse a mesh to zero.
                    let identity = identity_palette_bytes();
                    for palette_slot in 0..TOTAL_SKIN_SLOTS {
                        joint_palette_buffer
                            .write_at(palette_slot * skin_slot_stride, &identity);
                    }
                }
                update_scene_set(
                    device,
                    scene_set,
                    scene_ubo.buffer,
                    instance_buffer.buffer,
                    instance_buffer.size,
                    joint_palette_buffer.buffer,
                    skin_slot_stride as vk::DeviceSize,
                    shadow_targets[slot].view,
                    depth_sampler,
                );
                let hud_buffer_size = (MAX_HUD_QUADS * VERTICES_PER_QUAD
                    * std::mem::size_of::<HudVertex>()) as vk::DeviceSize;
                let hud_vertex_buffer = GpuBuffer::new_mapped(
                    device,
                    instance,
                    physical_device,
                    hud_buffer_size,
                    vk::BufferUsageFlags::VERTEX_BUFFER,
                );
                let debug_buffer_size = (MAX_DEBUG_VERTICES
                    * std::mem::size_of::<debug_draw::DebugVertex>())
                    as vk::DeviceSize;
                let debug_vertex_buffer = GpuBuffer::new_mapped(
                    device,
                    instance,
                    physical_device,
                    debug_buffer_size,
                    vk::BufferUsageFlags::VERTEX_BUFFER,
                );
                frames.push(FrameResources {
                    command_buffer,
                    in_flight: fence,
                    image_available,
                    scene_ubo,
                    scene_set,
                    instance_buffer,
                    instance_capacity,
                    joint_palette_buffer,
                    hud_vertex_buffer,
                    debug_vertex_buffer,
                });
            }

            let mut camera = Camera::default();
            camera.set_aspect(width as f32, height as f32);

            let telemetry = Telemetry {
                particle_capacity: particles.active_capacity(),
                shadow_resolution: if initial_shadow == 0 { 0 } else { initial_shadow },
                bloom_mips: config.bloom_mip_count.min(MAX_BLOOM_MIPS as u32),
                exposure: 1.0,
                gpu_particles_enabled: particles.is_enabled(),
                hdr_format: hdr_format.format,
                ..Telemetry::default()
            };

            let mut renderer = Self {
                context,
                swapchain,
                pipeline,
                command_pool,
                frames,
                render_finished,
                frame_cursor: 0,
                window_size,
                surface_format,
                swapchain_is_srgb,
                depth_format,
                hdr_format,
                hdr_targets,
                bloom_chains,
                shadow_targets,
                shadow_enabled: initial_shadow > 0,
                shadow_override: None,
                bloom_override: None,
                fxaa_override: None,
                post_sets,
                depth_sampler,
                descriptor_pool,
                staging,
                pipeline_cache_key,
                pipeline_cache_path,
                camera,
                meshes,
                mesh_materials,
                materials,
                textures,
                mesh_keys,
                mesh_key_ids,
                mesh_groups,
                mesh_bounds,
                mesh_skinned_reach,
                mesh_rigs,
                skin_palettes: vec![None; MAX_SKIN_SLOTS],
                skin_slot_stride,
                skin_warning_emitted: false,
                hud: Hud::new(),
                debug_draw: DebugDraw::new(),
                hud_font,
                hud_font_set,
                particles,
                config,
                telemetry,
                stress_test_enabled: false,
                stress_phase: 0.0,
                model_mesh_ids: Vec::new(),
                model_scale: 1.0,
                model_base_y: 0.0,
                last_draw_time: None,
                particle_dt_accum: [0.0; 2],
                depth_collision_valid: [false; 2],
            };
            renderer.load_default_model();
            renderer
        }
    }

    fn load_default_model(&mut self) {
        let models_dir = asset_path("models");
        let Some(path) = mesh::find_model_file(&models_dir.to_string_lossy()) else {
            println!(
                "No .glb/.gltf file in {}; rendering procedural meshes only.",
                models_dir.display()
            );
            return;
        };
        let key = mesh::normalize_model_key(&path);
        match self.load_model(&key) {
            Ok(_) => {
                let parts = self.mesh_groups.get(&key).cloned().unwrap_or_default();
                if let Some(bounds) = self.mesh_bounds.get(&key).copied() {
                    let extent = bounds.size();
                    let max_extent = extent.x.max(extent.y).max(extent.z);
                    let scale = if max_extent > 1e-6 {
                        1.5 / max_extent
                    } else {
                        1.0
                    };
                    self.model_scale = scale;
                    self.model_base_y = -1.0 - bounds.min.y * scale;
                }
                self.model_mesh_ids = parts;
            }
            Err(err) => eprintln!("Failed to load model {}: {}", path, err),
        }
    }

    fn upload_material_texture(&mut self, data: &TextureData, srgb: bool) -> usize {
        unsafe {
            let mut data = data.clone();
            data.srgb = srgb;
            match GpuTexture::from_data(
                &self.context.device,
                &self.context.instance,
                self.context.physical_device,
                self.context.queue,
                self.command_pool,
                &data,
                self.context.sampler_anisotropy_supported,
                self.context.max_anisotropy,
            ) {
                Ok(tex) => {
                    let index = self.textures.len();
                    self.textures.push(tex);
                    index
                }
                Err(err) => {
                    eprintln!("Warning: failed to upload texture: {err}");
                    if srgb {
                        TEX_WHITE_SRGB
                    } else {
                        TEX_FLAT_NORMAL
                    }
                }
            }
        }
    }

    fn material_from_loaded(&mut self, loaded: &LoadedMaterial) -> Material {
        let base = match loaded.maps.base_color.as_ref() {
            Some(data) => self.upload_material_texture(data, true),
            None => TEX_WHITE_SRGB,
        };
        let normal = match loaded.maps.normal.as_ref() {
            Some(data) => self.upload_material_texture(data, false),
            None => TEX_FLAT_NORMAL,
        };
        let metallic_roughness = match loaded.maps.metallic_roughness.as_ref() {
            Some(data) => self.upload_material_texture(data, false),
            None => TEX_DEFAULT_MR,
        };
        let emissive = match loaded.maps.emissive.as_ref() {
            Some(data) => self.upload_material_texture(data, true),
            None => TEX_WHITE_EMISSIVE,
        };
        let occlusion = match loaded.maps.occlusion.as_ref() {
            Some(data) => self.upload_material_texture(data, false),
            None => TEX_WHITE_OCCLUSION,
        };
        let descriptor_set = allocate_material_set(
            &self.context.device,
            self.descriptor_pool,
            self.pipeline.material_set_layout,
            &self.textures,
            [base, normal, metallic_roughness, emissive, occlusion],
        );
        Material {
            base_color: loaded.base_color,
            emissive: loaded.emissive,
            metallic: loaded.metallic.clamp(0.0, 1.0),
            roughness: loaded.roughness.clamp(0.0, 1.0),
            normal_scale: loaded.normal_scale,
            occlusion_strength: loaded.occlusion_strength,
            unlit: loaded.unlit,
            blend: loaded.blend,
            mask: loaded.mask,
            alpha_cutoff: loaded.alpha_cutoff.unwrap_or(0.0),
            double_sided: loaded.double_sided,
            descriptor_set,
        }
    }

    pub fn load_model(&mut self, relative_path: &str) -> Result<usize, String> {
        let key = mesh::normalize_model_key(relative_path);
        if let Some(&mesh_id) = self.mesh_keys.get(&key) {
            return Ok(mesh_id);
        }
        let resolved = asset_path(&key);
        let resolved_str = resolved.to_string_lossy().into_owned();
        let asset = match mesh::load_gltf_asset(&resolved_str) {
            Ok(asset) => asset,
            Err(err) => {
                eprintln!("Warning: failed to load model {:?}: {err}", key);
                return Err(err);
            }
        };

        let bounds = asset.bounds;
        let mesh_count = asset.meshes.len();
        let total_vertices: usize = asset
            .meshes
            .iter()
            .map(|m| {
                m.skinned
                    .as_ref()
                    .map(|skin| skin.mesh.vertices.len())
                    .unwrap_or(m.mesh.vertices.len())
            })
            .sum();
        let total_indices: usize = asset
            .meshes
            .iter()
            .map(|m| {
                m.skinned
                    .as_ref()
                    .map(|skin| skin.mesh.indices.len())
                    .unwrap_or(m.mesh.indices.len())
            })
            .sum();
        let mut mesh_ids = Vec::with_capacity(mesh_count);

        unsafe {
            for loaded in asset.meshes {
                let material = self.material_from_loaded(&loaded.material);
                let material_index = self.materials.len();
                self.materials.push(material);
                let mesh_index = self.meshes.len();
                let (uploaded, skin_reach, rig_data) = if let Some(skinned) = loaded.skinned {
                    let reach = if skinned.skin_radius.is_finite() && skinned.skin_radius > 0.0 {
                        Some(skinned.skin_radius)
                    } else {
                        None
                    };
                    let rig_data = SkinnedRigData {
                        skeleton: skinned.skeleton,
                        clips: skinned.clips,
                        skin_radius: skinned.skin_radius,
                    };
                    (
                        GpuMesh::from_skinned_data(
                            &self.context.device,
                            &self.context.instance,
                            self.context.physical_device,
                            self.context.queue,
                            self.command_pool,
                            &mut self.staging,
                            &skinned.mesh,
                        ),
                        reach,
                        Some(rig_data),
                    )
                } else {
                    (
                        GpuMesh::from_data(
                            &self.context.device,
                            &self.context.instance,
                            self.context.physical_device,
                            self.context.queue,
                            self.command_pool,
                            &mut self.staging,
                            &loaded.mesh,
                        ),
                        None,
                        None,
                    )
                };
                let gpu_mesh = match uploaded {
                    Ok(mesh) => mesh,
                    Err(err) => {
                        eprintln!("Warning: failed to upload mesh {:?}: {err}", loaded.name);
                        continue;
                    }
                };
                self.meshes.push(gpu_mesh);
                self.mesh_materials.push(material_index);
                self.mesh_skinned_reach.push(skin_reach);
                self.mesh_rigs.push(rig_data);
                mesh_ids.push(mesh_index);
            }
        }

        let Some(&first_id) = mesh_ids.first() else {
            let message = format!("model {key:?} contains no usable meshes");
            eprintln!("Warning: {message}");
            return Err(message);
        };
        self.mesh_keys.insert(key.clone(), first_id);
        for &mesh_id in &mesh_ids {
            self.mesh_key_ids.insert(mesh_id, key.clone());
        }
        self.mesh_groups.insert(key.clone(), mesh_ids);
        self.mesh_bounds.insert(key, bounds);
        println!(
            "Loaded model {}: {mesh_count} mesh(es), {total_vertices} vertices, {total_indices} indices",
            resolved.display()
        );
        Ok(first_id)
    }

    pub fn load_model_meshes(&mut self, relative_path: &str) -> Result<Vec<usize>, String> {
        self.load_model(relative_path)?;
        let key = mesh::normalize_model_key(relative_path);
        Ok(self.mesh_groups.get(&key).cloned().unwrap_or_default())
    }

    pub fn model_local_bounds(&self, relative_path: &str) -> Option<(Vec3, Vec3)> {
        let key = mesh::normalize_model_key(relative_path);
        self.mesh_bounds.get(&key).map(|bounds| (bounds.min, bounds.max))
    }

    pub fn mesh_key(&self, mesh_id: usize) -> Option<&str> {
        self.mesh_key_ids.get(&mesh_id).map(String::as_str)
    }

    pub fn resolve_mesh_key(&mut self, mesh_key: &str) -> Option<usize> {
        if let Some(&mesh_id) = self.mesh_keys.get(mesh_key) {
            return Some(mesh_id);
        }
        if mesh_key.starts_with("builtin:") {
            return None;
        }
        self.load_model(mesh_key).ok()
    }

    /// Upload a skinned mesh with the default material and return its mesh id.
    /// `skin_radius` is the conservative mesh-local culling radius covering
    /// animated limbs (finite values `<= 0` fall back to bind-pose AABB culling).
    pub fn register_skinned_mesh(
        &mut self,
        data: &SkinnedMeshData,
        skin_radius: f32,
    ) -> Result<usize, String> {
        if data.vertices.is_empty() || data.indices.len() < 3 {
            return Err("skinned mesh has no triangles".to_string());
        }
        unsafe {
            let gpu_mesh = GpuMesh::from_skinned_data(
                &self.context.device,
                &self.context.instance,
                self.context.physical_device,
                self.context.queue,
                self.command_pool,
                &mut self.staging,
                data,
            )?;
            let mesh_id = self.meshes.len();
            self.meshes.push(gpu_mesh);
            self.mesh_materials.push(0);
            let reach = if skin_radius.is_finite() && skin_radius > 0.0 {
                Some(skin_radius)
            } else {
                None
            };
            self.mesh_skinned_reach.push(reach);
            self.mesh_rigs.push(None);
            Ok(mesh_id)
        }
    }

    /// Skeleton + clips parsed from a glTF skinned mesh, if the mesh has a rig.
    #[allow(dead_code)] // Public skinned-model metadata API reserved for games.
    pub fn mesh_rig(&self, mesh_id: usize) -> Option<&SkinnedRigData> {
        self.mesh_rigs.get(mesh_id).and_then(|rig| rig.as_ref())
    }

    /// Copy a joint palette (mesh-local `global_joint * inverse_bind`
    /// matrices) into a user slot. Slots outside `0..MAX_SKIN_SLOTS` log one
    /// throttled warning and are ignored. Palettes are padded/truncated to
    /// `MAX_JOINTS_PER_SKIN` and non-finite matrices become identity.
    pub fn update_skin_palette(&mut self, slot: usize, joint_matrices: &[Mat4]) {
        if slot >= MAX_SKIN_SLOTS {
            if !self.skin_warning_emitted {
                eprintln!(
                    "Warning: skin palette slot {slot} is out of range (max {}); ignoring.",
                    MAX_SKIN_SLOTS
                );
                self.skin_warning_emitted = true;
            }
            return;
        }
        let mut palette = vec![Mat4::IDENTITY; MAX_JOINTS_PER_SKIN];
        for (index, matrix) in joint_matrices.iter().take(MAX_JOINTS_PER_SKIN).enumerate() {
            palette[index] = if matrix.is_finite() {
                *matrix
            } else {
                Mat4::IDENTITY
            };
        }
        self.skin_palettes[slot] = Some(palette);
    }

    pub fn look(&mut self, dx: f32, dy: f32) {
        self.camera.look(dx, dy);
    }

    pub fn update_camera(&mut self, input: &Input, dt: f32) {
        self.camera.update(input, dt);
    }

    pub fn camera(&self) -> &Camera {
        &self.camera
    }

    pub fn camera_mut(&mut self) -> &mut Camera {
        &mut self.camera
    }

    pub fn has_model(&self) -> bool {
        !self.model_mesh_ids.is_empty()
    }

    pub fn model_mesh_ids(&self) -> &[usize] {
        &self.model_mesh_ids
    }

    pub fn model_scale(&self) -> f32 {
        self.model_scale
    }

    pub fn model_base_y(&self) -> f32 {
        self.model_base_y
    }

    #[allow(dead_code)] // Public renderer stats query reserved for games and tools.
    pub fn mesh_count(&self) -> usize {
        self.meshes.len()
    }

    #[allow(dead_code)] // Public renderer stats query reserved for games and tools.
    pub fn texture_count(&self) -> usize {
        self.textures.len()
    }

    pub fn window_size(&self) -> (u32, u32) {
        self.window_size
    }

    #[allow(dead_code)] // Public HUD read accessor kept alongside hud_mut.
    pub fn hud(&self) -> &Hud {
        &self.hud
    }

    pub fn hud_mut(&mut self) -> &mut Hud {
        &mut self.hud
    }

    pub fn telemetry(&self) -> Telemetry {
        self.telemetry
    }

    #[allow(dead_code)] // Public render config API reserved for games and tools.
    pub fn render_config(&self) -> RenderConfig {
        self.config
    }

    #[allow(dead_code)] // Public render config API reserved for games and tools.
    pub fn render_config_mut(&mut self) -> &mut RenderConfig {
        &mut self.config
    }

    pub fn render_preset(&self) -> RenderPreset {
        self.config.preset
    }

    /// Cycle Low -> Balanced -> Ultra and apply it once. Explicit hotkey
    /// overrides are cleared so the new tier takes effect immediately.
    pub fn cycle_render_preset(&mut self) -> RenderPreset {
        let preset = self.config.preset.next();
        self.apply_render_preset(preset);
        preset
    }

    pub fn apply_render_preset(&mut self, preset: RenderPreset) {
        let next = preset.render_config().sanitized();
        self.config = next;
        self.particles
            .set_render_limits(next.max_particles, next.depth_collision_enabled);
        self.shadow_override = None;
        self.bloom_override = None;
        self.fxaa_override = None;
    }

    pub fn fxaa_enabled(&self) -> bool {
        self.telemetry.fxaa_enabled
    }

    #[allow(dead_code)] // Public FXAA setter reserved for game options menus.
    pub fn set_fxaa_enabled(&mut self, enabled: bool) {
        self.fxaa_override = Some(enabled);
    }

    pub fn toggle_fxaa(&mut self) {
        let current = self.fxaa_override.unwrap_or(self.telemetry.fxaa_enabled);
        self.fxaa_override = Some(!current);
    }

    #[allow(dead_code)] // Public DebugDraw read accessor kept alongside debug_draw_mut.
    pub fn debug_draw(&self) -> &DebugDraw {
        &self.debug_draw
    }

    pub fn debug_draw_mut(&mut self) -> &mut DebugDraw {
        &mut self.debug_draw
    }

    #[allow(dead_code)] // Public particle accessor reserved for games and tools.
    pub fn particles_mut(&mut self) -> &mut ParticleSystem {
        &mut self.particles
    }

    pub fn emit_particle_burst(
        &mut self,
        position: Vec3,
        count: u32,
        color: [f32; 4],
        speed: f32,
        life: f32,
    ) {
        self.particles.emit_burst(position, count, color, speed, life);
    }

    #[allow(dead_code)] // Public particle API reserved for games and tools.
    pub fn set_particle_emitter(&mut self, emitter: Option<Emitter>) {
        self.particles.set_emitter(emitter);
    }

    pub fn toggle_bloom(&mut self) {
        let current = self
            .bloom_override
            .unwrap_or_else(|| self.telemetry.bloom_mips);
        let next = if current > 0 {
            0
        } else {
            EnvironmentSettings::default().bloom_mip_count
        };
        self.bloom_override = Some(next);
    }

    pub fn cycle_shadow_resolution(&mut self) {
        let current = self
            .shadow_override
            .unwrap_or_else(|| self.telemetry.shadow_resolution);
        let next = match current {
            0 => 2048,
            2048 => 4096,
            _ => 0,
        };
        self.shadow_override = Some(next);
    }

    #[allow(dead_code)] // Public shadow quality setter reserved for options menus.
    pub fn set_shadow_resolution(&mut self, resolution: Option<u32>) {
        self.shadow_override = resolution.map(|value| if value == 0 { 0 } else { value.clamp(256, 4096) });
    }

    pub fn toggle_instanced_stress_field(&mut self) {
        self.stress_test_enabled = !self.stress_test_enabled;
    }

    pub fn stress_field_enabled(&self) -> bool {
        self.stress_test_enabled
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.window_size = (width, height);
        if width == 0 || height == 0 {
            return;
        }
        self.camera.set_aspect(width as f32, height as f32);
        unsafe {
            self.recreate_surface_dependent();
        }
    }

    unsafe fn destroy_surface_dependent(&mut self) {
        unsafe {
            let device = &self.context.device;
            let _ = device.device_wait_idle();
            for semaphore in self.render_finished.drain(..) {
                device.destroy_semaphore(semaphore, None);
            }
            for chain in self.bloom_chains.drain(..) {
                chain.destroy(device, self.descriptor_pool);
            }
            for target in self.hdr_targets.drain(..) {
                target.destroy(device);
            }
            self.swapchain.destroy(device);
        }
    }

    unsafe fn recreate_surface_dependent(&mut self) {
        let (width, height) = self.window_size;
        if width == 0 || height == 0 {
            return;
        }
        unsafe {
            self.destroy_surface_dependent();
            let device = &self.context.device;
            let instance = &self.context.instance;
            let physical_device = self.context.physical_device;
            let queue = self.context.queue;

            self.swapchain = Swapchain::new(
                instance,
                device,
                physical_device,
                &self.context.surface_loader,
                self.context.surface,
                width,
                height,
                self.surface_format,
                self.pipeline.swapchain_render_pass,
                vk::SwapchainKHR::null(),
            );
            let sem_info = vk::SemaphoreCreateInfo::default();
            self.render_finished = (0..self.swapchain.images.len())
                .map(|_| device.create_semaphore(&sem_info, None).unwrap())
                .collect();

            for _ in 0..MAX_FRAMES_IN_FLIGHT {
                let hdr = HdrTarget::new(
                    device,
                    instance,
                    physical_device,
                    queue,
                    self.command_pool,
                    self.hdr_format.format,
                    self.depth_format,
                    self.swapchain.extent,
                    self.pipeline.hdr_render_pass,
                );
                let bloom = BloomChain::new(
                    device,
                    instance,
                    physical_device,
                    queue,
                    self.command_pool,
                    self.descriptor_pool,
                    self.pipeline.bloom_set_layout,
                    self.hdr_format.format,
                    hdr.extent,
                    self.pipeline.bloom_render_pass,
                    self.hdr_format.linear_filter,
                    hdr.color_view,
                );
                self.hdr_targets.push(hdr);
                self.bloom_chains.push(bloom);
            }
            for parity in 0..MAX_FRAMES_IN_FLIGHT {
                update_post_set(
                    device,
                    self.post_sets[parity],
                    self.bloom_chains[parity].sampler,
                    self.hdr_targets[parity].color_view,
                    self.bloom_chains[parity].mips[0].view,
                );
                self.particles.update_depth_view(
                    device,
                    self.hdr_targets[parity].depth_view,
                    self.depth_sampler,
                );
            }
            self.particles.notify_surface_recreated();
            self.depth_collision_valid = [false, false];
        }
    }

    unsafe fn recreate_shadow_targets(&mut self, resolution: u32) {
        unsafe {
            let device = &self.context.device;
            let _ = device.device_wait_idle();
            for target in self.shadow_targets.drain(..) {
                target.destroy(device);
            }
            for _ in 0..MAX_FRAMES_IN_FLIGHT {
                self.shadow_targets.push(ShadowTarget::new(
                    device,
                    &self.context.instance,
                    self.context.physical_device,
                    self.context.queue,
                    self.command_pool,
                    self.depth_format,
                    resolution,
                    self.pipeline.shadow_render_pass,
                ));
            }
            for parity in 0..MAX_FRAMES_IN_FLIGHT {
                let frame = &self.frames[parity];
                update_scene_set(
                    device,
                    frame.scene_set,
                    frame.scene_ubo.buffer,
                    frame.instance_buffer.buffer,
                    frame.instance_buffer.size,
                    frame.joint_palette_buffer.buffer,
                    self.skin_slot_stride as vk::DeviceSize,
                    self.shadow_targets[parity].view,
                    self.depth_sampler,
                );
            }
        }
    }

    unsafe fn ensure_instance_capacity(&mut self, parity: usize, needed: usize) {
        if needed <= self.frames[parity].instance_capacity {
            return;
        }
        unsafe {
            let new_capacity = needed.next_power_of_two().max(1024);
            let device = &self.context.device;
            let new_buffer = GpuBuffer::new_mapped(
                device,
                &self.context.instance,
                self.context.physical_device,
                (new_capacity * std::mem::size_of::<InstanceData>()) as vk::DeviceSize,
                vk::BufferUsageFlags::STORAGE_BUFFER,
            );
            self.frames[parity].instance_buffer.destroy(device);
            self.frames[parity].instance_buffer = new_buffer;
            self.frames[parity].instance_capacity = new_capacity;
            let frame = &self.frames[parity];
            update_scene_set(
                device,
                frame.scene_set,
                frame.scene_ubo.buffer,
                frame.instance_buffer.buffer,
                frame.instance_buffer.size,
                frame.joint_palette_buffer.buffer,
                self.skin_slot_stride as vk::DeviceSize,
                self.shadow_targets[parity].view,
                self.depth_sampler,
            );
        }
    }

    fn upload_scene_ubo(
        &self,
        parity: usize,
        environment: &EnvironmentSettings,
        lights: &[PointLight],
        view_proj: Mat4,
        inv_view_proj: Mat4,
        shadow_view_proj: Mat4,
        shadow_enabled: bool,
        shadow_resolution: u32,
    ) {
        let mut ubo = SceneUbo::default();
        ubo.view_proj = view_proj;
        ubo.inv_view_proj = inv_view_proj;
        ubo.shadow_view_proj = shadow_view_proj;
        let eye = self.camera.eye;
        ubo.camera_pos = [eye.x, eye.y, eye.z, 1.0];
        let sun_dir = environment.sun_direction.normalize_or_zero();
        let sun_dir = if sun_dir.length_squared() > 0.5 {
            sun_dir
        } else {
            Vec3::Y
        };
        ubo.sun_dir_intensity = [
            sun_dir.x,
            sun_dir.y,
            sun_dir.z,
            environment.sun_intensity.max(0.0),
        ];
        ubo.sun_color = [
            environment.sun_color.x,
            environment.sun_color.y,
            environment.sun_color.z,
            1.0,
        ];
        ubo.ambient_color = [
            environment.ambient_color.x,
            environment.ambient_color.y,
            environment.ambient_color.z,
            environment.ambient_ground_factor.clamp(0.0, 1.0),
        ];
        ubo.fog_color_enabled = [
            environment.fog_color.x,
            environment.fog_color.y,
            environment.fog_color.z,
            if environment.fog_enabled { 1.0 } else { 0.0 },
        ];
        ubo.fog_params = [
            environment.fog_start.max(0.0),
            environment.fog_end.max(environment.fog_start.max(0.0) + 0.0001),
            0.0,
            0.0,
        ];
        let light_count = lights.len().min(MAX_POINT_LIGHTS);
        ubo.light_count = [light_count as i32, 0, 0, 0];
        for (slot, light) in ubo
            .point_lights
            .iter_mut()
            .zip(lights.iter().take(MAX_POINT_LIGHTS))
        {
            slot.pos_radius = [
                light.position.x,
                light.position.y,
                light.position.z,
                light.radius.max(0.001),
            ];
            slot.color_intensity = [
                light.color.x,
                light.color.y,
                light.color.z,
                light.intensity.max(0.0),
            ];
        }
        ubo.shadow_params = [
            shadow_uv_texel(shadow_resolution.max(1)),
            0.0015,
            if shadow_enabled { 1.0 } else { 0.0 },
            0.04,
        ];
        let bytes = unsafe {
            std::slice::from_raw_parts(
                &ubo as *const SceneUbo as *const u8,
                std::mem::size_of::<SceneUbo>(),
            )
        };
        self.frames[parity].scene_ubo.write(bytes);
    }

    #[allow(dead_code)] // Public entity-slice draw entry reserved for custom games.
    pub fn draw_frame(&mut self, entities: &[Entity]) {
        let environment = EnvironmentSettings::default();
        self.draw_scene(entities, &environment, &[]);
    }

    pub fn draw_world(&mut self, world: &World) {
        self.draw_scene(world.entities(), &world.environment, &world.point_lights);
    }

    fn draw_scene(
        &mut self,
        entities: &[Entity],
        environment: &EnvironmentSettings,
        lights: &[PointLight],
    ) {
        if self.window_size.0 == 0 || self.window_size.1 == 0 {
            return;
        }
        if self.swapchain.images.is_empty() {
            return;
        }

        // Effective render settings. Hotkey overrides win, then explicit scene
        // values that differ from defaults, then the active RenderPreset.
        let env_default = EnvironmentSettings::default();
        let scene_shadow = if environment.shadow_resolution != env_default.shadow_resolution {
            Some(environment.shadow_resolution)
        } else {
            None
        };
        let wanted_shadow = self
            .shadow_override
            .or(scene_shadow)
            .unwrap_or(self.config.shadow_resolution);
        let wanted_shadow = if wanted_shadow == 0 {
            0
        } else {
            wanted_shadow.clamp(256, 4096)
        };
        if wanted_shadow > 0 && self.shadow_targets[0].resolution != wanted_shadow {
            unsafe {
                self.recreate_shadow_targets(wanted_shadow);
            }
        }
        let shadow_enabled = wanted_shadow > 0;
        let shadow_resolution = if shadow_enabled {
            self.shadow_targets[0].resolution
        } else {
            0
        };
        let scene_bloom = if environment.bloom_mip_count != env_default.bloom_mip_count {
            Some(environment.bloom_mip_count)
        } else {
            None
        };
        let bloom_mips = self
            .bloom_override
            .or(scene_bloom)
            .unwrap_or(self.config.bloom_mip_count)
            .min(MAX_BLOOM_MIPS as u32);
        let fxaa_enabled = self
            .fxaa_override
            .unwrap_or(self.config.fxaa_enabled && environment.fxaa_enabled);
        let exposure = if environment.exposure.is_finite() && environment.exposure > 0.0 {
            environment.exposure.min(16.0)
        } else {
            1.0
        };
        self.shadow_enabled = shadow_enabled;

        let now = Instant::now();
        let frame_dt = self
            .last_draw_time
            .map(|last| now.duration_since(last).as_secs_f32().clamp(0.0, 0.1))
            .unwrap_or(0.0);
        self.last_draw_time = Some(now);
        self.stress_phase += frame_dt;

        let view_proj = self.camera.view_projection();
        let inv_view_proj = view_proj.inverse();
        let frustum = Frustum::from_view_proj(view_proj);
        let eye = self.camera.eye;
        let forward = self.camera.forward();
        let shadow_focus = eye + forward * 10.0;
        let sun_dir = environment.sun_direction.normalize_or_zero();
        let sun_dir = if sun_dir.length_squared() > 0.5 {
            sun_dir
        } else {
            Vec3::Y
        };
        let shadow_view_proj = directional_shadow_view_proj(
            sun_dir,
            shadow_focus,
            SHADOW_HALF_EXTENT,
            shadow_resolution.max(1),
        );

        // Build visible draw lists and culling stats.
        let mut culled: u32 = 0;
        let mut opaque_items: Vec<DrawItem> = Vec::new();
        let mut blend_items: Vec<(DrawItem, f32)> = Vec::new();
        let mut shadow_items: Vec<ShadowItem> = Vec::new();

        let collect_item = |entity_mesh: usize,
                            model: Mat4,
                            world_aabb: Aabb,
                            tint: [f32; 4],
                            surface_override: [f32; 4],
                            emissive_override: [f32; 4],
                            material_index: usize,
                            skin_slot_request: Option<usize>,
                            materials: &[Material],
                            meshes: &[GpuMesh],
                            culled: &mut u32,
                            opaque: &mut Vec<DrawItem>,
                            blend: &mut Vec<(DrawItem, f32)>,
                            shadow_items: &mut Vec<ShadowItem>| {
            let Some(material) = materials.get(material_index) else {
                return;
            };
            let Some(mesh) = meshes.get(entity_mesh) else {
                return;
            };
            let skin_slot = if mesh.skinned_vertex_buffer.is_some() {
                Some(match skin_slot_request {
                    Some(slot) if slot < MAX_SKIN_SLOTS => slot,
                    _ => SKIN_IDENTITY_SLOT,
                })
            } else {
                None
            };
            let in_view = frustum.intersects_aabb(&world_aabb);
            let distance_sq = eye.distance_squared(model.w_axis.truncate());
            if !in_view {
                *culled += 1;
            }
            if !material.blend
                && frustum.intersects_padded_aabb(&world_aabb, SHADOW_CASTER_PADDING)
            {
                shadow_items.push(ShadowItem {
                    double_sided: material.double_sided,
                    mesh_id: entity_mesh,
                    model,
                    tint,
                    skin_slot,
                });
            }
            if !in_view {
                return;
            }
            let item = DrawItem {
                mesh_id: entity_mesh,
                material_index,
                model,
                tint,
                surface_override,
                emissive_override,
                skin_slot,
            };
            if material.blend {
                blend.push((item, distance_sq));
            } else {
                opaque.push(item);
            }
        };

        for entity in entities {
            if !entity.visible {
                continue;
            }
            let material_index = self
                .mesh_materials
                .get(entity.mesh_id)
                .copied()
                .unwrap_or(0);
            let model = entity.transform.model_matrix();
            let Some(mesh) = self.meshes.get(entity.mesh_id) else {
                continue;
            };
            // Rotate/scale the local bounds with the same quaternion-aware matrix
            // used for rendering, so tumbling bodies are never culled falsely.
            let (aabb_min, aabb_max) = entity
                .transform
                .transform_bounds(mesh.local_bounds.min, mesh.local_bounds.max);
            let mut world_aabb = Aabb::from_min_max(aabb_min, aabb_max);
            // Skinned meshes can swing limbs outside their bind bounds: use a
            // conservative sphere around the model origin padded by skeleton reach.
            if let Some(reach) = self
                .mesh_skinned_reach
                .get(entity.mesh_id)
                .and_then(|value| *value)
            {
                let center = model.transform_point3(Vec3::ZERO);
                let scale = entity.transform.scale.abs().max_element();
                let radius = reach * scale;
                if radius.is_finite() && radius > 0.0 {
                    world_aabb = Aabb::from_center_half_extents(center, Vec3::splat(radius));
                }
            }
            let (surface_override, emissive_override) =
                material_override_columns(entity.material_override);
            collect_item(
                entity.mesh_id,
                model,
                world_aabb,
                entity.tint,
                surface_override,
                emissive_override,
                material_index,
                entity.skin_slot,
                &self.materials,
                &self.meshes,
                &mut culled,
                &mut opaque_items,
                &mut blend_items,
                &mut shadow_items,
            );
        }

        if self.stress_test_enabled {
            let palette = [
                [0.90, 0.35, 0.32, 1.0],
                [0.95, 0.70, 0.28, 1.0],
                [0.35, 0.78, 0.62, 1.0],
                [0.32, 0.58, 0.92, 1.0],
                [0.72, 0.42, 0.88, 1.0],
            ];
            let phase = self.stress_phase;
            for index in 0..INSTANCE_STRESS_COUNT {
                let gx = (index % 20) as f32 - 9.5;
                let gy = ((index / 20) % 16) as f32;
                let gz = ((index / 320) % 16) as f32 - 7.5;
                let base = Vec3::new(gx * 1.05, 2.6 + gy * 0.5, gz * 1.05 - 2.0);
                let bob = (phase * 1.3 + index as f32 * 0.05).sin() * 0.12;
                let rotation = Vec3::new(
                    phase * 0.6 + index as f32 * 0.01,
                    phase * 0.9 + index as f32 * 0.02,
                    index as f32 * 0.03,
                );
                let quat = glam::Quat::from_euler(glam::EulerRot::XYZ, rotation.x, rotation.y, rotation.z);
                let model = Mat4::from_scale_rotation_translation(
                    Vec3::splat(0.32),
                    quat,
                    base + Vec3::new(0.0, bob, 0.0),
                );
                let world_aabb = self
                    .meshes
                    .get(CUBE_MESH)
                    .map(|mesh| mesh.local_bounds.transformed(model))
                    .unwrap_or_else(|| {
                        Aabb::from_center_half_extents(
                            base + Vec3::new(0.0, bob, 0.0),
                            Vec3::splat(0.32),
                        )
                    });
                collect_item(
                    CUBE_MESH,
                    model,
                    world_aabb,
                    palette[index % palette.len()],
                    [-1.0, -1.0, 0.0, 0.0],
                    [0.0; 4],
                    0,
                    None,
                    &self.materials,
                    &self.meshes,
                    &mut culled,
                    &mut opaque_items,
                    &mut blend_items,
                    &mut shadow_items,
                );
            }
        }

        // Opaque sort by (static/skinned, pipeline, material, mesh). Blend
        // stays back-to-front.
        opaque_items.sort_by_key(|item| {
            let material = &self.materials[item.material_index];
            (
                item.skin_slot.is_some(),
                draw_sort_key(
                    (false, material.mask, material.double_sided),
                    item.material_index,
                    item.mesh_id,
                ),
            )
        });
        blend_items.sort_by(|a, b| b.1.total_cmp(&a.1));

        let mut main_instances: Vec<InstanceData> = Vec::new();
        let mut main_batches: Vec<DrawBatch> = Vec::new();
        let push_for = |materials: &[Material], index: usize| -> PushConstants {
            materials
                .get(index)
                .map(|material| material.push_constants())
                .unwrap_or(PushConstants {
                    base_color: [1.0; 4],
                    emissive_unlit: [0.0; 4],
                    surface_params: [0.0, 0.5, 1.0, 1.0],
                    extra: [0.0; 4],
                })
        };
        let mut triangle_count: u64 = 0;
        {
            let append = |item: DrawItem,
                              main_instances: &mut Vec<InstanceData>,
                              main_batches: &mut Vec<DrawBatch>| {
                let material = &self.materials[item.material_index];
                let pipeline_key = (material.blend, material.mask, material.double_sided);
                let base_instance = main_instances.len() as u32;
                main_instances.push(InstanceData {
                    model: item.model,
                    tint: item.tint,
                    surface_override: item.surface_override,
                    emissive_override: item.emissive_override,
                });
                if let Some(last) = main_batches.last_mut() {
                    if last.pipeline_key == pipeline_key
                        && last.material_index == item.material_index
                        && last.mesh_id == item.mesh_id
                        && last.skin_slot == item.skin_slot
                    {
                        last.count += 1;
                        return;
                    }
                }
                main_batches.push(DrawBatch {
                    pipeline_key,
                    material_index: item.material_index,
                    mesh_id: item.mesh_id,
                    base_instance,
                    count: 1,
                    push: push_for(&self.materials, item.material_index),
                    skin_slot: item.skin_slot,
                });
            };
            for item in opaque_items {
                append(item, &mut main_instances, &mut main_batches);
            }
            for (item, _) in blend_items {
                append(item, &mut main_instances, &mut main_batches);
            }
        }
        for batch in &main_batches {
            if let Some(mesh) = self.meshes.get(batch.mesh_id) {
                triangle_count += (mesh.index_count as u64 / 3) * batch.count as u64;
            }
        }
        let main_instance_count = main_instances.len() as u32;

        // Shadow casters sorted so identical mesh/pipeline/slot share one draw.
        shadow_items.sort_by_key(|item| {
            (
                item.skin_slot.is_some(),
                item.double_sided,
                item.mesh_id,
                item.skin_slot.unwrap_or(0),
            )
        });
        let mut shadow_instances: Vec<InstanceData> = Vec::new();
        let mut shadow_batches: Vec<ShadowBatch> = Vec::new();
        for item in shadow_items {
            let local = shadow_instances.len() as u32;
            shadow_instances.push(InstanceData {
                model: item.model,
                tint: item.tint,
                surface_override: [-1.0, -1.0, 0.0, 0.0],
                emissive_override: [0.0; 4],
            });
            if let Some(last) = shadow_batches.last_mut() {
                if last.double_sided == item.double_sided
                    && last.mesh_id == item.mesh_id
                    && last.skin_slot == item.skin_slot
                {
                    last.count += 1;
                    continue;
                }
            }
            shadow_batches.push(ShadowBatch {
                double_sided: item.double_sided,
                mesh_id: item.mesh_id,
                base_instance: main_instance_count + local,
                count: 1,
                skin_slot: item.skin_slot,
            });
        }
        if shadow_enabled {
            for batch in &shadow_batches {
                if let Some(mesh) = self.meshes.get(batch.mesh_id) {
                    triangle_count += (mesh.index_count as u64 / 3) * batch.count as u64;
                }
            }
        }

        let parity = self.frame_cursor % MAX_FRAMES_IN_FLIGHT;
        let frame_index_guard = self.frame_cursor;

        let acquire: Result<(u32, u32), bool> = unsafe {
            let device = &self.context.device;
            let in_flight = self.frames[parity].in_flight;
            let image_available = self.frames[parity].image_available;
            if device
                .wait_for_fences(std::slice::from_ref(&in_flight), true, u64::MAX)
                .is_err()
            {
                eprintln!("Warning: failed to wait for in-flight fence; skipping frame.");
                Err(false)
            } else {
                // Non-stalling particle telemetry: read the readback written by the
                // previous frame that used this parity slot.
                let alive = self.particles.alive_readback(parity);
                match self.swapchain.loader.acquire_next_image(
                    self.swapchain.handle,
                    u64::MAX,
                    image_available,
                    vk::Fence::null(),
                ) {
                    Ok((index, _)) => {
                        if device
                            .reset_fences(std::slice::from_ref(&in_flight))
                            .is_err()
                        {
                            eprintln!("Warning: failed to reset fence; skipping frame.");
                            Err(false)
                        } else {
                            Ok((index, alive))
                        }
                    }
                    Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => Err(true),
                    Err(err) => {
                        eprintln!("Warning: failed to acquire swapchain image: {err:?}");
                        Err(false)
                    }
                }
            }
        };
        let (image_index, alive_readback) = match acquire {
            Ok(values) => values,
            Err(true) => {
                unsafe {
                    self.recreate_surface_dependent();
                }
                return;
            }
            Err(false) => return,
        };

        let total_instances = main_instances.len() + shadow_instances.len();
        unsafe {
            self.ensure_instance_capacity(parity, total_instances.max(1));
        }

        // Upload per-frame dynamic data now that the fence is idle.
        self.upload_scene_ubo(
            parity,
            environment,
            lights,
            view_proj,
            inv_view_proj,
            shadow_view_proj,
            shadow_enabled,
            shadow_resolution,
        );
        {
            let frame = &self.frames[parity];
            let byte_len = total_instances * std::mem::size_of::<InstanceData>();
            if byte_len > 0 {
                let mut all = Vec::with_capacity(byte_len);
                let main_bytes = unsafe {
                    std::slice::from_raw_parts(
                        main_instances.as_ptr() as *const u8,
                        main_instances.len() * std::mem::size_of::<InstanceData>(),
                    )
                };
                let shadow_bytes = unsafe {
                    std::slice::from_raw_parts(
                        shadow_instances.as_ptr() as *const u8,
                        shadow_instances.len() * std::mem::size_of::<InstanceData>(),
                    )
                };
                all.extend_from_slice(main_bytes);
                all.extend_from_slice(shadow_bytes);
                frame.instance_buffer.write(&all);
            }
        }
        {
            // Upload the reserved identity fallback slot and every bound user
            // skin palette. Slice starts are aligned by `skin_slot_stride`.
            let frame = &self.frames[parity];
            let stride = self.skin_slot_stride;
            let identity = identity_palette_bytes();
            frame
                .joint_palette_buffer
                .write_at(SKIN_IDENTITY_SLOT * stride, &identity);
            for (slot, palette) in self.skin_palettes.iter().enumerate() {
                if let Some(palette) = palette {
                    let bytes = unsafe {
                        std::slice::from_raw_parts(
                            palette.as_ptr() as *const u8,
                            palette.len() * std::mem::size_of::<Mat4>(),
                        )
                    };
                    frame.joint_palette_buffer.write_at(slot * stride, bytes);
                }
            }
        }

        let hud_vertices = self.hud.vertices();
        if !hud_vertices.is_empty() {
            let hud_bytes = unsafe {
                std::slice::from_raw_parts(
                    hud_vertices.as_ptr() as *const u8,
                    hud_vertices.len() * std::mem::size_of::<HudVertex>(),
                )
            };
            self.frames[parity].hud_vertex_buffer.write(hud_bytes);
        }

        let debug_vertices = self.debug_draw.vertices();
        let debug_vertex_count = debug_vertices.len().min(MAX_DEBUG_VERTICES);
        if debug_vertex_count > 0 {
            let debug_bytes = unsafe {
                std::slice::from_raw_parts(
                    debug_vertices.as_ptr() as *const u8,
                    debug_vertex_count * std::mem::size_of::<debug_draw::DebugVertex>(),
                )
            };
            self.frames[parity].debug_vertex_buffer.write(debug_bytes);
        }

        // Particle slot timing: this parity renders every other frame.
        for slot in 0..2 {
            self.particle_dt_accum[slot] += frame_dt;
        }
        let slot_dt = self.particle_dt_accum[parity];
        self.particle_dt_accum[parity] = 0.0;
        let camera_right = self.camera.forward().cross(Vec3::Y).normalize_or_zero();
        let camera_right = if camera_right.length_squared() > 0.5 {
            camera_right
        } else {
            Vec3::X
        };
        let camera_up = camera_right.cross(self.camera.forward()).normalize_or_zero();
        let camera_up = if camera_up.length_squared() > 0.5 {
            camera_up
        } else {
            Vec3::Y
        };
        let depth_valid = self.depth_collision_valid[parity];
        let resolution = [
            self.swapchain.extent.width as f32,
            self.swapchain.extent.height as f32,
        ];
        self.particles.prepare_frame(
            parity,
            slot_dt,
            frame_dt * frame_index_guard as f32,
            view_proj,
            inv_view_proj,
            eye,
            camera_right,
            camera_up,
            resolution,
            -1.0,
            depth_valid,
        );
        self.depth_collision_valid[parity] = true;
        let particles_active = self.particles.is_enabled();

        let (suboptimal, draw_calls) = unsafe {
            let device = &self.context.device;
            let cmd = self.frames[parity].command_buffer;
            let _ = device.reset_command_buffer(cmd, vk::CommandBufferResetFlags::empty());
            device
                .begin_command_buffer(cmd, &vk::CommandBufferBeginInfo::default())
                .unwrap();

            let mut draw_calls: u32 = 0;

            // 1) Depth-only directional shadow pass.
            if shadow_enabled && !shadow_batches.is_empty() {
                let shadow_clear = vk::ClearValue {
                    depth_stencil: vk::ClearDepthStencilValue {
                        depth: 1.0,
                        stencil: 0,
                    },
                };
                let resolution = self.shadow_targets[parity].resolution;
                let shadow_pass_info = vk::RenderPassBeginInfo::default()
                    .render_pass(self.pipeline.shadow_render_pass)
                    .framebuffer(self.shadow_targets[parity].framebuffer)
                    .render_area(vk::Rect2D {
                        offset: vk::Offset2D { x: 0, y: 0 },
                        extent: vk::Extent2D {
                            width: resolution.max(1),
                            height: resolution.max(1),
                        },
                    })
                    .clear_values(std::slice::from_ref(&shadow_clear));
                device.cmd_begin_render_pass(
                    cmd,
                    &shadow_pass_info,
                    vk::SubpassContents::INLINE,
                );
                let viewport = vk::Viewport {
                    x: 0.0,
                    y: 0.0,
                    width: resolution as f32,
                    height: resolution as f32,
                    min_depth: 0.0,
                    max_depth: 1.0,
                };
                let scissor = vk::Rect2D {
                    offset: vk::Offset2D { x: 0, y: 0 },
                    extent: vk::Extent2D {
                        width: resolution.max(1),
                        height: resolution.max(1),
                    },
                };
                device.cmd_set_viewport(cmd, 0, std::slice::from_ref(&viewport));
                device.cmd_set_scissor(cmd, 0, std::slice::from_ref(&scissor));
                let shadow_layout = self.pipeline.shadow_layout;
                device.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    shadow_layout,
                    0,
                    std::slice::from_ref(&self.frames[parity].scene_set),
                    &[0u32],
                );
                let shadow_pc = ShadowPushConstants {
                    light_view_proj: shadow_view_proj,
                };
                let shadow_pc_bytes = std::slice::from_raw_parts(
                    &shadow_pc as *const ShadowPushConstants as *const u8,
                    std::mem::size_of::<ShadowPushConstants>(),
                );
                device.cmd_push_constants(
                    cmd,
                    shadow_layout,
                    vk::ShaderStageFlags::VERTEX,
                    0,
                    shadow_pc_bytes,
                );
                let mut last_shadow_pipeline: Option<(bool, bool)> = None;
                let mut last_shadow_mesh: Option<usize> = None;
                let mut last_shadow_offset: u32 = 0;
                for batch in &shadow_batches {
                    let Some(mesh) = self.meshes.get(batch.mesh_id) else {
                        continue;
                    };
                    let skinned = batch.skin_slot.is_some();
                    let pipeline_key = (skinned, batch.double_sided);
                    if last_shadow_pipeline != Some(pipeline_key) {
                        let pipeline = match pipeline_key {
                            (false, false) => self.pipeline.shadow,
                            (false, true) => self.pipeline.shadow_double_sided,
                            (true, false) => self.pipeline.shadow_skinned,
                            (true, true) => self.pipeline.shadow_skinned_double_sided,
                        };
                        device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
                        last_shadow_pipeline = Some(pipeline_key);
                    }
                    let desired_offset = match batch.skin_slot {
                        Some(slot) => (slot * self.skin_slot_stride) as u32,
                        None => 0,
                    };
                    if last_shadow_offset != desired_offset {
                        device.cmd_bind_descriptor_sets(
                            cmd,
                            vk::PipelineBindPoint::GRAPHICS,
                            shadow_layout,
                            0,
                            std::slice::from_ref(&self.frames[parity].scene_set),
                            &[desired_offset],
                        );
                        last_shadow_offset = desired_offset;
                    }
                    if last_shadow_mesh != Some(batch.mesh_id) {
                        let vertex_buffer = if let Some(buffer) = &mesh.skinned_vertex_buffer {
                            buffer.buffer
                        } else {
                            mesh.vertex_buffer.buffer
                        };
                        device.cmd_bind_vertex_buffers(
                            cmd,
                            0,
                            std::slice::from_ref(&vertex_buffer),
                            &[0],
                        );
                        device.cmd_bind_index_buffer(
                            cmd,
                            mesh.index_buffer.buffer,
                            0,
                            vk::IndexType::UINT32,
                        );
                        last_shadow_mesh = Some(batch.mesh_id);
                    }
                    device.cmd_draw_indexed(cmd, mesh.index_count, batch.count, 0, 0, batch.base_instance);
                    draw_calls += 1;
                }
                device.cmd_end_render_pass(cmd);

                let barrier = vk::ImageMemoryBarrier::default()
                    .old_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                    .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .image(self.shadow_targets[parity].image)
                    .subresource_range(
                        vk::ImageSubresourceRange::default()
                            .aspect_mask(vk::ImageAspectFlags::DEPTH)
                            .base_mip_level(0)
                            .level_count(1)
                            .base_array_layer(0)
                            .layer_count(1),
                    )
                    .src_access_mask(vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE)
                    .dst_access_mask(vk::AccessFlags::SHADER_READ);
                device.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
                    vk::PipelineStageFlags::FRAGMENT_SHADER,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    std::slice::from_ref(&barrier),
                );
            }

            // 2) Compute particle simulation (and compaction + indirect write).
            if particles_active {
                self.particles.record_compute(
                    device,
                    cmd,
                    parity,
                    self.pipeline.particle_compute,
                    self.pipeline.particle_finalize,
                    self.pipeline.particle_layout,
                );
                // Make sure the depth image read by compute is finished before
                // the HDR pass clears/writes that depth image.
                let depth_hazard = vk::MemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::SHADER_READ | vk::AccessFlags::SHADER_WRITE)
                    .dst_access_mask(
                        vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_READ
                            | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
                    );
                device.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::COMPUTE_SHADER,
                    vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
                        | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
                    vk::DependencyFlags::empty(),
                    std::slice::from_ref(&depth_hazard),
                    &[],
                    &[],
                );
            }

            // 3) HDR pass: sky, opaque/mask/blend geometry, additive particles.
            let hdr_extent = self.hdr_targets[parity].extent;
            let clear_values = [
                vk::ClearValue {
                    color: vk::ClearColorValue {
                        float32: environment.clear_color,
                    },
                },
                vk::ClearValue {
                    depth_stencil: vk::ClearDepthStencilValue {
                        depth: 1.0,
                        stencil: 0,
                    },
                },
            ];
            let hdr_pass_info = vk::RenderPassBeginInfo::default()
                .render_pass(self.pipeline.hdr_render_pass)
                .framebuffer(self.hdr_targets[parity].framebuffer)
                .render_area(vk::Rect2D {
                    offset: vk::Offset2D { x: 0, y: 0 },
                    extent: hdr_extent,
                })
                .clear_values(&clear_values);
            device.cmd_begin_render_pass(cmd, &hdr_pass_info, vk::SubpassContents::INLINE);

            let viewport = vk::Viewport {
                x: 0.0,
                y: 0.0,
                width: hdr_extent.width as f32,
                height: hdr_extent.height as f32,
                min_depth: 0.0,
                max_depth: 1.0,
            };
            let scissor = vk::Rect2D {
                offset: vk::Offset2D { x: 0, y: 0 },
                extent: hdr_extent,
            };
            device.cmd_set_viewport(cmd, 0, std::slice::from_ref(&viewport));
            device.cmd_set_scissor(cmd, 0, std::slice::from_ref(&scissor));

            // Sky first, covering the screen.
            device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipeline.sky);
            device.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::GRAPHICS,
                self.pipeline.sky_layout,
                0,
                std::slice::from_ref(&self.frames[parity].scene_set),
                &[0u32],
            );
            device.cmd_draw(cmd, 3, 1, 0, 0);
            draw_calls += 1;

            let scene_layout = self.pipeline.scene_layout;
            device.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::GRAPHICS,
                scene_layout,
                0,
                std::slice::from_ref(&self.frames[parity].scene_set),
                &[0u32],
            );

            let mut last_pipeline: Option<(bool, bool, bool, bool)> = None;
            let mut last_material: Option<usize> = None;
            let mut last_mesh: Option<usize> = None;
            let mut current_scene_offset: u32 = 0;
            for batch in &main_batches {
                let Some(mesh) = self.meshes.get(batch.mesh_id) else {
                    continue;
                };
                let skinned = batch.skin_slot.is_some();
                let pipeline_key = (
                    skinned,
                    batch.pipeline_key.0,
                    batch.pipeline_key.1,
                    batch.pipeline_key.2,
                );
                if last_pipeline != Some(pipeline_key) {
                    let (blend, mask, double_sided) = batch.pipeline_key;
                    let pipeline = if skinned {
                        self.pipeline
                            .standard_skinned_pipeline(blend, mask, double_sided)
                    } else {
                        self.pipeline
                            .standard_pipeline(blend, mask, double_sided)
                    };
                    device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
                    last_pipeline = Some(pipeline_key);
                }
                let desired_offset = match batch.skin_slot {
                    Some(slot) => (slot * self.skin_slot_stride) as u32,
                    None => 0,
                };
                if current_scene_offset != desired_offset {
                    device.cmd_bind_descriptor_sets(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        scene_layout,
                        0,
                        std::slice::from_ref(&self.frames[parity].scene_set),
                        &[desired_offset],
                    );
                    current_scene_offset = desired_offset;
                }
                if last_material != Some(batch.material_index) {
                    if let Some(material) = self.materials.get(batch.material_index) {
                        device.cmd_bind_descriptor_sets(
                            cmd,
                            vk::PipelineBindPoint::GRAPHICS,
                            scene_layout,
                            1,
                            std::slice::from_ref(&material.descriptor_set),
                            &[],
                        );
                        last_material = Some(batch.material_index);
                    }
                }
                if last_mesh != Some(batch.mesh_id) {
                    let vertex_buffer = if let Some(buffer) = &mesh.skinned_vertex_buffer {
                        buffer.buffer
                    } else {
                        mesh.vertex_buffer.buffer
                    };
                    device.cmd_bind_vertex_buffers(
                        cmd,
                        0,
                        std::slice::from_ref(&vertex_buffer),
                        &[0],
                    );
                    device.cmd_bind_index_buffer(
                        cmd,
                        mesh.index_buffer.buffer,
                        0,
                        vk::IndexType::UINT32,
                    );
                    last_mesh = Some(batch.mesh_id);
                }
                let pc_bytes = std::slice::from_raw_parts(
                    &batch.push as *const PushConstants as *const u8,
                    std::mem::size_of::<PushConstants>(),
                );
                device.cmd_push_constants(
                    cmd,
                    scene_layout,
                    vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                    0,
                    pc_bytes,
                );
                device.cmd_draw_indexed(cmd, mesh.index_count, batch.count, 0, 0, batch.base_instance);
                draw_calls += 1;
            }

            // Additive particle billboards in HDR.
            if particles_active {
                if let (Some((set0, set1)), Some(indirect)) = (
                    self.particles.descriptor_sets(parity),
                    self.particles.indirect_buffer(parity),
                ) {
                    device.cmd_bind_pipeline(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.pipeline.particle_draw,
                    );
                    device.cmd_bind_descriptor_sets(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.pipeline.particle_layout,
                        0,
                        &[set0, set1],
                        &[],
                    );
                    device.cmd_draw_indirect(cmd, indirect, 0, 1, 16);
                    draw_calls += 1;
                }
            }
            device.cmd_end_render_pass(cmd);

            // 4) Bloom downsample / upsample chain.
            if bloom_mips > 0 {
                let dummy_clear = [vk::ClearValue {
                    color: vk::ClearColorValue { float32: [0.0; 4] },
                }];
                for level in 1..=bloom_mips as usize {
                    let mip_index = level - 1;
                    let mip = &self.bloom_chains[parity].mips[mip_index];
                    let src_extent = if mip_index == 0 {
                        self.hdr_targets[parity].extent
                    } else {
                        self.bloom_chains[parity].mips[mip_index - 1].extent
                    };
                    let pass_info = vk::RenderPassBeginInfo::default()
                        .render_pass(self.pipeline.bloom_render_pass)
                        .framebuffer(mip.framebuffer)
                        .render_area(vk::Rect2D {
                            offset: vk::Offset2D { x: 0, y: 0 },
                            extent: mip.extent,
                        })
                        .clear_values(&dummy_clear);
                    device.cmd_begin_render_pass(cmd, &pass_info, vk::SubpassContents::INLINE);
                    let vp = vk::Viewport {
                        x: 0.0,
                        y: 0.0,
                        width: mip.extent.width as f32,
                        height: mip.extent.height as f32,
                        min_depth: 0.0,
                        max_depth: 1.0,
                    };
                    let sc = vk::Rect2D {
                        offset: vk::Offset2D { x: 0, y: 0 },
                        extent: mip.extent,
                    };
                    device.cmd_set_viewport(cmd, 0, std::slice::from_ref(&vp));
                    device.cmd_set_scissor(cmd, 0, std::slice::from_ref(&sc));
                    device.cmd_bind_pipeline(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.pipeline.bloom_downsample,
                    );
                    device.cmd_bind_descriptor_sets(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.pipeline.bloom_layout,
                        0,
                        std::slice::from_ref(&self.bloom_chains[parity].down_set(mip_index)),
                        &[],
                    );
                    let push = PostPushConstants {
                        params: [
                            1.0 / src_extent.width.max(1) as f32,
                            1.0 / src_extent.height.max(1) as f32,
                            0.0,
                            0.0,
                        ],
                        fxaa: [0.0; 4],
                    };
                    let push_bytes = std::slice::from_raw_parts(
                        &push as *const PostPushConstants as *const u8,
                        std::mem::size_of::<PostPushConstants>(),
                    );
                    device.cmd_push_constants(
                        cmd,
                        self.pipeline.bloom_layout,
                        vk::ShaderStageFlags::FRAGMENT,
                        0,
                        push_bytes,
                    );
                    device.cmd_draw(cmd, 3, 1, 0, 0);
                    device.cmd_end_render_pass(cmd);
                    draw_calls += 1;
                }
                let count = bloom_mips as usize;
                if count > 1 {
                    for i in (0..count - 1).rev() {
                        let mip = &self.bloom_chains[parity].mips[i];
                        let src_extent = self.bloom_chains[parity].mips[i + 1].extent;
                        let pass_info = vk::RenderPassBeginInfo::default()
                            .render_pass(self.pipeline.bloom_render_pass)
                            .framebuffer(mip.framebuffer)
                            .render_area(vk::Rect2D {
                                offset: vk::Offset2D { x: 0, y: 0 },
                                extent: mip.extent,
                            })
                            .clear_values(&dummy_clear);
                        device.cmd_begin_render_pass(cmd, &pass_info, vk::SubpassContents::INLINE);
                        let vp = vk::Viewport {
                            x: 0.0,
                            y: 0.0,
                            width: mip.extent.width as f32,
                            height: mip.extent.height as f32,
                            min_depth: 0.0,
                            max_depth: 1.0,
                        };
                        let sc = vk::Rect2D {
                            offset: vk::Offset2D { x: 0, y: 0 },
                            extent: mip.extent,
                        };
                        device.cmd_set_viewport(cmd, 0, std::slice::from_ref(&vp));
                        device.cmd_set_scissor(cmd, 0, std::slice::from_ref(&sc));
                        device.cmd_bind_pipeline(
                            cmd,
                            vk::PipelineBindPoint::GRAPHICS,
                            self.pipeline.bloom_upsample,
                        );
                        device.cmd_bind_descriptor_sets(
                            cmd,
                            vk::PipelineBindPoint::GRAPHICS,
                            self.pipeline.bloom_layout,
                            0,
                            std::slice::from_ref(&self.bloom_chains[parity].up_set(i)),
                            &[],
                        );
                        let push = PostPushConstants {
                            params: [
                                1.0 / src_extent.width.max(1) as f32,
                                1.0 / src_extent.height.max(1) as f32,
                                1.0,
                                0.0,
                            ],
                            fxaa: [0.0; 4],
                        };
                        let push_bytes = std::slice::from_raw_parts(
                            &push as *const PostPushConstants as *const u8,
                            std::mem::size_of::<PostPushConstants>(),
                        );
                        device.cmd_push_constants(
                            cmd,
                            self.pipeline.bloom_layout,
                            vk::ShaderStageFlags::FRAGMENT,
                            0,
                            push_bytes,
                        );
                        device.cmd_draw(cmd, 3, 1, 0, 0);
                        device.cmd_end_render_pass(cmd);
                        draw_calls += 1;
                    }
                }
            }

            // 5) Swapchain pass: tone-mapped composite, then razor-sharp HUD.
            let swap_extent = self.swapchain.extent;
            let swap_clear = [vk::ClearValue {
                color: vk::ClearColorValue {
                    float32: [0.0, 0.0, 0.0, 1.0],
                },
            }];
            let swap_pass_info = vk::RenderPassBeginInfo::default()
                .render_pass(self.pipeline.swapchain_render_pass)
                .framebuffer(self.swapchain.framebuffers[image_index as usize])
                .render_area(vk::Rect2D {
                    offset: vk::Offset2D { x: 0, y: 0 },
                    extent: swap_extent,
                })
                .clear_values(&swap_clear);
            device.cmd_begin_render_pass(cmd, &swap_pass_info, vk::SubpassContents::INLINE);
            let swap_vp = vk::Viewport {
                x: 0.0,
                y: 0.0,
                width: swap_extent.width as f32,
                height: swap_extent.height as f32,
                min_depth: 0.0,
                max_depth: 1.0,
            };
            let swap_sc = vk::Rect2D {
                offset: vk::Offset2D { x: 0, y: 0 },
                extent: swap_extent,
            };
            device.cmd_set_viewport(cmd, 0, std::slice::from_ref(&swap_vp));
            device.cmd_set_scissor(cmd, 0, std::slice::from_ref(&swap_sc));

            device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipeline.post);
            device.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::GRAPHICS,
                self.pipeline.post_layout,
                0,
                std::slice::from_ref(&self.post_sets[parity]),
                &[],
            );
            let post_push = PostPushConstants {
                params: [
                    exposure,
                    if bloom_mips > 0 { BLOOM_STRENGTH } else { 0.0 },
                    if self.swapchain_is_srgb { 0.0 } else { 1.0 },
                    0.0,
                ],
                fxaa: [
                    if fxaa_enabled { 1.0 } else { 0.0 },
                    1.0 / swap_extent.width.max(1) as f32,
                    1.0 / swap_extent.height.max(1) as f32,
                    0.0,
                ],
            };
            let post_bytes = std::slice::from_raw_parts(
                &post_push as *const PostPushConstants as *const u8,
                std::mem::size_of::<PostPushConstants>(),
            );
            device.cmd_push_constants(
                cmd,
                self.pipeline.post_layout,
                vk::ShaderStageFlags::FRAGMENT,
                0,
                post_bytes,
            );
            device.cmd_draw(cmd, 3, 1, 0, 0);
            draw_calls += 1;

            if debug_vertex_count > 0 {
                let debug_push = DebugPushConstants { view_proj };
                let debug_push_bytes = std::slice::from_raw_parts(
                    &debug_push as *const DebugPushConstants as *const u8,
                    std::mem::size_of::<DebugPushConstants>(),
                );
                device.cmd_bind_pipeline(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.pipeline.debug_line,
                );
                device.cmd_bind_vertex_buffers(
                    cmd,
                    0,
                    std::slice::from_ref(&self.frames[parity].debug_vertex_buffer.buffer),
                    &[0],
                );
                device.cmd_push_constants(
                    cmd,
                    self.pipeline.debug_layout,
                    vk::ShaderStageFlags::VERTEX,
                    0,
                    debug_push_bytes,
                );
                device.cmd_draw(cmd, debug_vertex_count as u32, 1, 0, 0);
                draw_calls += 1;
            }

            if !hud_vertices.is_empty() {
                let hud_push = HudPushConstants {
                    screen_size: [
                        swap_extent.width as f32,
                        swap_extent.height as f32,
                    ],
                };
                let hud_push_bytes = std::slice::from_raw_parts(
                    &hud_push as *const HudPushConstants as *const u8,
                    std::mem::size_of::<HudPushConstants>(),
                );
                device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.pipeline.hud);
                device.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.pipeline.hud_layout,
                    0,
                    std::slice::from_ref(&self.hud_font_set),
                    &[],
                );
                device.cmd_bind_vertex_buffers(
                    cmd,
                    0,
                    std::slice::from_ref(&self.frames[parity].hud_vertex_buffer.buffer),
                    &[0],
                );
                device.cmd_push_constants(
                    cmd,
                    self.pipeline.hud_layout,
                    vk::ShaderStageFlags::VERTEX,
                    0,
                    hud_push_bytes,
                );
                device.cmd_draw(cmd, hud_vertices.len() as u32, 1, 0, 0);
                draw_calls += 1;
            }
            device.cmd_end_render_pass(cmd);
            device.end_command_buffer(cmd).unwrap();

            let wait_stages = [vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT];
            let submit_info = vk::SubmitInfo::default()
                .wait_semaphores(std::slice::from_ref(
                    &self.frames[parity].image_available,
                ))
                .wait_dst_stage_mask(&wait_stages)
                .command_buffers(std::slice::from_ref(&cmd))
                .signal_semaphores(std::slice::from_ref(
                    &self.render_finished[image_index as usize],
                ));
            device
                .queue_submit(
                    self.context.queue,
                    &[submit_info],
                    self.frames[parity].in_flight,
                )
                .expect("Failed to submit draw command");

            let swapchain_handle = self.swapchain.handle;
            let render_finished = self.render_finished[image_index as usize];
            let present_info = vk::PresentInfoKHR::default()
                .wait_semaphores(std::slice::from_ref(&render_finished))
                .swapchains(std::slice::from_ref(&swapchain_handle))
                .image_indices(std::slice::from_ref(&image_index));
            let suboptimal = match self
                .swapchain
                .loader
                .queue_present(self.context.queue, &present_info)
            {
                Ok(suboptimal) => suboptimal,
                Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => true,
                Err(err) => {
                    eprintln!("Warning: failed to present frame: {err:?}");
                    return;
                }
            };

            (suboptimal, draw_calls)
        };

        self.telemetry = Telemetry {
            draw_calls,
            culled_entities: culled,
            triangles: triangle_count,
            particle_capacity: self.particles.active_capacity(),
            particles_alive: alive_readback,
            shadow_resolution,
            bloom_mips,
            exposure,
            gpu_particles_enabled: particles_active,
            fxaa_enabled,
            hdr_format: self.hdr_format.format,
        };
        self.frame_cursor = self.frame_cursor.wrapping_add(1);

        if suboptimal {
            unsafe {
                self.recreate_surface_dependent();
            }
        }
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        unsafe {
            let device = &self.context.device;
            let _ = device.device_wait_idle();
            self.pipeline.save_cache_to_file(
                device,
                &self.pipeline_cache_path,
                &self.pipeline_cache_key,
            );
            // Destroy surface-dependent resources first (reverse dependency).
            for semaphore in self.render_finished.drain(..) {
                device.destroy_semaphore(semaphore, None);
            }
            for chain in self.bloom_chains.drain(..) {
                chain.destroy(device, self.descriptor_pool);
            }
            for target in self.hdr_targets.drain(..) {
                target.destroy(device);
            }
            self.swapchain.destroy(device);
            for target in self.shadow_targets.drain(..) {
                target.destroy(device);
            }
            self.particles.destroy(device);
            for frame in &self.frames {
                device.destroy_semaphore(frame.image_available, None);
                device.destroy_fence(frame.in_flight, None);
                frame.scene_ubo.destroy(device);
                frame.instance_buffer.destroy(device);
                frame.joint_palette_buffer.destroy(device);
                frame.hud_vertex_buffer.destroy(device);
                frame.debug_vertex_buffer.destroy(device);
            }
            for mesh in &self.meshes {
                mesh.destroy(device);
            }
            self.hud_font.destroy(device);
            for texture in &self.textures {
                texture.destroy(device);
            }
            self.staging.destroy(device);
            device.destroy_sampler(self.depth_sampler, None);
            self.pipeline.destroy(device);
            device.destroy_descriptor_pool(self.descriptor_pool, None);
            device.destroy_command_pool(self.command_pool, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::renderer::particles::ParticleUniform;

    #[test]
    fn gpu_struct_sizes_match_shader_layout() {
        use crate::renderer::buffers::SkinnedVertex;
        assert_eq!(std::mem::size_of::<SkinnedVertex>(), 76);
        assert_eq!(std::mem::offset_of!(SkinnedVertex, pos), 0);
        assert_eq!(std::mem::offset_of!(SkinnedVertex, joints), 44);
        assert_eq!(std::mem::offset_of!(SkinnedVertex, weights), 60);
        assert_eq!(std::mem::size_of::<Mat4>(), 64);
        assert_eq!(MAX_JOINTS_PER_SKIN * 64, 8192);
        assert_eq!(identity_palette_bytes().len(), MAX_JOINTS_PER_SKIN * 64);
        assert_eq!(align_up(100, 64), 128);
        assert_eq!(align_up(8192, 256), 8192);
        assert_eq!(align_up(8192, 300), 8400);
        assert_eq!(align_up(0, 16), 0);
        assert_eq!(std::mem::size_of::<PushConstants>(), 64);
        assert_eq!(std::mem::size_of::<InstanceData>(), 112);
        assert_eq!(MAX_POINT_LIGHTS, 8);
        assert_eq!(std::mem::size_of::<ShadowPushConstants>(), 64);
        assert_eq!(std::mem::size_of::<PostPushConstants>(), 32);
        assert_eq!(std::mem::size_of::<PointLightUniform>(), 32);
        assert_eq!(std::mem::size_of::<SceneUbo>(), 592);
        assert_eq!(std::mem::size_of::<HudPushConstants>(), 8);
        assert_eq!(std::mem::size_of::<HudVertex>(), 32);
        assert_eq!(std::mem::size_of::<ParticleUniform>(), 256);
    }

    #[test]
    fn material_override_columns_use_sentinels_when_absent() {
        let (surface, emissive) = material_override_columns(None);
        assert_eq!(surface, [-1.0, -1.0, 0.0, 0.0]);
        assert_eq!(emissive, [0.0; 4]);

        let (surface, emissive) = material_override_columns(Some(MaterialOverride {
            metallic: Some(0.85),
            roughness: Some(0.28),
            emissive: None,
        }));
        assert_eq!(surface, [0.85, 0.28, 0.0, 0.0]);
        assert_eq!(emissive, [0.0; 4]);

        let (surface, emissive) = material_override_columns(Some(MaterialOverride {
            metallic: None,
            roughness: None,
            emissive: Some([3.4, 1.7, 0.5]),
        }));
        assert_eq!(surface, [-1.0, -1.0, 1.0, 0.0]);
        assert_eq!(emissive, [3.4, 1.7, 0.5, 0.0]);

        let (surface, emissive) = material_override_columns(Some(MaterialOverride {
            metallic: Some(f32::NAN),
            roughness: Some(0.4),
            emissive: Some([f32::INFINITY, 0.0, 0.0]),
        }));
        assert_eq!(surface, [-1.0, 0.4, 0.0, 0.0]);
        assert_eq!(emissive, [0.0; 4]);
    }

    #[test]
    fn draw_sort_key_groups_pipeline_then_material_then_mesh() {
        let a = draw_sort_key((false, false, false), 0, 2);
        let b = draw_sort_key((false, false, false), 0, 1);
        let c = draw_sort_key((false, false, false), 1, 0);
        let d = draw_sort_key((false, true, false), 0, 0);
        let e = draw_sort_key((true, false, false), 0, 0);
        assert!(b < a, "mesh orders keys inside the same material");
        assert!(b < c, "material orders keys");
        assert!(c < d, "mask pipeline sorts after opaque");
        assert!(d < e, "blend pipeline sorts last");
        let mut keys = vec![e, a, c, d, b];
        keys.sort();
        assert_eq!(keys, vec![b, a, c, d, e]);
    }
}
