use ash::{Device, Instance, vk};
use glam::{Mat4, Vec3};

use crate::renderer::buffers::{
    GpuBuffer, begin_single_time_commands, end_single_time_commands,
};

pub const PARTICLE_MAX_SPAWN_PER_FRAME: usize = 4096;

/// std430 particle record, 64 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Particle {
    pub pos_life: [f32; 4],
    pub vel_age: [f32; 4],
    pub color: [f32; 4],
    pub size_params: [f32; 4],
}

/// std140 particle uniform block, 256 bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ParticleUniform {
    pub view_proj: Mat4,
    pub inv_view_proj: Mat4,
    pub camera_pos: [f32; 4],
    pub camera_right: [f32; 4],
    pub camera_up: [f32; 4],
    pub sim_params: [f32; 4],
    pub bounds: [f32; 4],
    pub resolution: [f32; 4],
    pub depth_params: [f32; 4],
    pub counts: [i32; 4],
}

impl Default for ParticleUniform {
    fn default() -> Self {
        Self {
            view_proj: Mat4::IDENTITY,
            inv_view_proj: Mat4::IDENTITY,
            camera_pos: [0.0; 4],
            camera_right: [1.0, 0.0, 0.0, 0.0],
            camera_up: [0.0, 1.0, 0.0, 0.0],
            sim_params: [9.8, 1.4, 1.6, 0.38],
            bounds: [-1.0, 1.0, 0.72, 1.0],
            resolution: [0.0; 4],
            depth_params: [0.0, 0.16, 0.35, 0.7],
            counts: [0, 0, 0, 0],
        }
    }
}

/// Continuous emitter description for [`ParticleSystem::set_emitter`].
#[derive(Clone, Copy, Debug)]
pub struct Emitter {
    pub position: Vec3,
    pub color: [f32; 4],
    pub emission_rate: f32,
    pub speed: f32,
    pub life: f32,
    pub size: f32,
}

