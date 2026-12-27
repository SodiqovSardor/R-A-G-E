#version 450

layout(set = 0, binding = 0) uniform sampler2D u_src;

layout(push_constant) uniform BloomPushConstants {
    vec4 params; // x,y source texel size, z,w unused
} pc;

layout(location = 0) in vec2 frag_uv;
layout(location = 0) out vec4 out_color;

void main() {
    vec2 texel = pc.params.xy;
    vec3 color = texture(u_src, frag_uv + vec2(-texel.x, -texel.y)).rgb;
    color += texture(u_src, frag_uv + vec2(texel.x, -texel.y)).rgb;
    color += texture(u_src, frag_uv + vec2(-texel.x, texel.y)).rgb;
    color += texture(u_src, frag_uv + vec2(texel.x, texel.y)).rgb;
    out_color = vec4(color * 0.25, 1.0);
}
