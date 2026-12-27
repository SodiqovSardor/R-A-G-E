#version 450

struct Particle {
    vec4 pos_life;
    vec4 vel_age;
    vec4 color;
    vec4 size_params;
};

layout(std140, set = 0, binding = 0) uniform ParticleUBO {
    mat4 view_proj;
    mat4 inv_view_proj;
    vec4 camera_pos;
    vec4 camera_right;
    vec4 camera_up;
    vec4 sim_params;
    vec4 bounds;
    vec4 resolution;
    vec4 depth_params;
    ivec4 counts;
} u;

layout(std430, set = 0, binding = 1) readonly buffer Particles {
    Particle particles[];
} particle_buf;

layout(std430, set = 0, binding = 2) readonly buffer LiveIndices {
    uint live_indices[];
} live_buf;

layout(location = 0) out vec2 frag_uv;
layout(location = 1) out vec4 frag_color;

void main() {
    uint index = live_buf.live_indices[gl_InstanceIndex];
    Particle p = particle_buf.particles[index];
    const vec2 corners[6] = vec2[6](
        vec2(-1.0, -1.0),
        vec2(1.0, -1.0),
        vec2(1.0, 1.0),
        vec2(-1.0, -1.0),
        vec2(1.0, 1.0),
        vec2(-1.0, 1.0)
    );
    vec2 corner = corners[gl_VertexIndex % 6];

    float max_life = max(p.size_params.w, 0.001);
    float life_t = clamp(p.pos_life.w / max_life, 0.0, 1.0);
    float age_t = 1.0 - life_t;
    float size = mix(p.size_params.x, p.size_params.y, age_t);
    vec3 world_pos = p.pos_life.xyz
        + (u.camera_right.xyz * corner.x + u.camera_up.xyz * corner.y) * (size * 0.5);
    gl_Position = u.view_proj * vec4(world_pos, 1.0);

    frag_uv = corner;
    float fade = smoothstep(0.0, 0.2, life_t);
    frag_color = vec4(p.color.rgb, p.color.a * fade);
}
