#version 450

layout(set = 0, binding = 0) uniform sampler2D u_hdr;
layout(set = 0, binding = 1) uniform sampler2D u_bloom;

layout(push_constant) uniform PostPushConstants {
    vec4 params; // x exposure, y bloom strength, z gamma encode, w unused
    vec4 fxaa;   // x enabled, y inverse width, z inverse height, w unused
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

vec3 tonemapped_sample(vec2 uv) {
    vec3 hdr = texture(u_hdr, uv).rgb;
    if (pc.params.y > 0.0) {
        vec3 bloom = texture(u_bloom, uv).rgb;
        hdr += bloom * pc.params.y;
    }
    hdr *= max(pc.params.x, 0.0001);
    return aces_filmic(hdr);
}

float perceptual_luma(vec3 rgb) {
    return dot(sqrt(clamp(rgb, 0.0, 1.0)), vec3(0.299, 0.587, 0.114));
}

void main() {
    vec3 center = tonemapped_sample(frag_uv);
    vec3 color = center;

    // Branch uniformly on the push constant: disabled FXAA costs zero extra taps.
    if (pc.fxaa.x > 0.5) {
        vec2 inv_res = max(pc.fxaa.yz, vec2(1e-6));
        vec3 rgb_n = tonemapped_sample(frag_uv + vec2(0.0, -inv_res.y));
        vec3 rgb_s = tonemapped_sample(frag_uv + vec2(0.0, inv_res.y));
        vec3 rgb_e = tonemapped_sample(frag_uv + vec2(inv_res.x, 0.0));
        vec3 rgb_w = tonemapped_sample(frag_uv + vec2(-inv_res.x, 0.0));
        vec3 rgb_nw = tonemapped_sample(frag_uv + vec2(-inv_res.x, -inv_res.y));
        vec3 rgb_ne = tonemapped_sample(frag_uv + vec2(inv_res.x, -inv_res.y));
        vec3 rgb_sw = tonemapped_sample(frag_uv + vec2(-inv_res.x, inv_res.y));
        vec3 rgb_se = tonemapped_sample(frag_uv + vec2(inv_res.x, inv_res.y));

        float l_m = perceptual_luma(center);
        float l_n = perceptual_luma(rgb_n);
        float l_s = perceptual_luma(rgb_s);
        float l_e = perceptual_luma(rgb_e);
        float l_w = perceptual_luma(rgb_w);
        float l_nw = perceptual_luma(rgb_nw);
        float l_ne = perceptual_luma(rgb_ne);
        float l_sw = perceptual_luma(rgb_sw);
        float l_se = perceptual_luma(rgb_se);

        float l_min = min(l_m, min(min(l_n, l_s), min(l_e, l_w)));
        float l_max = max(l_m, max(max(l_n, l_s), max(l_e, l_w)));
        float contrast = l_max - l_min;

        if (contrast > max(0.0312, l_max * 0.125)) {
            vec2 dir = vec2(
                -((l_nw + l_ne) - (l_sw + l_se)),
                (l_nw + l_sw) - (l_ne + l_se)
            );
            float dir_reduce = max((l_nw + l_ne + l_sw + l_se) * 0.25 * 0.25, 1.0 / 128.0);
            float rcp_dir_min = 1.0 / (min(abs(dir.x), abs(dir.y)) + dir_reduce);
            dir = clamp(dir * rcp_dir_min, vec2(-8.0), vec2(8.0)) * inv_res;

            vec3 rgb_a = 0.5 * (
                tonemapped_sample(frag_uv + dir * (1.0 / 3.0 - 0.5))
                + tonemapped_sample(frag_uv + dir * (2.0 / 3.0 - 0.5))
            );
            vec3 rgb_b = rgb_a * 0.5 + 0.25 * (
                tonemapped_sample(frag_uv + dir * -0.5)
                + tonemapped_sample(frag_uv + dir * 0.5)
            );
            float l_b = perceptual_luma(rgb_b);
            color = (l_b < l_min || l_b > l_max) ? rgb_a : rgb_b;
        }
    }

    // Write linear tone-mapped output to the sRGB swapchain; encode only when
    // the swapchain is not sRGB so gamma is never applied twice.
    if (pc.params.z > 0.5) {
        color = pow(color, vec3(1.0 / 2.2));
    }
    out_color = vec4(color, 1.0);
}
