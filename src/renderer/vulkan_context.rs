use ash::{Device, Entry, Instance, khr::surface, vk};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use std::ffi::{CStr, c_char};
use winit::window::Window;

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

pub struct VulkanContext {
    _entry: Entry,
    pub instance: Instance,
    pub surface_loader: surface::Instance,
    pub surface: vk::SurfaceKHR,
    pub physical_device: vk::PhysicalDevice,
    pub device: Device,
    pub queue: vk::Queue,
    pub queue_family_index: u32,
    pub sampler_anisotropy_supported: bool,
    pub max_anisotropy: f32,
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

            let (physical_device, queue_family_index) = pdevices
                .into_iter()
                .find_map(|p| {
                    let qprops = instance.get_physical_device_queue_family_properties(p);
                    qprops.iter().enumerate().find_map(|(i, info)| {
                        let supports_graphics = info.queue_flags.contains(vk::QueueFlags::GRAPHICS);
                        let supports_present = surface_loader
                            .get_physical_device_surface_support(p, i as u32, surface)
                            .unwrap_or(false);
                        if supports_graphics && supports_present {
                            Some((p, i as u32))
                        } else {
                            None
                        }
                    })
                })
                .expect("No suitable GPU found");

            let gpu_props = instance.get_physical_device_properties(physical_device);
            let gpu_name = CStr::from_ptr(gpu_props.device_name.as_ptr());
            println!("Vulkan GPU: {:?}", gpu_name);
            let max_anisotropy = gpu_props.limits.max_sampler_anisotropy;

            let supported_features = instance.get_physical_device_features(physical_device);
            let sampler_anisotropy_supported = supported_features.sampler_anisotropy != 0;
            let mut enabled_features = vk::PhysicalDeviceFeatures::default();
            if sampler_anisotropy_supported {
                enabled_features = enabled_features.sampler_anisotropy(true);
            }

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
                sampler_anisotropy_supported,
                max_anisotropy,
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
