#version 450

layout(location = 0) in vec3 in_pos;
layout(location = 1) in vec3 in_color;
layout(location = 2) in vec3 in_normal;
layout(location = 3) in vec2 in_uv;
layout(location = 4) in uvec4 in_joints;
layout(location = 5) in vec4 in_weights;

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

struct Instance {
    mat4 model;
    vec4 tint;
    // x metallic override (< 0 keeps material), y roughness override (< 0 keeps material),
    // z emissive override flag, w unused.
    vec4 surface_override;
    // rgb emissive override (linear HDR).
    vec4 emissive_override;
};

layout(std430, set = 0, binding = 1) readonly buffer Instances {
    Instance instances[];
} instance_data;

// Dynamic storage buffer: the binding range is one joint palette slot
// (128 mat4 = 8192 bytes) and the dynamic offset selects the slot.
layout(std430, set = 0, binding = 3) readonly buffer JointPalettes {
    mat4 joint_matrices[128];
} joint_palette;

layout(push_constant) uniform PushConstants {
    vec4 base_color;
    vec4 emissive_unlit;
    vec4 surface_params;
    vec4 extra;
} pc;

layout(location = 0) out vec3 frag_world_pos;
layout(location = 1) out vec3 frag_normal;
layout(location = 2) out vec3 frag_color;
layout(location = 3) out vec2 frag_uv;
layout(location = 4) out float frag_tint_alpha;
layout(location = 5) flat out vec4 frag_surface_override;
layout(location = 6) flat out vec4 frag_emissive_override;

void main() {
    Instance inst = instance_data.instances[gl_InstanceIndex];

    // Normalize weights defensively; CPU data is already normalized.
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

    // Entity model applies once after mesh-local skinning.
    mat4 skinned_model = inst.model * skin_mat;
    vec4 world_pos = skinned_model * vec4(in_pos, 1.0);
    gl_Position = scene.view_proj * world_pos;

    // Inverse-transpose of the upper 3x3 of model * skin, guarded against
    // singular/degenerate matrices and zero-length normals.
    mat3 model3 = mat3(skinned_model);
    mat3 normal_matrix = mat3(1.0);
    float det = determinant(model3);
    if (abs(det) > 1e-8) {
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
    frag_color = in_color * inst.tint.rgb;
    frag_uv = in_uv;
    frag_tint_alpha = inst.tint.a;
    frag_surface_override = inst.surface_override;
    frag_emissive_override = inst.emissive_override;
}
