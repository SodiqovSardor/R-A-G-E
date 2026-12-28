use ash::vk;

/// Named quality tiers for the main cost knobs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderPreset {
    Low,
    Balanced,
    Ultra,
}

impl RenderPreset {
    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "LOW",
            Self::Balanced => "BALANCED",
            Self::Ultra => "ULTRA",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Low => Self::Balanced,
            Self::Balanced => Self::Ultra,
            Self::Ultra => Self::Low,
        }
    }

    pub fn render_config(self) -> RenderConfig {
        let (shadow_resolution, bloom_mip_count, max_particles, depth_collision_enabled, fxaa_enabled) =
            match self {
                Self::Low => (1024, 2, 16_384, false, false),
                Self::Balanced => (2048, 4, 65_536, true, true),
                Self::Ultra => (4096, 5, 131_072, true, true),
            };
        RenderConfig {
            preset: self,
            shadow_resolution,
            bloom_mip_count,
            max_particles,
            use_compute_particles: true,
            depth_collision_enabled,
            fxaa_enabled,
        }
    }
}

/// Tunable settings for heavy render passes. Low-end / mobile presets can
/// change every pass from this one struct.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderConfig {
    /// Named quality tier last applied by the renderer.
    pub preset: RenderPreset,
    /// Shadow map resolution: 0 disables shadows. Typical values: 1024, 2048, 4096.
    pub shadow_resolution: u32,
    /// Bloom chain mip count in `0..=5`. Zero disables bloom.
    pub bloom_mip_count: u32,
    /// Maximum GPU particle count. Default is 65,536.
    pub max_particles: u32,
    /// Use the compute-shader particle simulation path when the device allows it.
    pub use_compute_particles: bool,
    /// Allow particles to sample the scene depth buffer for screen-space bounce.
    pub depth_collision_enabled: bool,
    /// Inline post-ACES FXAA toggle.
    pub fxaa_enabled: bool,
}

impl Default for RenderConfig {
    fn default() -> Self {
        RenderPreset::Balanced.render_config()
    }
}

impl RenderConfig {
    /// Clamp fields to supported ranges.
    pub fn sanitized(mut self) -> Self {
        self.shadow_resolution = match self.shadow_resolution {
            0 => 0,
            value => value.clamp(256, 4096),
        };
        self.bloom_mip_count = self.bloom_mip_count.min(5);
        self.max_particles = self.max_particles.clamp(1, 1_048_576);
        self
    }
}

/// Live per-frame statistics for HUD telemetry.
#[derive(Clone, Copy, Debug)]
pub struct Telemetry {
    pub draw_calls: u32,
    pub culled_entities: u32,
    pub triangles: u64,
    pub particle_capacity: u32,
    pub particles_alive: u32,
    pub shadow_resolution: u32,
    pub bloom_mips: u32,
    pub exposure: f32,
    /// Public diagnostics field reserved for debug overlays.
    #[allow(dead_code)]
    pub gpu_particles_enabled: bool,
    pub fxaa_enabled: bool,
    /// Public diagnostics field reserved for debug overlays.
    #[allow(dead_code)]
    pub hdr_format: vk::Format,
}

impl Default for Telemetry {
    fn default() -> Self {
        Self {
            draw_calls: 0,
            culled_entities: 0,
            triangles: 0,
            particle_capacity: 0,
            particles_alive: 0,
            shadow_resolution: 0,
            bloom_mips: 0,
            exposure: 1.0,
            gpu_particles_enabled: false,
            fxaa_enabled: false,
            hdr_format: vk::Format::UNDEFINED,
        }
    }
}

/// Preferred depth formats in order.
pub const DEPTH_FORMAT_CANDIDATES: [vk::Format; 3] = [
    vk::Format::D32_SFLOAT,
    vk::Format::D24_UNORM_S8_UINT,
    vk::Format::D16_UNORM,
];

