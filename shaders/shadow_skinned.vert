#version 450

layout(location = 0) in vec3 in_pos;
layout(location = 1) in vec3 in_color;
layout(location = 2) in vec3 in_normal;
layout(location = 3) in vec2 in_uv;
layout(location = 4) in uvec4 in_joints;
layout(location = 5) in vec4 in_weights;

struct Instance {
    mat4 model;
    vec4 tint;
    vec4 surface_override;
    vec4 emissive_override;
};

layout(std430, set = 0, binding = 1) readonly buffer Instances {
    Instance instances[];
} instance_data;

layout(std430, set = 0, binding = 3) readonly buffer JointPalettes {
    mat4 joint_matrices[128];
} joint_palette;

layout(push_constant) uniform ShadowPushConstants {
    mat4 light_view_proj;
} pc;

void main() {
    Instance inst = instance_data.instances[gl_InstanceIndex];

    vec4 weights = max(in_weights, vec4(0.0));
    float weight_sum = weights.x + weights.y + weights.z + weights.w;
    if (!(weight_sum > 1e-6)) {
        weights = vec4(1.0, 0.0, 0.0, 0.0);
        weight_sum = 1.0;
    }
    weights /= weight_sum;

    uint j0 = min(in_joints.x, 127u);
    uint j1 = min(in_joints.y, 127u);
    uint j2 = min(in_joints.z, 127u);
    uint j3 = min(in_joints.w, 127u);
    mat4 skin_mat = weights.x * joint_palette.joint_matrices[j0]
        + weights.y * joint_palette.joint_matrices[j1]
        + weights.z * joint_palette.joint_matrices[j2]
        + weights.w * joint_palette.joint_matrices[j3];

    gl_Position = pc.light_view_proj * inst.model * skin_mat * vec4(in_pos, 1.0);
}
