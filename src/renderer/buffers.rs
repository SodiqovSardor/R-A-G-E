use ash::{Device, Instance, vk};
use glam::Vec3;

use crate::physics::Aabb;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub color: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
}

impl Vertex {
    pub fn binding_description() -> vk::VertexInputBindingDescription {
        vk::VertexInputBindingDescription::default()
            .binding(0)
            .stride(std::mem::size_of::<Self>() as u32)
            .input_rate(vk::VertexInputRate::VERTEX)
    }

    pub fn attribute_descriptions() -> [vk::VertexInputAttributeDescription; 4] {
        [
            vk::VertexInputAttributeDescription::default()
                .location(0)
                .binding(0)
                .format(vk::Format::R32G32B32_SFLOAT)
                .offset(0),
            vk::VertexInputAttributeDescription::default()
                .location(1)
                .binding(0)
                .format(vk::Format::R32G32B32_SFLOAT)
                .offset(12),
            vk::VertexInputAttributeDescription::default()
                .location(2)
                .binding(0)
                .format(vk::Format::R32G32B32_SFLOAT)
                .offset(24),
            vk::VertexInputAttributeDescription::default()
                .location(3)
                .binding(0)
                .format(vk::Format::R32G32_SFLOAT)
                .offset(36),
        ]
    }
}

