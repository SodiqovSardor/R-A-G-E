use ash::{Device, Entry, Instance, khr::surface, vk};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use std::ffi::{CStr, c_char};
use winit::window::Window;

use crate::renderer::config::OptionalFeatures;

fn enabled_instance_layers(entry: &Entry) -> Vec<*const c_char> {
    #[cfg(debug_assertions)]
    {
        let wanted = c"VK_LAYER_KHRONOS_validation";
        let available = unsafe { entry.enumerate_instance_layer_properties() }
            .map(|layers| {
                layers.iter().any(|layer| {
                    let name = unsafe { CStr::from_ptr(layer.layer_name.as_ptr()) };
                    name == wanted
                })
            })
            .unwrap_or(false);

        if available {
            return vec![wanted.as_ptr()];
        }
        eprintln!(
            "Warning: Vulkan validation layer {:?} not available; continuing without it.",
            wanted
        );
    }

    #[cfg(not(debug_assertions))]
    {
        let _ = entry;
    }

    Vec::new()
}

#[derive(Clone, Copy, Debug)]
pub struct DeviceLimits {
    /// Public device metadata reserved for custom dynamic-buffer layouts.
    #[allow(dead_code)]
    pub min_uniform_buffer_offset_alignment: u64,
    /// Public device metadata reserved for custom dynamic-buffer layouts.
    #[allow(dead_code)]
    pub min_storage_buffer_offset_alignment: u64,
    pub max_compute_work_group_invocations: u32,
    pub max_compute_work_group_count: [u32; 3],
    pub max_per_stage_descriptor_storage_buffers: u32,
    pub max_storage_buffer_range: u32,
}

pub struct VulkanContext {
    _entry: Entry,
    pub instance: Instance,
    pub surface_loader: surface::Instance,
    pub surface: vk::SurfaceKHR,
    pub physical_device: vk::PhysicalDevice,
    pub device: Device,
    pub queue: vk::Queue,
    pub queue_family_index: u32,
    pub queue_supports_compute: bool,
    pub sampler_anisotropy_supported: bool,
    pub max_anisotropy: f32,
    /// Public feature report reserved for feature-dependent game tooling.
    #[allow(dead_code)]
    pub optional_features: OptionalFeatures,
    pub limits: DeviceLimits,
}

impl VulkanContext {
    pub fn new(window: &Window) -> Self {
        unsafe {
            let entry = Entry::load().expect("Failed to load Vulkan library");

            let app_info = vk::ApplicationInfo::default()
                .application_name(c"R-A-G-E")
                .application_version(vk::make_api_version(0, 0, 1, 0))
                .engine_name(c"R-A-G-E")
                .engine_version(vk::make_api_version(0, 0, 1, 0))
                .api_version(vk::API_VERSION_1_2);

            let display_handle = window.display_handle().unwrap().as_raw();
            let window_handle = window.window_handle().unwrap().as_raw();

            let extensions = ash_window::enumerate_required_extensions(display_handle)
                .expect("Failed to enumerate required surface extensions")
                .to_vec();

            let validation_layers = enabled_instance_layers(&entry);

            let create_info = vk::InstanceCreateInfo::default()
                .application_info(&app_info)
                .enabled_extension_names(&extensions)
                .enabled_layer_names(&validation_layers);

            let instance = entry
                .create_instance(&create_info, None)
                .expect("Failed to create Vulkan instance");

            let surface_loader = surface::Instance::new(&entry, &instance);
            let surface =
                ash_window::create_surface(&entry, &instance, display_handle, window_handle, None)
                    .expect("Failed to create Wayland Vulkan surface");

            let pdevices = instance
                .enumerate_physical_devices()
                .expect("No Vulkan GPUs found");

            // Prefer a graphics queue that also supports compute and present.
            // Never assume a separate async compute queue exists.
            let mut best: Option<(vk::PhysicalDevice, u32, bool)> = None;
            for p in pdevices {
                let qprops = instance.get_physical_device_queue_family_properties(p);
                for (index, info) in qprops.iter().enumerate() {
                    let graphics = info.queue_flags.contains(vk::QueueFlags::GRAPHICS);
                    let compute = info.queue_flags.contains(vk::QueueFlags::COMPUTE);
                    let present = surface_loader
                        .get_physical_device_surface_support(p, index as u32, surface)
                        .unwrap_or(false);
                    if !(graphics && present) {
                        continue;
                    }
                    if compute {
                        best = Some((p, index as u32, true));
                        break;
                    }
                    if best.is_none() {
                        best = Some((p, index as u32, false));
                    }
                }
                if let Some((_, _, true)) = best {
                    break;
                }
            }
            let (physical_device, queue_family_index, queue_supports_compute) =
                best.expect("No suitable GPU found");

            let gpu_props = instance.get_physical_device_properties(physical_device);
            let gpu_name = CStr::from_ptr(gpu_props.device_name.as_ptr());
            println!("Vulkan GPU: {:?}", gpu_name);
            let max_anisotropy = gpu_props.limits.max_sampler_anisotropy;
            let raw_limits = gpu_props.limits;
            let limits = DeviceLimits {
                min_uniform_buffer_offset_alignment: raw_limits
                    .min_uniform_buffer_offset_alignment
                    .max(1),
                min_storage_buffer_offset_alignment: raw_limits
                    .min_storage_buffer_offset_alignment
                    .max(1),
                max_compute_work_group_invocations: raw_limits
                    .max_compute_work_group_invocations
                    .max(1),
                max_compute_work_group_count: [
                    raw_limits.max_compute_work_group_count[0].max(1),
                    raw_limits.max_compute_work_group_count[1].max(1),
                    raw_limits.max_compute_work_group_count[2].max(1),
                ],
                max_per_stage_descriptor_storage_buffers: raw_limits
                    .max_per_stage_descriptor_storage_buffers,
                max_storage_buffer_range: raw_limits.max_storage_buffer_range,
            };

            let supported_features = instance.get_physical_device_features(physical_device);
            let optional_features = OptionalFeatures::from_device_features(&supported_features);
            let sampler_anisotropy_supported = optional_features.sampler_anisotropy;
            let enabled_features = optional_features.apply(vk::PhysicalDeviceFeatures::default());

            let priorities = [1.0_f32];
            let queue_info = [vk::DeviceQueueCreateInfo::default()
                .queue_family_index(queue_family_index)
                .queue_priorities(&priorities)];

            let device_extensions = [ash::khr::swapchain::NAME.as_ptr()];
            let device_create_info = vk::DeviceCreateInfo::default()
                .queue_create_infos(&queue_info)
                .enabled_extension_names(&device_extensions)
                .enabled_features(&enabled_features);

            let device = instance
                .create_device(physical_device, &device_create_info, None)
                .expect("Failed to create logical device");

            let queue = device.get_device_queue(queue_family_index, 0);

            Self {
                _entry: entry,
                instance,
                surface_loader,
                surface,
                physical_device,
                device,
                queue,
                queue_family_index,
                queue_supports_compute,
                sampler_anisotropy_supported,
                max_anisotropy,
                optional_features,
                limits,
            }
        }
    }
}

impl Drop for VulkanContext {
    fn drop(&mut self) {
        unsafe {
            let _ = self.device.device_wait_idle();
            self.device.destroy_device(None);
            self.surface_loader.destroy_surface(self.surface, None);
            self.instance.destroy_instance(None);
        }
    }
}
