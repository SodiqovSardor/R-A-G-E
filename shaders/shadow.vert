#version 450

layout(location = 0) in vec3 in_pos;
layout(location = 1) in vec3 in_color;
layout(location = 2) in vec3 in_normal;
layout(location = 3) in vec2 in_uv;

struct Instance {
    mat4 model;
    vec4 tint;
    vec4 surface_override;
    vec4 emissive_override;
};

layout(std430, set = 0, binding = 1) readonly buffer Instances {
    Instance instances[];
} instance_data;

layout(push_constant) uniform ShadowPushConstants {
    mat4 light_view_proj;
} pc;

void main() {
    Instance inst = instance_data.instances[gl_InstanceIndex];
    gl_Position = pc.light_view_proj * inst.model * vec4(in_pos, 1.0);
}