#[derive(Clone, Debug, Default)]
pub struct MeshData {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

const WHITE: [f32; 3] = [1.0, 1.0, 1.0];

pub const CUBE_VERTICES: [Vertex; 24] = [
    // +Z face
    Vertex { pos: [-0.5, -0.5, 0.5], color: WHITE, normal: [0.0, 0.0, 1.0], uv: [0.0, 0.0] },
    Vertex { pos: [0.5, -0.5, 0.5], color: WHITE, normal: [0.0, 0.0, 1.0], uv: [1.0, 0.0] },
    Vertex { pos: [0.5, 0.5, 0.5], color: WHITE, normal: [0.0, 0.0, 1.0], uv: [1.0, 1.0] },
    Vertex { pos: [-0.5, 0.5, 0.5], color: WHITE, normal: [0.0, 0.0, 1.0], uv: [0.0, 1.0] },
    // -Z face
    Vertex { pos: [0.5, -0.5, -0.5], color: WHITE, normal: [0.0, 0.0, -1.0], uv: [0.0, 0.0] },
    Vertex { pos: [-0.5, -0.5, -0.5], color: WHITE, normal: [0.0, 0.0, -1.0], uv: [1.0, 0.0] },
    Vertex { pos: [-0.5, 0.5, -0.5], color: WHITE, normal: [0.0, 0.0, -1.0], uv: [1.0, 1.0] },
    Vertex { pos: [0.5, 0.5, -0.5], color: WHITE, normal: [0.0, 0.0, -1.0], uv: [0.0, 0.0] },
    // +X face
    Vertex { pos: [0.5, -0.5, 0.5], color: WHITE, normal: [1.0, 0.0, 0.0], uv: [0.0, 0.0] },
    Vertex { pos: [0.5, -0.5, -0.5], color: WHITE, normal: [1.0, 0.0, 0.0], uv: [1.0, 0.0] },
    Vertex { pos: [0.5, 0.5, -0.5], color: WHITE, normal: [1.0, 0.0, 0.0], uv: [1.0, 1.0] },
    Vertex { pos: [0.5, 0.5, 0.5], color: WHITE, normal: [1.0, 0.0, 0.0], uv: [0.0, 1.0] },
    // -X face
    Vertex { pos: [-0.5, -0.5, -0.5], color: WHITE, normal: [-1.0, 0.0, 0.0], uv: [0.0, 0.0] },
    Vertex { pos: [-0.5, -0.5, 0.5], color: WHITE, normal: [-1.0, 0.0, 0.0], uv: [1.0, 0.0] },
    Vertex { pos: [-0.5, 0.5, 0.5], color: WHITE, normal: [-1.0, 0.0, 0.0], uv: [1.0, 1.0] },
    Vertex { pos: [-0.5, 0.5, -0.5], color: WHITE, normal: [-1.0, 0.0, 0.0], uv: [0.0, 1.0] },
    // +Y face
    Vertex { pos: [-0.5, 0.5, 0.5], color: WHITE, normal: [0.0, 1.0, 0.0], uv: [0.0, 0.0] },
    Vertex { pos: [0.5, 0.5, 0.5], color: WHITE, normal: [0.0, 1.0, 0.0], uv: [1.0, 0.0] },
    Vertex { pos: [0.5, 0.5, -0.5], color: WHITE, normal: [0.0, 1.0, 0.0], uv: [1.0, 1.0] },
    Vertex { pos: [-0.5, 0.5, -0.5], color: WHITE, normal: [0.0, 1.0, 0.0], uv: [0.0, 1.0] },
    // -Y face
    Vertex { pos: [-0.5, -0.5, -0.5], color: WHITE, normal: [0.0, -1.0, 0.0], uv: [0.0, 0.0] },
    Vertex { pos: [0.5, -0.5, -0.5], color: WHITE, normal: [0.0, -1.0, 0.0], uv: [1.0, 0.0] },
    Vertex { pos: [0.5, -0.5, 0.5], color: WHITE, normal: [0.0, -1.0, 0.0], uv: [1.0, 1.0] },
    Vertex { pos: [-0.5, -0.5, 0.5], color: WHITE, normal: [0.0, -1.0, 0.0], uv: [0.0, 1.0] },
];

pub const CUBE_INDICES: [u32; 36] = [
    0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7, 8, 9, 10, 8, 10, 11, 12, 13, 14, 12, 14, 15,
    16, 17, 18, 16, 18, 19, 20, 21, 22, 20, 22, 23,
];

pub fn cube_mesh() -> MeshData {
    MeshData {
        vertices: CUBE_VERTICES.to_vec(),
        indices: CUBE_INDICES.to_vec(),
    }
}

pub fn plane_mesh(size: f32, uv_tile: f32) -> MeshData {
    let h = (size.max(0.0001)) * 0.5;
    let uv = uv_tile.max(0.0);
    MeshData {
        vertices: vec![
            Vertex {
                pos: [-h, 0.0, -h],
                color: WHITE,
                normal: [0.0, 1.0, 0.0],
                uv: [0.0, 0.0],
            },
            Vertex {
                pos: [-h, 0.0, h],
                color: WHITE,
                normal: [0.0, 1.0, 0.0],
                uv: [0.0, uv],
            },
            Vertex {
                pos: [h, 0.0, h],
                color: WHITE,
                normal: [0.0, 1.0, 0.0],
                uv: [uv, uv],
            },
            Vertex {
                pos: [h, 0.0, -h],
                color: WHITE,
                normal: [0.0, 1.0, 0.0],
                uv: [uv, 0.0],
            },
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
    }
}

pub fn uv_sphere_mesh(radius: f32, stacks: u32, slices: u32) -> MeshData {
    let radius = radius.max(0.0001);
    let stacks = stacks.max(2);
    let slices = slices.max(3);
    let mut vertices = Vec::with_capacity(((stacks + 1) * (slices + 1)) as usize);

    for stack in 0..=stacks {
        let v = stack as f32 / stacks as f32;
        let phi = std::f32::consts::PI * v;
        let sin_phi = phi.sin();
        let cos_phi = phi.cos();
        for slice in 0..=slices {
            let u = slice as f32 / slices as f32;
            let theta = std::f32::consts::TAU * u;
            let x = sin_phi * theta.cos();
            let y = cos_phi;
            let z = sin_phi * theta.sin();
            vertices.push(Vertex {
                pos: [x * radius, y * radius, z * radius],
                color: WHITE,
                normal: [x, y, z],
                uv: [u, 1.0 - v],
            });
        }
    }

    let mut indices = Vec::with_capacity((stacks * slices * 6) as usize);
    let row = slices + 1;
    for stack in 0..stacks {
        for slice in 0..slices {
            let a = stack * row + slice;
            let b = (stack + 1) * row + slice;
            let c = (stack + 1) * row + slice + 1;
            let d = stack * row + slice + 1;
            indices.extend_from_slice(&[a, d, c, a, c, b]);
        }
    }

    MeshData { vertices, indices }
}

pub fn compute_aabb(vertices: &[Vertex]) -> Aabb {
    if vertices.is_empty() {
        return Aabb::from_min_max(Vec3::ZERO, Vec3::ZERO);
    }
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for vertex in vertices {
        let p = Vec3::from_array(vertex.pos);
        min = min.min(p);
        max = max.max(p);
    }
    Aabb::from_min_max(min, max)
}

pub fn compute_flat_normals(vertices: &mut [Vertex], indices: &[u32]) {
    let mut accum = vec![Vec3::ZERO; vertices.len()];
    for tri in indices.chunks_exact(3) {
        let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if a >= vertices.len() || b >= vertices.len() || c >= vertices.len() {
            continue;
        }
        let pa = Vec3::from_array(vertices[a].pos);
        let pb = Vec3::from_array(vertices[b].pos);
        let pc = Vec3::from_array(vertices[c].pos);
        let face = (pb - pa).cross(pc - pa);
        if face.length_squared() > 1e-12 {
            accum[a] += face;
            accum[b] += face;
            accum[c] += face;
        }
    }
    for (vertex, normal) in vertices.iter_mut().zip(accum.iter()) {
        let n = normal.normalize_or_zero();
        vertex.normal = if n.length_squared() > 0.5 {
            [n.x, n.y, n.z]
        } else {
            [0.0, 1.0, 0.0]
        };
    }
}

pub fn find_memory_type(
    properties: &vk::PhysicalDeviceMemoryProperties,
    type_filter: u32,
    flags: vk::MemoryPropertyFlags,
) -> u32 {
    for (i, memory_type) in properties.memory_types.iter().enumerate() {
        if (type_filter & (1 << i)) != 0 && memory_type.property_flags.contains(flags) {
            return i as u32;
        }
    }
    panic!("Failed to find suitable Vulkan memory type");
}

pub struct GpuBuffer {
    pub buffer: vk::Buffer,
    pub memory: vk::DeviceMemory,
    pub size: vk::DeviceSize,
    mapped_ptr: Option<*mut u8>,
}

impl GpuBuffer {
    pub unsafe fn new(
        device: &Device,
        instance: &Instance,
        physical_device: vk::PhysicalDevice,
        data: &[u8],
        usage: vk::BufferUsageFlags,
    ) -> Self {
        unsafe {
            let size = (data.len().max(1)) as vk::DeviceSize;
            let buffer_info = vk::BufferCreateInfo::default()
                .size(size)
                .usage(usage)
                .sharing_mode(vk::SharingMode::EXCLUSIVE);
            let buffer = device.create_buffer(&buffer_info, None).unwrap();

            let requirements = device.get_buffer_memory_requirements(buffer);
            let memory_type = find_memory_type(
                &instance.get_physical_device_memory_properties(physical_device),
                requirements.memory_type_bits,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            );

            let alloc_info = vk::MemoryAllocateInfo::default()
                .allocation_size(requirements.size)
                .memory_type_index(memory_type);
            let memory = device.allocate_memory(&alloc_info, None).unwrap();
            device.bind_buffer_memory(buffer, memory, 0).unwrap();

            if !data.is_empty() {
                let mapped = device
                    .map_memory(memory, 0, size, vk::MemoryMapFlags::empty())
                    .unwrap();
                std::ptr::copy_nonoverlapping(data.as_ptr(), mapped as *mut u8, data.len());
                device.unmap_memory(memory);
            }

            Self {
                buffer,
                memory,
                size,
                mapped_ptr: None,
            }
        }
    }

    pub unsafe fn new_uniform(
        device: &Device,
        instance: &Instance,
        physical_device: vk::PhysicalDevice,
        size: vk::DeviceSize,
    ) -> Self {
        unsafe {
            Self::new_mapped(
                device,
                instance,
                physical_device,
                size,
                vk::BufferUsageFlags::UNIFORM_BUFFER,
            )
        }
    }

    /// Create a host-visible, persistently mapped buffer with the given usage.
    pub unsafe fn new_mapped(
        device: &Device,
        instance: &Instance,
        physical_device: vk::PhysicalDevice,
        size: vk::DeviceSize,
        usage: vk::BufferUsageFlags,
    ) -> Self {
        unsafe {
            let size = size.max(1);
            let buffer_info = vk::BufferCreateInfo::default()
                .size(size)
                .usage(usage)
                .sharing_mode(vk::SharingMode::EXCLUSIVE);
            let buffer = device.create_buffer(&buffer_info, None).unwrap();

            let requirements = device.get_buffer_memory_requirements(buffer);
            let memory_type = find_memory_type(
                &instance.get_physical_device_memory_properties(physical_device),
                requirements.memory_type_bits,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            );
            let alloc_info = vk::MemoryAllocateInfo::default()
                .allocation_size(requirements.size)
                .memory_type_index(memory_type);
            let memory = device.allocate_memory(&alloc_info, None).unwrap();
            device.bind_buffer_memory(buffer, memory, 0).unwrap();

            let mapped = device
                .map_memory(memory, 0, size, vk::MemoryMapFlags::empty())
                .unwrap() as *mut u8;
            let mapped_ptr = Some(mapped);
            let result = Self {
                buffer,
                memory,
                size,
                mapped_ptr,
            };
            result.write(&vec![0u8; size as usize]);
            result
        }
    }

    pub fn write(&self, data: &[u8]) {
        let Some(ptr) = self.mapped_ptr else {
            return;
        };
        let len = data.len().min(self.size as usize);
        if len > 0 {
            unsafe {
                std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, len);
            }
        }
    }

    pub unsafe fn destroy(&self, device: &Device) {
        unsafe {
            if self.mapped_ptr.is_some() {
                device.unmap_memory(self.memory);
            }
            device.destroy_buffer(self.buffer, None);
            device.free_memory(self.memory, None);
        }
    }
}

pub unsafe fn upload_to_buffer(
    device: &Device,
    memory: vk::DeviceMemory,
    offset: vk::DeviceSize,
    data: &[u8],
) -> Result<(), String> {
    unsafe {
        if data.is_empty() {
            return Ok(());
        }
        let mapped = device
            .map_memory(memory, offset, data.len() as vk::DeviceSize, vk::MemoryMapFlags::empty())
            .map_err(|err| format!("map_memory failed: {err:?}"))?;
        std::ptr::copy_nonoverlapping(data.as_ptr(), mapped as *mut u8, data.len());
        device.unmap_memory(memory);
        Ok(())
    }
}

pub unsafe fn begin_single_time_commands(
    device: &Device,
    command_pool: vk::CommandPool,
) -> Result<vk::CommandBuffer, String> {
    unsafe {
        let alloc_info = vk::CommandBufferAllocateInfo::default()
            .command_pool(command_pool)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(1);
        let mut buffers = device
            .allocate_command_buffers(&alloc_info)
            .map_err(|err| format!("allocate_command_buffers failed: {err:?}"))?;
        let command_buffer = buffers
            .pop()
            .ok_or_else(|| "no command buffer allocated".to_string())?;
        let begin_info =
            vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
        device
            .begin_command_buffer(command_buffer, &begin_info)
            .map_err(|err| format!("begin_command_buffer failed: {err:?}"))?;
        Ok(command_buffer)
    }
}

pub unsafe fn end_single_time_commands(
    device: &Device,
    command_pool: vk::CommandPool,
    queue: vk::Queue,
    command_buffer: vk::CommandBuffer,
) -> Result<(), String> {
    unsafe {
        device
            .end_command_buffer(command_buffer)
            .map_err(|err| format!("end_command_buffer failed: {err:?}"))?;
        let fence_info = vk::FenceCreateInfo::default();
        let fence = device
            .create_fence(&fence_info, None)
            .map_err(|err| format!("create_fence failed: {err:?}"))?;
        let submit_info =
            vk::SubmitInfo::default().command_buffers(std::slice::from_ref(&command_buffer));
        let submit_result = device
            .queue_submit(queue, &[submit_info], fence)
            .map_err(|err| format!("queue_submit failed: {err:?}"));
        let wait_result = if submit_result.is_ok() {
            device
                .wait_for_fences(&[fence], true, u64::MAX)
                .map_err(|err| format!("wait_for_fences failed: {err:?}"))
        } else {
            Ok(())
        };
        device.destroy_fence(fence, None);
        device.free_command_buffers(command_pool, &[command_buffer]);
        submit_result.and(wait_result)
    }
}

pub struct GpuMesh {
    pub vertex_buffer: GpuBuffer,
    pub index_buffer: GpuBuffer,
    pub index_count: u32,
    pub local_bounds: Aabb,
}

impl GpuMesh {
    pub unsafe fn from_data(
        device: &Device,
        instance: &Instance,
        physical_device: vk::PhysicalDevice,
        data: &MeshData,
    ) -> Self {
        unsafe {
            let vertex_bytes = std::slice::from_raw_parts(
                data.vertices.as_ptr() as *const u8,
                data.vertices.len() * std::mem::size_of::<Vertex>(),
            );
            let index_bytes = std::slice::from_raw_parts(
                data.indices.as_ptr() as *const u8,
                data.indices.len() * std::mem::size_of::<u32>(),
            );
            let vertex_buffer = GpuBuffer::new(
                device,
                instance,
                physical_device,
                vertex_bytes,
                vk::BufferUsageFlags::VERTEX_BUFFER,
            );
            let index_buffer = GpuBuffer::new(
                device,
                instance,
                physical_device,
                index_bytes,
                vk::BufferUsageFlags::INDEX_BUFFER,
            );
            Self {
                vertex_buffer,
                index_buffer,
                index_count: data.indices.len() as u32,
                local_bounds: compute_aabb(&data.vertices),
            }
        }
    }

