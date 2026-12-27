#version 450

layout(set = 0, binding = 0) uniform sampler2D u_hdr;
layout(set = 0, binding = 1) uniform sampler2D u_bloom;

layout(push_constant) uniform PostPushConstants {
    vec4 params; // x exposure, y bloom strength, z gamma encode, w unused
} pc;

layout(location = 0) in vec2 frag_uv;
layout(location = 0) out vec4 out_color;

vec3 aces_filmic(vec3 x) {
    const float a = 2.51;
    const float b = 0.03;
    const float c = 2.43;
    const float d = 0.59;
    const float e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), 0.0, 1.0);
}

void main() {
    vec3 hdr = texture(u_hdr, frag_uv).rgb;
    vec3 color = hdr;
    if (pc.params.y > 0.0) {
        vec3 bloom = texture(u_bloom, frag_uv).rgb;
        color += bloom * pc.params.y;
    }
    color *= max(pc.params.x, 0.0001);
    color = aces_filmic(color);
    if (pc.params.z > 0.5) {
        color = pow(color, vec3(1.0 / 2.2));
    }
    out_color = vec4(color, 1.0);
}