/// Preferred HDR color formats in order.
pub const HDR_FORMAT_CANDIDATES: [vk::Format; 4] = [
    vk::Format::R16G16B16A16_SFLOAT,
    vk::Format::R32G32B32A32_SFLOAT,
    vk::Format::R16G16B16A16_UNORM,
    vk::Format::R8G8B8A8_UNORM,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HdrFormatChoice {
    pub format: vk::Format,
    /// True when linear filtering is supported for sampled images of this format.
    pub linear_filter: bool,
}

/// Pure depth format selection helper. Picks the first candidate with
/// `DEPTH_STENCIL_ATTACHMENT_BIT` (and `SAMPLED_IMAGE_BIT` for shadow reads
/// when `require_sampled` is true).
pub fn select_depth_format<F>(mut features_of: F, require_sampled: bool) -> vk::Format
where
    F: FnMut(vk::Format) -> vk::FormatFeatureFlags,
{
    for format in DEPTH_FORMAT_CANDIDATES {
        let features = features_of(format);
        if !features.contains(vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT) {
            continue;
        }
        if require_sampled && !features.contains(vk::FormatFeatureFlags::SAMPLED_IMAGE) {
            continue;
        }
        return format;
    }
    // Last resort: first attachment-capable format, otherwise D32_SFLOAT.
    for format in DEPTH_FORMAT_CANDIDATES {
        if features_of(format).contains(vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT) {
            return format;
        }
    }
    vk::Format::D32_SFLOAT
}

/// Pure HDR color format selection helper. Requires color attachment and
/// sampled image support. Reports whether linear filtering is available so
/// bloom samplers can fall back to nearest filtering.
pub fn select_hdr_format<F>(mut features_of: F) -> HdrFormatChoice
where
    F: FnMut(vk::Format) -> vk::FormatFeatureFlags,
{
    let required = vk::FormatFeatureFlags::COLOR_ATTACHMENT | vk::FormatFeatureFlags::SAMPLED_IMAGE;
    for format in HDR_FORMAT_CANDIDATES {
        let features = features_of(format);
        if !features.contains(required) {
            continue;
        }
        return HdrFormatChoice {
            format,
            linear_filter: features.contains(vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR),
        };
    }
    HdrFormatChoice {
        format: vk::Format::R8G8B8A8_UNORM,
        linear_filter: false,
    }
}

pub fn choose_depth_format(instance: &ash::Instance, physical_device: vk::PhysicalDevice) -> vk::Format {
    select_depth_format(
        |format| unsafe {
            instance.get_physical_device_format_properties(physical_device, format).optimal_tiling_features
        },
        true,
    )
}

pub fn choose_hdr_format(instance: &ash::Instance, physical_device: vk::PhysicalDevice) -> HdrFormatChoice {
    select_hdr_format(|format| unsafe {
        instance.get_physical_device_format_properties(physical_device, format).optimal_tiling_features
    })
}

/// Clamp a requested swapchain image count into `[min, max]`.
/// `max == 0` means unbounded.
pub fn clamp_image_count(min_image_count: u32, max_image_count: u32, wanted: u32) -> u32 {
    let lower = min_image_count.max(1);
    let upper = if max_image_count == 0 {
        u32::MAX
    } else {
        max_image_count.max(lower)
    };
    wanted.max(lower).min(upper)
}

/// Prefer MAILBOX, then FIFO, then any supported present mode.
pub fn choose_present_mode(modes: &[vk::PresentModeKHR]) -> vk::PresentModeKHR {
    if modes.contains(&vk::PresentModeKHR::MAILBOX) {
        vk::PresentModeKHR::MAILBOX
    } else if modes.contains(&vk::PresentModeKHR::FIFO) || modes.is_empty() {
        vk::PresentModeKHR::FIFO
    } else {
        modes[0]
    }
}

/// Choose a supported composite alpha mode, preferring OPAQUE.
pub fn choose_composite_alpha(supported: vk::CompositeAlphaFlagsKHR) -> vk::CompositeAlphaFlagsKHR {
    let candidates = [
        vk::CompositeAlphaFlagsKHR::OPAQUE,
        vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED,
        vk::CompositeAlphaFlagsKHR::POST_MULTIPLIED,
        vk::CompositeAlphaFlagsKHR::INHERIT,
    ];
    for candidate in candidates {
        if supported.contains(candidate) {
            return candidate;
        }
    }
    vk::CompositeAlphaFlagsKHR::OPAQUE
}

/// Choose a queue family that has GRAPHICS + COMPUTE (+ present). If no family
/// has compute together with graphics/present, fall back to graphics+present.
#[allow(dead_code)] // Public capability helper reserved for custom renderer setups.
pub fn choose_queue_family<F>(mut supports: F) -> Option<(u32, bool)>
where
    F: FnMut(u32) -> (bool, bool, bool),
{
    let mut fallback: Option<u32> = None;
    let mut index = 0u32;
    loop {
        let (graphics, compute, present) = supports(index);
        if !graphics && !compute && !present && index > 16 {
            break;
        }
        if graphics && present {
            if compute {
                return Some((index, true));
            }
            if fallback.is_none() {
                fallback = Some(index);
            }
        }
        index += 1;
        if index >= 32 {
            break;
        }
    }
    fallback.map(|index| (index, false))
}

/// Align a byte offset up to `alignment`. Returns `value` when alignment is 0.
#[allow(dead_code)] // Public alignment helper used by tests and custom buffer layouts.
pub fn align_up(value: u64, alignment: u64) -> u64 {
    let alignment = alignment.max(1);
    let rem = value % alignment;
    if rem == 0 {
        value
    } else {
        value + (alignment - rem)
    }
}

/// Optional device features we enable only when reported as supported.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OptionalFeatures {
    pub sampler_anisotropy: bool,
    pub fill_mode_non_solid: bool,
    pub depth_clamp: bool,
    pub draw_indirect_first_instance: bool,
}

