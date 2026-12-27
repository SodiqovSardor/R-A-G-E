#version 450

struct PointLightData {
    vec4 pos_radius;
    vec4 color_intensity;
};

layout(std140, set = 0, binding = 0) uniform SceneUBO {
    mat4 view_proj;
    vec4 camera_pos;
    vec4 sun_dir_intensity;
    vec4 sun_color;
    vec4 ambient_color;
    vec4 fog_color_enabled;
    vec4 fog_params;
    ivec4 light_count;
    PointLightData point_lights[8];
} scene;

layout(set = 1, binding = 0) uniform sampler2D u_albedo;

layout(push_constant) uniform PushConstants {
    mat4 model;
    vec4 base_color;
    vec4 emissive_unlit;
    vec4 surface_params;
} pc;

layout(location = 0) in vec3 frag_world_pos;
layout(location = 1) in vec3 frag_normal;
layout(location = 2) in vec3 frag_color;
layout(location = 3) in vec2 frag_uv;

layout(location = 0) out vec4 out_color;

void main() {
    vec4 tex = texture(u_albedo, frag_uv);
    vec4 albedo = tex * vec4(frag_color, 1.0) * pc.base_color;

    if (pc.surface_params.z > 0.0 && albedo.a < pc.surface_params.z) {
        discard;
    }

    vec3 N = normalize(frag_normal);
    if (!gl_FrontFacing) {
        N = -N;
    }
    vec3 view_dir = normalize(scene.camera_pos.xyz - frag_world_pos);
    float shininess = max(pc.surface_params.y, 1.0);
    float specular_strength = pc.surface_params.x;

    vec3 color;
    if (pc.emissive_unlit.w > 0.5) {
        color = albedo.rgb + pc.emissive_unlit.rgb;
    } else {
        vec3 sun_dir = normalize(scene.sun_dir_intensity.xyz);
        float sun_intensity = scene.sun_dir_intensity.w;
        float sun_ndl = max(dot(N, sun_dir), 0.0);
        vec3 half_vec = normalize(sun_dir + view_dir);
        float sun_spec = pow(max(dot(N, half_vec), 0.0), shininess) * specular_strength * sun_ndl;
        vec3 sun = scene.sun_color.xyz * sun_intensity * (albedo.rgb * sun_ndl + vec3(sun_spec));

        float hemi = clamp(N.y * 0.5 + 0.5, 0.0, 1.0);
        vec3 sky_ambient = scene.ambient_color.xyz;
        vec3 ground_ambient = scene.ambient_color.xyz * scene.ambient_color.w;
        vec3 ambient = mix(ground_ambient, sky_ambient, hemi) * albedo.rgb;

        vec3 point_sum = vec3(0.0);
        int count = clamp(scene.light_count.x, 0, 8);
        for (int i = 0; i < count; ++i) {
            vec3 light_pos = scene.point_lights[i].pos_radius.xyz;
            float radius = max(scene.point_lights[i].pos_radius.w, 0.001);
            vec3 light_color = scene.point_lights[i].color_intensity.xyz
                * scene.point_lights[i].color_intensity.w;
            vec3 to_light = light_pos - frag_world_pos;
            float dist = length(to_light);
            if (dist < radius) {
                vec3 light_dir = to_light / max(dist, 0.0001);
                float ndl = max(dot(N, light_dir), 0.0);
                vec3 half_light = normalize(light_dir + view_dir);
                float spec = pow(max(dot(N, half_light), 0.0), shininess) * specular_strength * ndl;
                float attenuation = clamp(1.0 - dist / radius, 0.0, 1.0);
                attenuation *= attenuation;
                point_sum += light_color * attenuation * (albedo.rgb * ndl + vec3(spec));
            }
        }

        color = ambient + sun + point_sum + pc.emissive_unlit.rgb;
    }

    if (scene.fog_color_enabled.w > 0.5) {
        float dist = length(scene.camera_pos.xyz - frag_world_pos);
        float fog_start = scene.fog_params.x;
        float fog_end = max(scene.fog_params.y, fog_start + 0.0001);
        float fog_amount = clamp((dist - fog_start) / (fog_end - fog_start), 0.0, 1.0);
        color = mix(color, scene.fog_color_enabled.xyz, fog_amount);
    }

    out_color = vec4(color, albedo.a);
}