impl Default for Emitter {
    fn default() -> Self {
        Self {
            position: Vec3::new(0.0, 1.0, 0.0),
            color: [2.5, 1.2, 0.4, 1.0],
            emission_rate: 60.0,
            speed: 3.0,
            life: 1.2,
            size: 0.12,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
#[allow(dead_code)] // Public frame telemetry fields kept for games and diagnostics.
pub struct ParticleFrameInfo {
    pub spawn_count: u32,
    pub spawn_start: u32,
}

struct ParticleSlot {
    state_buffer: GpuBuffer,
    live_buffer: GpuBuffer,
    indirect_buffer: GpuBuffer,
    spawn_buffer: GpuBuffer,
    counter_buffer: GpuBuffer,
    readback_buffer: GpuBuffer,
    uniform_buffer: GpuBuffer,
    set0: vk::DescriptorSet,
    set1: vk::DescriptorSet,
    pending_spawns: Vec<Particle>,
    emitter_accumulator: f32,
    cursor: u32,
}

pub struct ParticleSystem {
    /// Active simulated particle limit (can be changed at runtime by presets).
    capacity: u32,
    /// Allocated buffer capacity, sized for the largest preset.
    storage_capacity: u32,
    max_spawn: usize,
    workgroup_size: u32,
    gpu_supported: bool,
    slots: Vec<ParticleSlot>,
    emitter: Option<Emitter>,
    depth_collision_enabled: bool,
    depth_frame_valid: bool,
    rng: u32,
    time: f32,
}

impl ParticleSystem {
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn new(
        device: &Device,
        instance: &Instance,
        physical_device: vk::PhysicalDevice,
        queue: vk::Queue,
        command_pool: vk::CommandPool,
        descriptor_pool: vk::DescriptorPool,
        set_layout: vk::DescriptorSetLayout,
        depth_set_layout: vk::DescriptorSetLayout,
        depth_view: vk::ImageView,
        depth_sampler: vk::Sampler,
        capacity: u32,
        workgroup_size: u32,
        gpu_supported: bool,
        depth_collision_enabled: bool,
    ) -> Self {
        let capacity = capacity.max(1);
        let max_spawn = (capacity as usize).min(PARTICLE_MAX_SPAWN_PER_FRAME);
        if !gpu_supported {
            println!("GPU particles disabled: device or config does not support compute particles.");
            return Self {
                capacity,
                storage_capacity: capacity,
                max_spawn,
                workgroup_size: workgroup_size.max(1),
                gpu_supported: false,
                slots: Vec::new(),
                emitter: None,
                depth_collision_enabled,
                depth_frame_valid: false,
                rng: 0x1234_5678,
                time: 0.0,
            };
        }
        unsafe {
            let mut slots = Vec::with_capacity(2);
            for _ in 0..2 {
                let state_size =
                    capacity as vk::DeviceSize * std::mem::size_of::<Particle>() as vk::DeviceSize;
                let state_buffer = GpuBuffer::new_device_local(
                    device,
                    instance,
                    physical_device,
                    state_size,
                    vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::TRANSFER_DST,
                );
                let live_buffer = GpuBuffer::new_device_local(
                    device,
                    instance,
                    physical_device,
                    capacity as vk::DeviceSize * 4,
                    vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::TRANSFER_DST,
                );
                let indirect_buffer = GpuBuffer::new_device_local(
                    device,
                    instance,
                    physical_device,
                    16,
                    vk::BufferUsageFlags::STORAGE_BUFFER
                        | vk::BufferUsageFlags::INDIRECT_BUFFER
                        | vk::BufferUsageFlags::TRANSFER_DST,
                );
                let spawn_buffer = GpuBuffer::new_mapped(
                    device,
                    instance,
                    physical_device,
                    max_spawn as vk::DeviceSize * std::mem::size_of::<Particle>() as vk::DeviceSize,
                    vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::TRANSFER_DST,
                );
                let counter_buffer = GpuBuffer::new_mapped(
                    device,
                    instance,
                    physical_device,
                    16,
                    vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::TRANSFER_DST,
                );
                let readback_buffer = GpuBuffer::new_mapped(
                    device,
                    instance,
                    physical_device,
                    16,
                    vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::TRANSFER_DST,
                );
                let uniform_buffer = GpuBuffer::new_uniform(
                    device,
                    instance,
                    physical_device,
                    std::mem::size_of::<ParticleUniform>() as vk::DeviceSize,
                );

                zero_device_buffer(
                    device,
                    queue,
                    command_pool,
                    state_buffer.buffer,
                    state_size,
                );
                zero_device_buffer(
                    device,
                    queue,
                    command_pool,
                    live_buffer.buffer,
                    capacity as u64 * 4,
                );
                zero_device_buffer(device, queue, command_pool, indirect_buffer.buffer, 16);
                counter_buffer.write(&[0u8; 16]);
                readback_buffer.write(&[0u8; 16]);

                let layouts = [set_layout, depth_set_layout];
                let sets = device
                    .allocate_descriptor_sets(
                        &vk::DescriptorSetAllocateInfo::default()
                            .descriptor_pool(descriptor_pool)
                            .set_layouts(&layouts),
                    )
                    .expect("Failed to allocate particle descriptor sets");
                let set0 = sets[0];
                let set1 = sets[1];

                let uniform_size = std::mem::size_of::<ParticleUniform>() as vk::DeviceSize;
                let spawn_size = max_spawn as u64 * std::mem::size_of::<Particle>() as u64;
                let buffer_infos = [
                    vk::DescriptorBufferInfo::default()
                        .buffer(uniform_buffer.buffer)
                        .offset(0)
                        .range(uniform_size),
                    vk::DescriptorBufferInfo::default()
                        .buffer(state_buffer.buffer)
                        .offset(0)
                        .range(state_size),
                    vk::DescriptorBufferInfo::default()
                        .buffer(live_buffer.buffer)
                        .offset(0)
                        .range(capacity as u64 * 4),
                    vk::DescriptorBufferInfo::default()
                        .buffer(indirect_buffer.buffer)
                        .offset(0)
                        .range(16),
                    vk::DescriptorBufferInfo::default()
                        .buffer(spawn_buffer.buffer)
                        .offset(0)
                        .range(spawn_size),
                    vk::DescriptorBufferInfo::default()
                        .buffer(counter_buffer.buffer)
                        .offset(0)
                        .range(16),
                    vk::DescriptorBufferInfo::default()
                        .buffer(readback_buffer.buffer)
                        .offset(0)
                        .range(16),
                ];
                let writes = [
                    vk::WriteDescriptorSet::default()
                        .dst_set(set0)
                        .dst_binding(0)
                        .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                        .descriptor_count(1)
                        .buffer_info(std::slice::from_ref(&buffer_infos[0])),
                    vk::WriteDescriptorSet::default()
                        .dst_set(set0)
                        .dst_binding(1)
                        .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                        .descriptor_count(1)
                        .buffer_info(std::slice::from_ref(&buffer_infos[1])),
                    vk::WriteDescriptorSet::default()
                        .dst_set(set0)
                        .dst_binding(2)
                        .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                        .descriptor_count(1)
                        .buffer_info(std::slice::from_ref(&buffer_infos[2])),
                    vk::WriteDescriptorSet::default()
                        .dst_set(set0)
                        .dst_binding(3)
                        .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                        .descriptor_count(1)
                        .buffer_info(std::slice::from_ref(&buffer_infos[3])),
                    vk::WriteDescriptorSet::default()
                        .dst_set(set0)
                        .dst_binding(4)
                        .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                        .descriptor_count(1)
                        .buffer_info(std::slice::from_ref(&buffer_infos[4])),
                    vk::WriteDescriptorSet::default()
                        .dst_set(set0)
                        .dst_binding(5)
                        .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                        .descriptor_count(1)
                        .buffer_info(std::slice::from_ref(&buffer_infos[5])),
                    vk::WriteDescriptorSet::default()
                        .dst_set(set0)
                        .dst_binding(6)
                        .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                        .descriptor_count(1)
                        .buffer_info(std::slice::from_ref(&buffer_infos[6])),
                ];
                device.update_descriptor_sets(&writes, &[]);

                write_depth_descriptor(device, set1, depth_view, depth_sampler);

                slots.push(ParticleSlot {
                    state_buffer,
                    live_buffer,
                    indirect_buffer,
                    spawn_buffer,
                    counter_buffer,
                    readback_buffer,
                    uniform_buffer,
                    set0,
                    set1,
                    pending_spawns: Vec::new(),
                    emitter_accumulator: 0.0,
                    cursor: 0,
                });
            }

            Self {
                capacity,
                storage_capacity: capacity,
                max_spawn,
                workgroup_size: workgroup_size.max(1),
                gpu_supported: true,
                slots,
                emitter: None,
                depth_collision_enabled,
                depth_frame_valid: false,
                rng: 0x1234_5678,
                time: 0.0,
            }
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.gpu_supported
    }

    pub fn active_capacity(&self) -> u32 {
        if self.is_enabled() {
            self.capacity
        } else {
            0
        }
    }

    #[allow(dead_code)] // Public particle query reserved for diagnostics.
    pub fn workgroup_size(&self) -> u32 {
        self.workgroup_size
    }

    /// Change the active particle limit and depth-collision toggle without
    /// reallocating GPU storage. Buffers are sized for the largest preset.
    pub fn set_render_limits(&mut self, capacity: u32, depth_collision_enabled: bool) {
        let capacity = capacity.clamp(1, self.storage_capacity.max(1));
        self.capacity = capacity;
        self.max_spawn = (capacity as usize).min(PARTICLE_MAX_SPAWN_PER_FRAME);
        self.depth_collision_enabled = depth_collision_enabled;
        for slot in &mut self.slots {
            slot.cursor %= capacity;
            slot.pending_spawns.truncate(self.max_spawn);
        }
    }

    #[allow(dead_code)] // Public particle API (also wrapped by Renderer::set_particle_emitter).
    pub fn set_emitter(&mut self, emitter: Option<Emitter>) {
        self.emitter = emitter;
    }

    pub fn update_depth_view(
        &self,
        device: &Device,
        depth_view: vk::ImageView,
        depth_sampler: vk::Sampler,
    ) {
        for slot in &self.slots {
            write_depth_descriptor(device, slot.set1, depth_view, depth_sampler);
        }
    }

    /// Call after the HDR depth target is recreated. Depth collision is
    /// skipped for one frame so the new depth image is valid first.
    pub fn notify_surface_recreated(&mut self) {
        self.depth_frame_valid = false;
    }

    pub fn emit_burst(
        &mut self,
        position: Vec3,
        count: u32,
        color: [f32; 4],
        speed: f32,
        life: f32,
    ) {
        if !self.is_enabled() || count == 0 {
            return;
        }
        let n = count.min(self.capacity) as usize;
        let mut rng = self.rng;
        let mut generated = Vec::with_capacity(n);
        for _ in 0..n {
            generated.push(make_particle_with_rng(
                position, color, speed, life, 0.14, 0.03, &mut rng,
            ));
        }
        self.rng = rng;
        for slot in &mut self.slots {
            let room = self.max_spawn.saturating_sub(slot.pending_spawns.len());
            let take = n.min(room);
            slot.pending_spawns.extend_from_slice(&generated[..take]);
        }
    }

    /// Upload spawn data and uniforms for the active frame slot.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_frame(
        &mut self,
        slot_index: usize,
        dt: f32,
        time: f32,
        view_proj: Mat4,
        inv_view_proj: Mat4,
        camera_pos: Vec3,
        camera_right: Vec3,
        camera_up: Vec3,
        resolution: [f32; 2],
        floor_y: f32,
        depth_valid: bool,
    ) -> ParticleFrameInfo {
        if !self.is_enabled() || slot_index >= self.slots.len() {
            return ParticleFrameInfo::default();
        }
        let dt = dt.clamp(0.0, 0.1);
        self.time += dt;
        let emitter = self.emitter;
        let mut rng = self.rng;
        let depth_collision = self.depth_collision_enabled
            && depth_valid
            && resolution[0] > 0.0
            && resolution[1] > 0.0;

        let (spawn_count, spawn_start) = {
            let slot = &mut self.slots[slot_index];
            if let Some(emitter) = emitter {
                if emitter.emission_rate > 0.0 && dt > 0.0 {
                    slot.emitter_accumulator += emitter.emission_rate * dt;
                    let mut count = slot.emitter_accumulator.floor().max(0.0) as u32;
                    slot.emitter_accumulator -= count as f32;
                    let room = self.max_spawn.saturating_sub(slot.pending_spawns.len());
                    count = count.min(room as u32);
                    for _ in 0..count {
                        slot.pending_spawns.push(make_particle_with_rng(
                            emitter.position,
                            emitter.color,
                            emitter.speed,
                            emitter.life,
                            emitter.size.max(0.02),
                            emitter.size.max(0.02) * 0.3,
                            &mut rng,
                        ));
                    }
                }
            }
            let spawn_count = slot.pending_spawns.len().min(self.max_spawn) as u32;
            let spawn_start = slot.cursor;
            if spawn_count > 0 {
                let bytes = unsafe {
                    std::slice::from_raw_parts(
                        slot.pending_spawns.as_ptr() as *const u8,
                        spawn_count as usize * std::mem::size_of::<Particle>(),
                    )
                };
                slot.spawn_buffer.write(bytes);
                slot.cursor = (slot.cursor + spawn_count) % self.capacity;
            }
            slot.pending_spawns.clear();

            let uniform = ParticleUniform {
                view_proj,
                inv_view_proj,
                camera_pos: [camera_pos.x, camera_pos.y, camera_pos.z, time + self.time],
                camera_right: [camera_right.x, camera_right.y, camera_right.z, 0.0],
                camera_up: [camera_up.x, camera_up.y, camera_up.z, dt],
                sim_params: [9.8, 1.4, 1.6, 0.38],
                bounds: [floor_y, 1.0, 0.72, 1.0],
                resolution: [
                    resolution[0],
                    resolution[1],
                    1.0 / resolution[0].max(1.0),
                    1.0 / resolution[1].max(1.0),
                ],
                depth_params: [
                    if depth_collision { 1.0 } else { 0.0 },
                    0.16,
                    0.35,
                    0.7,
                ],
                counts: [
                    self.capacity as i32,
                    spawn_start as i32,
                    spawn_count as i32,
                    0,
                ],
            };
            let bytes = unsafe {
                std::slice::from_raw_parts(
                    &uniform as *const ParticleUniform as *const u8,
                    std::mem::size_of::<ParticleUniform>(),
                )
            };
            slot.uniform_buffer.write(bytes);
            (spawn_count, spawn_start)
        };
        self.rng = rng;
        self.depth_frame_valid = depth_valid;
        ParticleFrameInfo {
            spawn_count,
            spawn_start,
        }
    }

    #[allow(dead_code)] // Public particle query reserved for diagnostics.
    pub fn depth_frame_valid(&self) -> bool {
        self.depth_frame_valid
    }

    pub fn alive_readback(&self, slot_index: usize) -> u32 {
        self.slots
            .get(slot_index)
            .map(|slot| slot.readback_buffer.read_u32(0))
            .unwrap_or(0)
    }

    pub fn indirect_buffer(&self, slot_index: usize) -> Option<vk::Buffer> {
        self.slots
            .get(slot_index)
            .map(|slot| slot.indirect_buffer.buffer)
    }

    pub fn descriptor_sets(
        &self,
        slot_index: usize,
    ) -> Option<(vk::DescriptorSet, vk::DescriptorSet)> {
        self.slots.get(slot_index).map(|slot| (slot.set0, slot.set1))
    }

    pub fn dispatch_groups(&self) -> u32 {
        self.capacity.div_ceil(self.workgroup_size.max(1))
    }

    #[allow(clippy::too_many_arguments)]
    pub unsafe fn record_compute(
        &self,
        device: &Device,
        command_buffer: vk::CommandBuffer,
        slot_index: usize,
        compute_pipeline: vk::Pipeline,
        finalize_pipeline: vk::Pipeline,
        layout: vk::PipelineLayout,
    ) {
        unsafe {
            let Some(slot) = self.slots.get(slot_index) else {
                return;
            };
            device.cmd_bind_pipeline(
                command_buffer,
                vk::PipelineBindPoint::COMPUTE,
                compute_pipeline,
            );
            device.cmd_bind_descriptor_sets(
                command_buffer,
                vk::PipelineBindPoint::COMPUTE,
                layout,
                0,
                &[slot.set0, slot.set1],
                &[],
            );
            device.cmd_dispatch(command_buffer, self.dispatch_groups(), 1, 1);

            let compute_barrier = vk::MemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::SHADER_WRITE)
                .dst_access_mask(vk::AccessFlags::SHADER_READ | vk::AccessFlags::SHADER_WRITE);
            device.cmd_pipeline_barrier(
                command_buffer,
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::DependencyFlags::empty(),
                std::slice::from_ref(&compute_barrier),
                &[],
                &[],
            );

            device.cmd_bind_pipeline(
                command_buffer,
                vk::PipelineBindPoint::COMPUTE,
                finalize_pipeline,
            );
            device.cmd_bind_descriptor_sets(
                command_buffer,
                vk::PipelineBindPoint::COMPUTE,
                layout,
                0,
                &[slot.set0, slot.set1],
                &[],
            );
            device.cmd_dispatch(command_buffer, 1, 1, 1);

            let draw_barrier = vk::MemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::SHADER_WRITE)
                .dst_access_mask(
                    vk::AccessFlags::INDIRECT_COMMAND_READ | vk::AccessFlags::SHADER_READ,
                );
            device.cmd_pipeline_barrier(
                command_buffer,
                vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::PipelineStageFlags::DRAW_INDIRECT | vk::PipelineStageFlags::VERTEX_SHADER,
                vk::DependencyFlags::empty(),
                std::slice::from_ref(&draw_barrier),
                &[],
                &[],
            );
        }
    }

    pub unsafe fn destroy(&self, device: &Device) {
        unsafe {
            for slot in &self.slots {
                slot.state_buffer.destroy(device);
                slot.live_buffer.destroy(device);
                slot.indirect_buffer.destroy(device);
                slot.spawn_buffer.destroy(device);
                slot.counter_buffer.destroy(device);
                slot.readback_buffer.destroy(device);
                slot.uniform_buffer.destroy(device);
            }
        }
    }
}

fn write_depth_descriptor(
    device: &Device,
    set: vk::DescriptorSet,
    depth_view: vk::ImageView,
    sampler: vk::Sampler,
) {
    let image_info = [vk::DescriptorImageInfo::default()
        .sampler(sampler)
        .image_view(depth_view)
        .image_layout(vk::ImageLayout::DEPTH_STENCIL_READ_ONLY_OPTIMAL)];
    let write = vk::WriteDescriptorSet::default()
        .dst_set(set)
        .dst_binding(0)
        .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
        .descriptor_count(1)
        .image_info(&image_info);
    unsafe {
        device.update_descriptor_sets(&[write], &[]);
    }
}

unsafe fn zero_device_buffer(
    device: &Device,
    queue: vk::Queue,
    command_pool: vk::CommandPool,
    buffer: vk::Buffer,
    size: vk::DeviceSize,
) {
    unsafe {
        let Ok(command_buffer) = begin_single_time_commands(device, command_pool) else {
            return;
        };
        device.cmd_fill_buffer(command_buffer, buffer, 0, size, 0);
        let barrier = vk::BufferMemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
            .dst_access_mask(
                vk::AccessFlags::SHADER_READ
                    | vk::AccessFlags::SHADER_WRITE
                    | vk::AccessFlags::INDIRECT_COMMAND_READ,
            )
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .buffer(buffer)
            .offset(0)
            .size(size);
        device.cmd_pipeline_barrier(
            command_buffer,
            vk::PipelineStageFlags::TRANSFER,
            vk::PipelineStageFlags::COMPUTE_SHADER
                | vk::PipelineStageFlags::VERTEX_SHADER
                | vk::PipelineStageFlags::DRAW_INDIRECT,
            vk::DependencyFlags::empty(),
            &[],
            std::slice::from_ref(&barrier),
            &[],
        );
        let _ = end_single_time_commands(device, command_pool, queue, command_buffer);
    }
}

#[allow(clippy::too_many_arguments)]
fn make_particle_with_rng(
    position: Vec3,
    color: [f32; 4],
    speed: f32,
    life: f32,
    size_start: f32,
    size_end: f32,
    rng: &mut u32,
) -> Particle {
    let mut next = || {
        let mut x = *rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        *rng = x;
        (x & 0xffff) as f32 / 65535.0
    };
    let theta = next() * std::f32::consts::TAU;
    let radial = next().sqrt();
    let up = 0.35 + next() * 0.95;
    let dir = Vec3::new(theta.cos() * radial, up, theta.sin() * radial).normalize_or_zero();
    let speed = speed.max(0.0) * (0.35 + next() * 0.75);
    let velocity = dir * speed;
    let jitter = Vec3::new(
        (next() - 0.5) * 0.15,
        (next() - 0.5) * 0.1,
        (next() - 0.5) * 0.15,
    );
    let spawn = position + jitter;
    let max_life = life.max(0.05) * (0.55 + next() * 0.45);
    let seed = next();
    Particle {
        pos_life: [spawn.x, spawn.y, spawn.z, max_life],
        vel_age: [velocity.x, velocity.y, velocity.z, 0.0],
        color: [
            color[0],
            color[1] * (0.75 + next() * 0.35),
            color[2] * (0.7 + next() * 0.4),
            color[3],
        ],
        size_params: [size_start, size_end, seed, max_life],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn particle_gpu_struct_sizes_match_shader_layout() {
        assert_eq!(std::mem::size_of::<Particle>(), 64);
        assert_eq!(std::mem::size_of::<ParticleUniform>(), 256);
    }

    #[test]
    fn disabled_particle_system_emits_without_crashing() {
        let mut system = ParticleSystem {
            capacity: 1024,
            storage_capacity: 1024,
            max_spawn: 1024,
            workgroup_size: 256,
            gpu_supported: false,
            slots: Vec::new(),
            emitter: None,
            depth_collision_enabled: false,
            depth_frame_valid: false,
            rng: 1,
            time: 0.0,
        };
        system.emit_burst(Vec3::ZERO, 128, [1.0; 4], 3.0, 1.0);
        system.set_emitter(Some(Emitter::default()));
        assert!(!system.is_enabled());
        assert_eq!(system.active_capacity(), 0);
        assert_eq!(system.alive_readback(0), 0);
    }

    #[test]
    fn render_limits_update_active_capacity_and_depth_collision() {
        let mut system = ParticleSystem {
            capacity: 1024,
            storage_capacity: 4096,
            max_spawn: 1024,
            workgroup_size: 256,
            gpu_supported: true,
            slots: Vec::new(),
            emitter: None,
            depth_collision_enabled: true,
            depth_frame_valid: false,
            rng: 1,
            time: 0.0,
        };
        system.set_render_limits(2048, false);
        assert_eq!(system.active_capacity(), 2048);
        assert!(!system.depth_collision_enabled);
        system.set_render_limits(999_999, true);
        assert_eq!(system.active_capacity(), 4096);
        assert!(system.depth_collision_enabled);
    }
}
