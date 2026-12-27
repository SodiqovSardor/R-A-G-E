#version 450

layout(location = 0) in vec2 frag_uv;
layout(location = 1) in vec4 frag_color;

layout(location = 0) out vec4 out_color;

void main() {
    float r2 = dot(frag_uv, frag_uv);
    float falloff = exp(-r2 * 3.0) * (1.0 - smoothstep(0.75, 1.0, r2));
    vec3 color = frag_color.rgb * frag_color.a * falloff;
    out_color = vec4(color, falloff * frag_color.a);
}
