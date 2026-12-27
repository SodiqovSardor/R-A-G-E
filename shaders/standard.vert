#version 450

layout(location = 0) in vec3 in_pos;
layout(location = 1) in vec3 in_color;
layout(location = 2) in vec3 in_normal;
layout(location = 3) in vec2 in_uv;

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

layout(push_constant) uniform PushConstants {
    mat4 model;
    vec4 base_color;
    vec4 emissive_unlit;
    vec4 surface_params;
} pc;

layout(location = 0) out vec3 frag_world_pos;
layout(location = 1) out vec3 frag_normal;
layout(location = 2) out vec3 frag_color;
layout(location = 3) out vec2 frag_uv;

void main() {
    vec4 world_pos = pc.model * vec4(in_pos, 1.0);
    gl_Position = scene.view_proj * world_pos;

    mat3 model3 = mat3(pc.model);
    mat3 normal_matrix = mat3(1.0);
    if (abs(determinant(model3)) > 1e-8) {
        normal_matrix = transpose(inverse(model3));
    }
    vec3 world_normal = normal_matrix * in_normal;
    float normal_len = length(world_normal);
    if (normal_len < 1e-6) {
        world_normal = vec3(0.0, 1.0, 0.0);
    } else {
        world_normal = world_normal / normal_len;
    }

    frag_world_pos = world_pos.xyz;
    frag_normal = world_normal;
    frag_color = in_color;
    frag_uv = in_uv;
}