impl OptionalFeatures {
    pub fn from_device_features(features: &vk::PhysicalDeviceFeatures) -> Self {
        Self {
            sampler_anisotropy: features.sampler_anisotropy != 0,
            fill_mode_non_solid: features.fill_mode_non_solid != 0,
            depth_clamp: features.depth_clamp != 0,
            draw_indirect_first_instance: features.draw_indirect_first_instance != 0,
        }
    }

    pub fn apply(&self, mut features: vk::PhysicalDeviceFeatures) -> vk::PhysicalDeviceFeatures {
        features.sampler_anisotropy = self.sampler_anisotropy as u32;
        features.fill_mode_non_solid = self.fill_mode_non_solid as u32;
        features.depth_clamp = self.depth_clamp as u32;
        features.draw_indirect_first_instance = self.draw_indirect_first_instance as u32;
        features
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn features(flags: vk::FormatFeatureFlags) -> vk::FormatFeatureFlags {
        flags
    }

    #[test]
    fn depth_format_selection_falls_back_in_order() {
        let d32 = vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT
            | vk::FormatFeatureFlags::SAMPLED_IMAGE;
        let d24 = d32;
        let d16 = d32;
        let empty = vk::FormatFeatureFlags::empty();
        assert_eq!(
            select_depth_format(
                |f| match f {
                    vk::Format::D32_SFLOAT => d32,
                    vk::Format::D24_UNORM_S8_UINT => d24,
                    vk::Format::D16_UNORM => d16,
                    _ => empty,
                },
                true
            ),
            vk::Format::D32_SFLOAT
        );
        assert_eq!(
            select_depth_format(
                |f| match f {
                    vk::Format::D32_SFLOAT => empty,
                    vk::Format::D24_UNORM_S8_UINT => d24,
                    vk::Format::D16_UNORM => d16,
                    _ => empty,
                },
                true
            ),
            vk::Format::D24_UNORM_S8_UINT
        );
        assert_eq!(
            select_depth_format(
                |f| match f {
                    vk::Format::D32_SFLOAT => empty,
                    vk::Format::D24_UNORM_S8_UINT => empty,
                    vk::Format::D16_UNORM => d16,
                    _ => empty,
                },
                false
            ),
            vk::Format::D16_UNORM
        );
    }

    #[test]
    fn hdr_format_selection_reports_linear_filter_support() {
        let color_only = features(vk::FormatFeatureFlags::COLOR_ATTACHMENT);
        let sampled = features(
            vk::FormatFeatureFlags::COLOR_ATTACHMENT | vk::FormatFeatureFlags::SAMPLED_IMAGE,
        );
        let linear = features(
            vk::FormatFeatureFlags::COLOR_ATTACHMENT
                | vk::FormatFeatureFlags::SAMPLED_IMAGE
                | vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR,
        );
        let choice = select_hdr_format(|f| match f {
            vk::Format::R16G16B16A16_SFLOAT => linear,
            vk::Format::R32G32B32A32_SFLOAT => sampled,
            _ => color_only,
        });
        assert_eq!(choice.format, vk::Format::R16G16B16A16_SFLOAT);
        assert!(choice.linear_filter);

        let choice = select_hdr_format(|f| match f {
            vk::Format::R16G16B16A16_SFLOAT => color_only,
            vk::Format::R32G32B32A32_SFLOAT => sampled,
            _ => color_only,
        });
        assert_eq!(choice.format, vk::Format::R32G32B32A32_SFLOAT);
        assert!(!choice.linear_filter);

        let choice = select_hdr_format(|_| color_only);
        assert_eq!(choice.format, vk::Format::R8G8B8A8_UNORM);
        assert!(!choice.linear_filter);
    }

    #[test]
    fn swapchain_helpers_clamp_and_fall_back() {
        assert_eq!(clamp_image_count(2, 0, 3), 3);
        assert_eq!(clamp_image_count(2, 2, 3), 2);
        assert_eq!(clamp_image_count(3, 4, 1), 3);
        assert_eq!(clamp_image_count(2, 3, 99), 3);

        assert_eq!(
            choose_present_mode(&[vk::PresentModeKHR::FIFO, vk::PresentModeKHR::MAILBOX]),
            vk::PresentModeKHR::MAILBOX
        );
        assert_eq!(
            choose_present_mode(&[vk::PresentModeKHR::IMMEDIATE]),
            vk::PresentModeKHR::IMMEDIATE
        );
        assert_eq!(choose_present_mode(&[]), vk::PresentModeKHR::FIFO);

        assert_eq!(
            choose_composite_alpha(vk::CompositeAlphaFlagsKHR::INHERIT),
            vk::CompositeAlphaFlagsKHR::INHERIT
        );
        assert_eq!(
            choose_composite_alpha(
                vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED | vk::CompositeAlphaFlagsKHR::OPAQUE
            ),
            vk::CompositeAlphaFlagsKHR::OPAQUE
        );
        assert_eq!(align_up(0, 256), 0);
        assert_eq!(align_up(1, 256), 256);
        assert_eq!(align_up(256, 256), 256);
        assert_eq!(align_up(5, 0), 5);
    }

    #[test]
    fn queue_selection_prefers_graphics_compute_present() {
        let chosen = choose_queue_family(|index| match index {
            0 => (true, false, true),
            1 => (true, true, true),
            _ => (false, false, false),
        });
        assert_eq!(chosen, Some((1, true)));

        let chosen = choose_queue_family(|index| match index {
            0 => (true, false, true),
            _ => (false, false, false),
        });
        assert_eq!(chosen, Some((0, false)));
    }

    #[test]
    fn render_presets_define_expected_tiers() {
        let low = RenderPreset::Low.render_config();
        assert_eq!(low.preset, RenderPreset::Low);
        assert_eq!(low.shadow_resolution, 1024);
        assert_eq!(low.bloom_mip_count, 2);
        assert_eq!(low.max_particles, 16_384);
        assert!(!low.depth_collision_enabled);
        assert!(!low.fxaa_enabled);

        let balanced = RenderPreset::Balanced.render_config();
        assert_eq!(balanced.preset, RenderPreset::Balanced);
        assert_eq!(balanced.shadow_resolution, 2048);
        assert_eq!(balanced.bloom_mip_count, 4);
        assert_eq!(balanced.max_particles, 65_536);
        assert!(balanced.depth_collision_enabled);
        assert!(balanced.fxaa_enabled);
        assert_eq!(RenderConfig::default(), balanced);

        let ultra = RenderPreset::Ultra.render_config();
        assert_eq!(ultra.preset, RenderPreset::Ultra);
        assert_eq!(ultra.shadow_resolution, 4096);
        assert_eq!(ultra.bloom_mip_count, 5);
        assert_eq!(ultra.max_particles, 131_072);
        assert!(ultra.depth_collision_enabled);
        assert!(ultra.fxaa_enabled);

        assert_eq!(RenderPreset::Low.next(), RenderPreset::Balanced);
        assert_eq!(RenderPreset::Balanced.next(), RenderPreset::Ultra);
        assert_eq!(RenderPreset::Ultra.next(), RenderPreset::Low);
    }

    #[test]
    fn optional_features_only_enable_reported_capabilities() {
        let reported = vk::PhysicalDeviceFeatures::default()
            .sampler_anisotropy(true)
            .depth_clamp(true);
        let optional = OptionalFeatures::from_device_features(&reported);
        assert!(optional.sampler_anisotropy);
        assert!(optional.depth_clamp);
        assert!(!optional.fill_mode_non_solid);
        assert!(!optional.draw_indirect_first_instance);
        let enabled = optional.apply(vk::PhysicalDeviceFeatures::default());
        assert_eq!(enabled.sampler_anisotropy, 1);
        assert_eq!(enabled.fill_mode_non_solid, 0);
    }
}
