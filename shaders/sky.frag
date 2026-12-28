#version 450

struct PointLightData {
    vec4 pos_radius;
    vec4 color_intensity;
};

layout(std140, set = 0, binding = 0) uniform SceneUBO {
    mat4 view_proj;
    mat4 inv_view_proj;
    mat4 shadow_view_proj;
    vec4 camera_pos;
    vec4 sun_dir_intensity;
    vec4 sun_color;
    vec4 ambient_color;
    vec4 fog_color_enabled;
    vec4 fog_params;
    ivec4 light_count;
    vec4 shadow_params;
    vec4 sky_params;
    PointLightData point_lights[8];
} scene;

layout(location = 0) in vec2 frag_ndc;
layout(location = 0) out vec4 out_color;

// Shared procedural sky gradient + sun lobe (mirrored in standard.frag).
vec3 procedural_sky(vec3 dir, float sun_blur) {
    vec3 horizon = scene.fog_color_enabled.w > 0.5
        ? scene.fog_color_enabled.xyz
        : vec3(0.45, 0.58, 0.78);
    vec3 zenith = mix(horizon, vec3(0.09, 0.20, 0.52), 0.75);
    float h = clamp(dir.y, -1.0, 1.0);
    vec3 sky;
    if (h >= 0.0) {
        sky = mix(horizon, zenith, pow(h, 0.55));
    } else {
        sky = mix(horizon, horizon * 0.35, clamp(-h * 2.5, 0.0, 1.0));
    }

    vec3 sun_dir = normalize(scene.sun_dir_intensity.xyz);
    float sun_dot = max(dot(dir, sun_dir), 0.0);
    float sun_strength = scene.sun_dir_intensity.w;
    float tight = pow(sun_dot, 512.0) * 6.0;
    float wide = pow(sun_dot, 24.0) * 0.35;
    float blur = clamp(sun_blur, 0.0, 1.0);
    float lobe = mix(tight, wide, blur) + wide * (1.0 - blur);
    sky += scene.sun_color.xyz * sun_strength * lobe;
    return sky;
}

void main() {
    vec4 far_clip = scene.inv_view_proj * vec4(frag_ndc, 1.0, 1.0);
    vec3 world = far_clip.xyz / max(abs(far_clip.w), 1e-5) * sign(far_clip.w == 0.0 ? 1.0 : far_clip.w);
    vec3 dir = world - scene.camera_pos.xyz;
    float len = length(dir);
    dir = len > 1e-5 ? dir / len : vec3(0.0, 1.0, 0.0);

    out_color = vec4(procedural_sky(dir, 0.0), 1.0);
}
