pub mod buffers;
pub mod camera;
pub mod hud;
pub mod pipeline;
pub mod swapchain;
pub mod vulkan_context;

use std::collections::HashMap;

use ash::vk;
use glam::{Mat4, Vec3};
use winit::window::Window;

use crate::assets::mesh::{self, LoadedMaterial};
use crate::assets::texture::{self, GpuTexture};
use crate::core::asset_path;
use crate::input::Input;
use crate::physics::Aabb;
use crate::scene::entity::{Entity, MESH_KEY_CUBE, MESH_KEY_PLANE, MESH_KEY_SPHERE};
use crate::scene::world::{EnvironmentSettings, PointLight, World};
use buffers::{GpuBuffer, GpuMesh, MeshData, cube_mesh, plane_mesh, uv_sphere_mesh};
use camera::Camera;
use hud::{Hud, HudPushConstants, HudVertex, MAX_HUD_QUADS, VERTICES_PER_QUAD};
use pipeline::Pipeline;
use swapchain::{Swapchain, choose_surface_format};
use vulkan_context::VulkanContext;

pub const CUBE_MESH: usize = 0;
pub const SPHERE_MESH: usize = 1;
pub const PLANE_MESH: usize = 2;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct PushConstants {
    pub model: Mat4,
    pub base_color: [f32; 4],
    pub emissive_unlit: [f32; 4],
    pub surface_params: [f32; 4],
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
    pub camera_pos: [f32; 4],
    pub sun_dir_intensity: [f32; 4],
    pub sun_color: [f32; 4],
    pub ambient_color: [f32; 4],
    pub fog_color_enabled: [f32; 4],
    pub fog_params: [f32; 4],
    pub light_count: [i32; 4],
    pub point_lights: [PointLightUniform; 8],
}

impl Default for SceneUbo {
    fn default() -> Self {
        Self {
            view_proj: Mat4::IDENTITY,
            camera_pos: [0.0; 4],
            sun_dir_intensity: [0.0, 1.0, 0.0, 0.0],
            sun_color: [1.0, 1.0, 1.0, 1.0],
            ambient_color: [0.2, 0.2, 0.2, 0.35],
            fog_color_enabled: [0.0; 4],
            fog_params: [0.0; 4],
            light_count: [0; 4],
            point_lights: [PointLightUniform::default(); 8],
        }
    }
}

#[derive(Clone, Debug)]
pub struct Material {
    pub base_color: [f32; 4],
    pub emissive: [f32; 3],
    pub unlit: bool,
    pub specular: f32,
    pub shininess: f32,
    pub alpha_cutoff: f32,
    pub blend: bool,
    pub double_sided: bool,
    pub texture: usize,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            base_color: [1.0, 1.0, 1.0, 1.0],
            emissive: [0.0, 0.0, 0.0],
            unlit: false,
            specular: 0.08,
            shininess: 32.0,
            alpha_cutoff: 0.0,
            blend: false,
            double_sided: false,
            texture: 0,
        }
    }
}

impl Material {
    fn from_loaded(loaded: &LoadedMaterial, texture_index: usize) -> Self {
        Self {
            base_color: loaded.base_color,
            emissive: loaded.emissive,
            unlit: loaded.unlit,
            specular: loaded.specular,
            shininess: loaded.shininess,
            alpha_cutoff: loaded.alpha_cutoff.unwrap_or(0.0),
            blend: loaded.blend,
            double_sided: loaded.double_sided,
            texture: texture_index,
        }
    }
}

pub struct Renderer {
    context: VulkanContext,
    swapchain: Swapchain,
    pipeline: Pipeline,
    command_pool: vk::CommandPool,
    command_buffers: Vec<vk::CommandBuffer>,
    image_available: vk::Semaphore,
    render_finished: Vec<vk::Semaphore>,
    in_flight: vk::Fence,
    window_size: (u32, u32),
    surface_format: vk::SurfaceFormatKHR,
    camera: Camera,
    meshes: Vec<GpuMesh>,
    mesh_materials: Vec<usize>,
    materials: Vec<Material>,
    textures: Vec<GpuTexture>,
    /// Stable mesh key -> primary mesh id (built-ins and loaded models).
    pub mesh_keys: HashMap<String, usize>,
    /// Reverse lookup for every mesh id, including extra primitives of a model.
    mesh_key_ids: HashMap<usize, String>,
    /// All mesh ids belonging to one model key.
    mesh_groups: HashMap<String, Vec<usize>>,
    /// Bounds of loaded models, used for demo grounding.
    mesh_bounds: HashMap<String, Aabb>,
    descriptor_pool: vk::DescriptorPool,
    scene_ubo: GpuBuffer,
    scene_descriptor_set: vk::DescriptorSet,
    hud: Hud,
    hud_font: GpuTexture,
    hud_vertex_buffer: GpuBuffer,
    model_mesh_ids: Vec<usize>,
    model_scale: f32,
    model_base_y: f32,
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