    pub unsafe fn destroy(&self, device: &Device) {
        unsafe {
            self.vertex_buffer.destroy(device);
            self.index_buffer.destroy(device);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primitives_have_valid_bounds_and_normals() {
        let cube = cube_mesh();
        assert_eq!(cube.vertices.len(), 24);
        assert_eq!(cube.indices.len(), 36);
        let bounds = compute_aabb(&cube.vertices);
        assert!(bounds.contains_point(Vec3::new(0.5, -0.5, 0.5)));

        let plane = plane_mesh(10.0, 4.0);
        assert_eq!(plane.vertices.len(), 4);
        assert_eq!(plane.indices.len(), 6);
        assert!(plane.vertices.iter().all(|v| v.normal == [0.0, 1.0, 0.0]));

        let sphere = uv_sphere_mesh(1.0, 8, 12);
        assert!(!sphere.vertices.is_empty());
        assert!(sphere.indices.len() % 3 == 0);
        let bounds = compute_aabb(&sphere.vertices);
        assert!(bounds.max.x > 0.9 && bounds.min.x < -0.9);
    }

    #[test]
    fn flat_normals_fill_missing_normals() {
        let mut data = plane_mesh(1.0, 1.0);
        for v in &mut data.vertices {
            v.normal = [0.0, 0.0, 0.0];
        }
        compute_flat_normals(&mut data.vertices, &data.indices);
        assert!(data.vertices.iter().all(|v| v.normal[1] > 0.9));
    }
}