            let device = &context.device;
            let instance = &context.instance;
            let physical_device = context.physical_device;
            let queue = context.queue;

            let pipeline = Pipeline::new(device, surface_format.format);

            let pool_sizes = [
                vk::DescriptorPoolSize {
                    ty: vk::DescriptorType::UNIFORM_BUFFER,
                    descriptor_count: 16,
                },
                vk::DescriptorPoolSize {
                    ty: vk::DescriptorType::COMBINED_IMAGE_SAMPLER,
                    descriptor_count: 256,
                },
            ];
            let pool_info = vk::DescriptorPoolCreateInfo::default()
                .max_sets(512)
                .pool_sizes(&pool_sizes);
            let descriptor_pool = device
                .create_descriptor_pool(&pool_info, None)
                .expect("Failed to create descriptor pool");

            let command_pool_info = vk::CommandPoolCreateInfo::default()
                .queue_family_index(context.queue_family_index)
                .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);
            let command_pool = device
                .create_command_pool(&command_pool_info, None)
                .expect("Failed to create command pool");

            let mut textures: Vec<GpuTexture> = Vec::new();
            let white_data = texture::white_1x1();
            let white_texture = GpuTexture::from_data(
                device,
                instance,
                physical_device,
                queue,
                command_pool,
                descriptor_pool,
                pipeline.texture_set_layout,
                &white_data,
                context.sampler_anisotropy_supported,
                context.max_anisotropy,
            )
            .expect("Failed to create fallback white texture");
            textures.push(white_texture);

            let checker_data = texture::checkerboard(
                64,
                8,
                [225, 228, 235, 255],
                [74, 82, 98, 255],
            );
            let checker_index = match GpuTexture::from_data(
                device,
                instance,
                physical_device,
                queue,
                command_pool,
                descriptor_pool,
                pipeline.texture_set_layout,
                &checker_data,
                context.sampler_anisotropy_supported,
                context.max_anisotropy,
            ) {
                Ok(gpu_texture) => {
                    let index = textures.len();
                    textures.push(gpu_texture);
                    index
                }
                Err(err) => {
                    eprintln!("Warning: failed to create checkerboard texture: {err}; using white.");
                    0
                }
            };

            let default_material = Material::default();
            let floor_material = Material {
                base_color: [0.85, 0.88, 0.94, 1.0],
                specular: 0.05,
                shininess: 16.0,
                texture: checker_index,
                ..Material::default()
            };
            let materials = vec![default_material, floor_material];

            let builtin_meshes: [MeshData; 3] = [
                cube_mesh(),
                uv_sphere_mesh(0.5, 16, 24),
                plane_mesh(1.0, 8.0),
            ];
            let mut meshes = Vec::with_capacity(4);
            let mut mesh_materials = Vec::with_capacity(4);
            for (index, data) in builtin_meshes.iter().enumerate() {
                meshes.push(GpuMesh::from_data(
                    device,
                    instance,
                    physical_device,
                    data,
                ));
                mesh_materials.push(if index == PLANE_MESH { 1 } else { 0 });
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

            let scene_ubo = GpuBuffer::new_uniform(
                device,
                instance,
                physical_device,
                std::mem::size_of::<SceneUbo>() as vk::DeviceSize,
            );
            let scene_layouts = [pipeline.scene_set_layout];
            let set_info = vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(descriptor_pool)
                .set_layouts(&scene_layouts);
            let scene_descriptor_set = device
                .allocate_descriptor_sets(&set_info)
                .expect("Failed to allocate scene descriptor set")[0];
            let ubo_info = [vk::DescriptorBufferInfo::default()
                .buffer(scene_ubo.buffer)
                .offset(0)
                .range(std::mem::size_of::<SceneUbo>() as vk::DeviceSize)];
            let scene_write = vk::WriteDescriptorSet::default()
                .dst_set(scene_descriptor_set)
                .dst_binding(0)
                .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                .descriptor_count(1)
                .buffer_info(&ubo_info);
            device.update_descriptor_sets(&[scene_write], &[]);

            let hud_atlas = hud::font_atlas();
            let hud_font = GpuTexture::from_data_nearest(
                device,
                instance,
                physical_device,
                queue,
                command_pool,
                descriptor_pool,
                pipeline.hud_font_set_layout,
                &hud_atlas,
                context.sampler_anisotropy_supported,
                context.max_anisotropy,
            )
            .expect("Failed to create HUD font texture");
            let hud_buffer_size = (MAX_HUD_QUADS * VERTICES_PER_QUAD
                * std::mem::size_of::<HudVertex>()) as vk::DeviceSize;
            let hud_vertex_buffer = GpuBuffer::new_mapped(
                device,
                instance,
                physical_device,
                hud_buffer_size,
                vk::BufferUsageFlags::VERTEX_BUFFER,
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
                pipeline.render_pass,
                vk::SwapchainKHR::null(),
            );

            let command_buffers =
                Self::allocate_command_buffers(device, command_pool, &swapchain);

            let sem_info = vk::SemaphoreCreateInfo::default();
            let fence_info = vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED);
            let image_available = device.create_semaphore(&sem_info, None).unwrap();
            let render_finished = (0..swapchain.images.len())
                .map(|_| device.create_semaphore(&sem_info, None).unwrap())
                .collect();
            let in_flight = device.create_fence(&fence_info, None).unwrap();

            let mut camera = Camera::default();
            camera.set_aspect(width as f32, height as f32);

            let mut renderer = Self {
                context,
                swapchain,
                pipeline,
                command_pool,
                command_buffers,
                image_available,
                render_finished,
                in_flight,
                window_size,
                surface_format,
                camera,
                meshes,
                mesh_materials,
                materials,
                textures,
                mesh_keys,
                mesh_key_ids,
                mesh_groups,
                mesh_bounds,
                descriptor_pool,
                scene_ubo,
                scene_descriptor_set,
                hud: Hud::new(),
                hud_font,
                hud_vertex_buffer,
                model_mesh_ids: Vec::new(),
                model_scale: 1.0,
                model_base_y: 0.0,
            };
            renderer.upload_scene_ubo(
                &EnvironmentSettings::default(),
                &[],
            );
            renderer.load_default_model();
            renderer
        }
    }

    /// Auto-discover and load the first sorted `.glb`/`.gltf` in `assets/models/`.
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

    /// Load a `.glb`/`.gltf` model once and cache its GPU resources under a
    /// stable normalized key. Returns the primary mesh id.
    pub fn load_model(&mut self, relative_path: &str) -> Result<usize, String> {
        let key = mesh::normalize_model_key(relative_path);
        if let Some(&mesh_id) = self.mesh_keys.get(&key) {
            return Ok(mesh_id);
        }

        let resolved = asset_path(&key);
        if !resolved.exists() {
            let message = format!("model file not found: {}", resolved.display());
            eprintln!("Warning: failed to load model {:?}: {message}", key);
            return Err(message);
        }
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
        let total_vertices: usize = asset.meshes.iter().map(|m| m.mesh.vertices.len()).sum();
        let total_indices: usize = asset.meshes.iter().map(|m| m.mesh.indices.len()).sum();
        let mut mesh_ids = Vec::with_capacity(mesh_count);

        unsafe {
            for loaded in asset.meshes {
                let texture_index = if let Some(texture_data) = loaded.material.texture.as_ref() {
                    let uploaded = GpuTexture::from_data(
                        &self.context.device,
                        &self.context.instance,
                        self.context.physical_device,
                        self.context.queue,
                        self.command_pool,
                        self.descriptor_pool,
                        self.pipeline.texture_set_layout,
                        texture_data,
                        self.context.sampler_anisotropy_supported,
                        self.context.max_anisotropy,
                    );
                    match uploaded {
                        Ok(gpu_texture) => {
                            let index = self.textures.len();
                            self.textures.push(gpu_texture);
                            index
                        }
                        Err(err) => {
                            eprintln!(
                                "Warning: failed to upload texture for {:?}: {err}; using white.",
                                loaded.material.name
                            );
                            0
                        }
                    }
                } else {
                    0
                };

                let material_index = self.materials.len();
                self.materials
                    .push(Material::from_loaded(&loaded.material, texture_index));
                let mesh_index = self.meshes.len();
                let gpu_mesh = GpuMesh::from_data(
                    &self.context.device,
                    &self.context.instance,
                    self.context.physical_device,
                    &loaded.mesh,
                );
                self.meshes.push(gpu_mesh);
                self.mesh_materials.push(material_index);
                mesh_ids.push(mesh_index);
            }
        }

        let Some(&first_id) = mesh_ids.first() else {
            let message = format!("model {key:?} contains no meshes");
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

    /// Return the stable key of a mesh id, if it is registered.
    pub fn mesh_key(&self, mesh_id: usize) -> Option<&str> {
        self.mesh_key_ids.get(&mesh_id).map(String::as_str)
    }

    /// Resolve a stable mesh key, loading a model on demand when needed.
    pub fn resolve_mesh_key(&mut self, mesh_key: &str) -> Option<usize> {
        if let Some(&mesh_id) = self.mesh_keys.get(mesh_key) {
            return Some(mesh_id);
        }
        if mesh_key.starts_with("builtin:") {
            return None;
        }
        self.load_model(mesh_key).ok()
    }

    unsafe fn allocate_command_buffers(
        device: &ash::Device,
        command_pool: vk::CommandPool,
        swapchain: &Swapchain,
    ) -> Vec<vk::CommandBuffer> {
        unsafe {
            let alloc_info = vk::CommandBufferAllocateInfo::default()
                .command_pool(command_pool)
                .level(vk::CommandBufferLevel::PRIMARY)
                .command_buffer_count(swapchain.images.len() as u32);
            device
                .allocate_command_buffers(&alloc_info)
                .expect("Failed to allocate command buffers")
        }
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

    pub fn mesh_count(&self) -> usize {
        self.meshes.len()
    }

    pub fn texture_count(&self) -> usize {
        self.textures.len()
    }

    pub fn window_size(&self) -> (u32, u32) {
        self.window_size
    }

    pub fn hud(&self) -> &Hud {
        &self.hud
    }

    pub fn hud_mut(&mut self) -> &mut Hud {
        &mut self.hud
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.window_size = (width, height);
        if width == 0 || height == 0 {
            return;
        }
        self.camera.set_aspect(width as f32, height as f32);
        self.recreate_swapchain();
    }

    fn recreate_swapchain(&mut self) {
        let (width, height) = self.window_size;
        if width == 0 || height == 0 {
            return;
        }

        unsafe {
            let device = &self.context.device;
            let _ = device.device_wait_idle();

            let new_swapchain = Swapchain::new(
                &self.context.instance,
                device,
                self.context.physical_device,
                &self.context.surface_loader,
                self.context.surface,
                width,
                height,
                self.surface_format,
                self.pipeline.render_pass,
                self.swapchain.handle,
            );

            self.swapchain.destroy(device);
            self.swapchain = new_swapchain;
            for semaphore in self.render_finished.drain(..) {
                device.destroy_semaphore(semaphore, None);
            }
            let sem_info = vk::SemaphoreCreateInfo::default();
            self.render_finished = (0..self.swapchain.images.len())
                .map(|_| device.create_semaphore(&sem_info, None).unwrap())
                .collect();

            device.destroy_command_pool(self.command_pool, None);
            let pool_info = vk::CommandPoolCreateInfo::default()
                .queue_family_index(self.context.queue_family_index)
                .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);
            self.command_pool = device.create_command_pool(&pool_info, None).unwrap();
            self.command_buffers =
                Self::allocate_command_buffers(device, self.command_pool, &self.swapchain);
        }
    }

    fn upload_scene_ubo(&self, environment: &EnvironmentSettings, lights: &[PointLight]) {
        let mut ubo = SceneUbo::default();
        ubo.view_proj = self.camera.view_projection();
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

        let light_count = lights.len().min(8);
        ubo.light_count = [light_count as i32, 0, 0, 0];
        for (slot, light) in ubo.point_lights.iter_mut().zip(lights.iter().take(8)) {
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

        let bytes = unsafe {
            std::slice::from_raw_parts(
                &ubo as *const SceneUbo as *const u8,
                std::mem::size_of::<SceneUbo>(),
            )
        };
        self.scene_ubo.write(bytes);
    }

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

        unsafe {
            let device = &self.context.device;
            if device
                .wait_for_fences(&[self.in_flight], true, u64::MAX)
                .is_err()
            {
                eprintln!("Warning: failed to wait for in-flight fence; skipping frame.");
                return;
            }

            let (image_index, _) = match self.swapchain.loader.acquire_next_image(
                self.swapchain.handle,
                u64::MAX,
                self.image_available,
                vk::Fence::null(),
            ) {
                Ok(result) => result,
                Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                    self.recreate_swapchain();
                    return;
                }
                Err(err) => {
                    eprintln!("Warning: failed to acquire swapchain image: {err:?}");
                    return;
                }
            };

            if device.reset_fences(&[self.in_flight]).is_err() {
                eprintln!("Warning: failed to reset fence; skipping frame.");
                return;
            }

            let cmd = self.command_buffers[image_index as usize];
            device
                .reset_command_buffer(cmd, vk::CommandBufferResetFlags::empty())
                .unwrap();

            let begin_info = vk::CommandBufferBeginInfo::default();
            device.begin_command_buffer(cmd, &begin_info).unwrap();

            self.upload_scene_ubo(environment, lights);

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

            let render_pass_info = vk::RenderPassBeginInfo::default()
                .render_pass(self.pipeline.render_pass)
                .framebuffer(self.swapchain.framebuffers[image_index as usize])
                .render_area(vk::Rect2D {
                    offset: vk::Offset2D { x: 0, y: 0 },
                    extent: self.swapchain.extent,
                })
                .clear_values(&clear_values);

            device.cmd_begin_render_pass(
                cmd,
                &render_pass_info,
                vk::SubpassContents::INLINE,
            );

            let viewport = vk::Viewport {
                x: 0.0,
                y: 0.0,
                width: self.swapchain.extent.width as f32,
                height: self.swapchain.extent.height as f32,
                min_depth: 0.0,
                max_depth: 1.0,
            };
            let scissor = vk::Rect2D {
                offset: vk::Offset2D { x: 0, y: 0 },
                extent: self.swapchain.extent,
            };
            device.cmd_set_viewport(cmd, 0, &[viewport]);
            device.cmd_set_scissor(cmd, 0, &[scissor]);

            let layout = self.pipeline.layout;
            device.cmd_bind_descriptor_sets(
                cmd,
                vk::PipelineBindPoint::GRAPHICS,
                layout,
                0,
                &[self.scene_descriptor_set],
                &[],
            );

            let camera_pos = self.camera.eye;
            let mut opaque_entities: Vec<&Entity> = Vec::new();
            let mut blend_entities: Vec<(&Entity, f32)> = Vec::new();
            for entity in entities {
                if !entity.visible {
                    continue;
                }
                let material_index = self
                    .mesh_materials
                    .get(entity.mesh_id)
                    .copied()
                    .unwrap_or(0);
                let Some(material) = self.materials.get(material_index) else {
                    continue;
                };
                if material.blend {
                    let distance = camera_pos.distance_squared(entity.transform.position);
                    blend_entities.push((entity, distance));
                } else {
                    opaque_entities.push(entity);
                }
            }
            blend_entities.sort_by(|a, b| b.1.total_cmp(&a.1));
            let ordered = opaque_entities
                .into_iter()
                .chain(blend_entities.into_iter().map(|(entity, _)| entity));

            let mut last_pipeline: Option<(bool, bool)> = None;
            let mut last_mesh: Option<usize> = None;
            let mut last_texture: Option<usize> = None;

            for entity in ordered {
                let Some(mesh) = self.meshes.get(entity.mesh_id) else {
                    continue;
                };
                let material_index = self
                    .mesh_materials
                    .get(entity.mesh_id)
                    .copied()
                    .unwrap_or(0);
                let Some(material) = self.materials.get(material_index) else {
                    continue;
                };

                let pipeline_key = (material.blend, material.double_sided);
                if last_pipeline != Some(pipeline_key) {
                    let pipeline = match pipeline_key {
                        (false, false) => self.pipeline.opaque,
                        (false, true) => self.pipeline.double_sided,
                        (true, false) => self.pipeline.blend,
                        (true, true) => self.pipeline.blend_double_sided,
                    };
                    device.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
                    last_pipeline = Some(pipeline_key);
                }

                let texture_index = material.texture.min(self.textures.len().saturating_sub(1));
                if last_texture != Some(texture_index) {
                    if let Some(texture) = self.textures.get(texture_index) {
                        device.cmd_bind_descriptor_sets(
                            cmd,
                            vk::PipelineBindPoint::GRAPHICS,
                            layout,
                            1,
                            &[texture.descriptor_set],
                            &[],
                        );
                        last_texture = Some(texture_index);
                    }
                }

                if last_mesh != Some(entity.mesh_id) {
                    device.cmd_bind_vertex_buffers(
                        cmd,
                        0,
                        &[mesh.vertex_buffer.buffer],
                        &[0],
                    );
                    device.cmd_bind_index_buffer(
                        cmd,
                        mesh.index_buffer.buffer,
                        0,
                        vk::IndexType::UINT32,
                    );
                    last_mesh = Some(entity.mesh_id);
                }

                let tint = entity.tint;
                let base_color = [
                    material.base_color[0] * tint[0],
                    material.base_color[1] * tint[1],
                    material.base_color[2] * tint[2],
                    material.base_color[3] * tint[3],
                ];
                let emissive_unlit = [
                    material.emissive[0],
                    material.emissive[1],
                    material.emissive[2],
                    if material.unlit { 1.0 } else { 0.0 },
                ];
                let surface_params = [
                    material.specular,
                    material.shininess,
                    material.alpha_cutoff,
                    0.0,
                ];
                let push_constants = PushConstants {
                    model: entity.transform.model_matrix(),
                    base_color,
                    emissive_unlit,
                    surface_params,
                };
                let push_constant_bytes = std::slice::from_raw_parts(
                    &push_constants as *const PushConstants as *const u8,
                    std::mem::size_of::<PushConstants>(),
                );
                device.cmd_push_constants(
                    cmd,
                    layout,
                    vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT,
                    0,
                    push_constant_bytes,
                );

                device.cmd_draw_indexed(cmd, mesh.index_count, 1, 0, 0, 0);
            }

            let hud_vertices = self.hud.vertices();
            if !hud_vertices.is_empty() {
                let hud_bytes = std::slice::from_raw_parts(
                    hud_vertices.as_ptr() as *const u8,
                    hud_vertices.len() * std::mem::size_of::<HudVertex>(),
                );
                self.hud_vertex_buffer.write(hud_bytes);
                let hud_push = HudPushConstants {
                    screen_size: [
                        self.swapchain.extent.width as f32,
                        self.swapchain.extent.height as f32,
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
                    &[self.hud_font.descriptor_set],
                    &[],
                );
                device.cmd_bind_vertex_buffers(
                    cmd,
                    0,
                    &[self.hud_vertex_buffer.buffer],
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
            }

            device.cmd_end_render_pass(cmd);
            device.end_command_buffer(cmd).unwrap();

            // shortcut: one frame in flight; upgrade to per-frame sync objects if throughput matters.
            let wait_stages = [vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT];
            let submit_info = vk::SubmitInfo::default()
                .wait_semaphores(std::slice::from_ref(&self.image_available))
                .wait_dst_stage_mask(&wait_stages)
                .command_buffers(std::slice::from_ref(&cmd))
                .signal_semaphores(std::slice::from_ref(
                    &self.render_finished[image_index as usize],
                ));

            device
                .queue_submit(self.context.queue, &[submit_info], self.in_flight)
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

            if suboptimal {
                self.recreate_swapchain();
            }
        }
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        unsafe {
            let device = &self.context.device;
            let _ = device.device_wait_idle();
            device.destroy_semaphore(self.image_available, None);
            for semaphore in &self.render_finished {
                device.destroy_semaphore(*semaphore, None);
            }
            device.destroy_fence(self.in_flight, None);
            device.destroy_command_pool(self.command_pool, None);
            self.swapchain.destroy(device);
            for mesh in &self.meshes {
                mesh.destroy(device);
            }
            self.hud_vertex_buffer.destroy(device);
            self.hud_font.destroy(device);
            device.destroy_descriptor_pool(self.descriptor_pool, None);
            for texture in &self.textures {
                texture.destroy(device);
            }
            self.scene_ubo.destroy(device);
            self.pipeline.destroy(device);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_struct_sizes_match_shader_layout() {
        assert_eq!(std::mem::size_of::<PushConstants>(), 112);
        assert_eq!(std::mem::size_of::<PointLightUniform>(), 32);
        assert_eq!(std::mem::size_of::<SceneUbo>(), 432);
        assert_eq!(std::mem::size_of::<HudPushConstants>(), 8);
        assert_eq!(std::mem::size_of::<HudVertex>(), 32);
    }
}
