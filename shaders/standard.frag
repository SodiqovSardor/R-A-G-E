#version 450

layout(constant_id = 0) const int ALPHA_MASK = 0;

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

layout(set = 0, binding = 2) uniform sampler2D u_shadow_map;

layout(set = 1, binding = 0) uniform sampler2D u_albedo;
layout(set = 1, binding = 1) uniform sampler2D u_normal;
layout(set = 1, binding = 2) uniform sampler2D u_metallic_roughness;
layout(set = 1, binding = 3) uniform sampler2D u_emissive;
layout(set = 1, binding = 4) uniform sampler2D u_occlusion;

layout(push_constant) uniform PushConstants {
    vec4 base_color;
    vec4 emissive_unlit;
    vec4 surface_params;
    vec4 extra;
} pc;

layout(location = 0) in vec3 frag_world_pos;
layout(location = 1) in vec3 frag_normal;
layout(location = 2) in vec3 frag_color;
layout(location = 3) in vec2 frag_uv;
layout(location = 4) in float frag_tint_alpha;
layout(location = 5) flat in vec4 frag_surface_override;
layout(location = 6) flat in vec4 frag_emissive_override;

layout(location = 0) out vec4 out_color;

const float PI = 3.14159265359;

float distribution_ggx(float ndh, float roughness) {
    float a = roughness * roughness;
    float a2 = a * a;
    float denom = ndh * ndh * (a2 - 1.0) + 1.0;
    return a2 / max(PI * denom * denom, 1e-6);
}

float geometry_schlick(float ndv, float roughness) {
    float k = roughness + 1.0;
    k = (k * k) / 8.0;
    return ndv / max(ndv * (1.0 - k) + k, 1e-6);
}

float geometry_smith(float ndv, float ndl, float roughness) {
    return geometry_schlick(ndv, roughness) * geometry_schlick(ndl, roughness);
}

vec3 fresnel_schlick(float cos_theta, vec3 f0) {
    return f0 + (vec3(1.0) - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

vec3 fresnel_schlick_roughness(float cos_theta, vec3 f0, float roughness) {
    return f0 + (max(vec3(1.0 - roughness), f0) - f0)
        * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

vec3 eval_brdf(vec3 N, vec3 V, vec3 L, vec3 radiance, vec3 albedo, float metallic, float roughness, vec3 f0) {
    float ndl = max(dot(N, L), 0.0);
    if (ndl <= 0.0) {
        return vec3(0.0);
    }
    float ndv = max(dot(N, V), 1e-4);
    vec3 H = normalize(V + L);
    float ndh = max(dot(N, H), 0.0);
    float vdh = max(dot(V, H), 0.0);
    float D = distribution_ggx(ndh, roughness);
    float G = geometry_smith(ndv, ndl, roughness);
    vec3 F = fresnel_schlick(vdh, f0);
    vec3 spec = (D * G * F) / max(4.0 * ndv * ndl, 1e-4);
    vec3 kd = (vec3(1.0) - F) * (1.0 - metallic);
    return (kd * albedo / PI + spec) * radiance * ndl;
}

// Shared procedural sky gradient + sun lobe (mirrored in sky.frag).
vec3 procedural_sky(vec3 dir, float sun_blur) {
    vec3 horizon = scene.fog_color_enabled.w > 0.5
        ? scene.fog_color_enabled.xyz
        : vec3(0.45, 0.58, 0.78);
    vec3 zenith = mix(horizon, vec3(0.09, 0.20, 0.52), 0.75);
    float h = clamp(dir.y, -1.0, 1.0);
    vec3 sky;
    if (h >= 0.0) {
        sky = mix(horizon, zenith, pow(h, 0.55));
    } else {
        sky = mix(horizon, horizon * 0.35, clamp(-h * 2.5, 0.0, 1.0));
    }

    vec3 sun_dir = normalize(scene.sun_dir_intensity.xyz);
    float sun_dot = max(dot(dir, sun_dir), 0.0);
    float sun_strength = scene.sun_dir_intensity.w;
    float tight = pow(sun_dot, 512.0) * 6.0;
    float wide = pow(sun_dot, 24.0) * 0.35;
    float blur = clamp(sun_blur, 0.0, 1.0);
    float lobe = mix(tight, wide, blur) + wide * (1.0 - blur);
    sky += scene.sun_color.xyz * sun_strength * lobe;
    return sky;
}

vec3 sky_ibl_specular(vec3 N, vec3 V, float roughness, vec3 f0, float occlusion) {
    float ndv_raw = dot(N, V);
    if (!(ndv_raw > 0.0) || isnan(ndv_raw)) {
        return vec3(0.0);
    }
    float ndv = clamp(ndv_raw, 1e-4, 1.0);
    float r = clamp(roughness, 0.045, 1.0);
    vec3 R = reflect(-V, N);
    if (isnan(R.x) || isnan(R.y) || isnan(R.z) || !(dot(R, R) > 0.5)) {
        R = N;
    }
    float blur = clamp(r * r, 0.0, 1.0);
    vec3 blurred = normalize(mix(R, N, blur));
    vec3 env = procedural_sky(blurred, blur);
    vec3 F = fresnel_schlick_roughness(ndv, f0, r);
    return env * F * clamp(occlusion, 0.0, 1.0);
}

float interleaved_gradient_noise(vec2 pixel) {
    return fract(52.9829189 * fract(dot(pixel, vec2(0.06711056, 0.00583715))));
}

float sample_shadow_pcf(vec3 world_pos, vec3 N) {
    if (scene.shadow_params.z < 0.5) {
        return 1.0;
    }
    float normal_bias = scene.shadow_params.w;
    vec4 sc = scene.shadow_view_proj * vec4(world_pos + N * normal_bias, 1.0);
    if (sc.w <= 1e-5) {
        return 1.0;
    }
    vec3 proj = sc.xyz / sc.w;
    vec2 uv = proj.xy * 0.5 + 0.5;
    float depth = proj.z;
    float fade_x = smoothstep(0.0, 0.02, uv.x) * smoothstep(0.0, 0.02, 1.0 - uv.x);
    float fade_y = smoothstep(0.0, 0.02, uv.y) * smoothstep(0.0, 0.02, 1.0 - uv.y);
    float edge_fade = fade_x * fade_y;
    if (edge_fade <= 0.0) {
        return 1.0;
    }
    float texel = max(scene.shadow_params.x, 1e-5);
    float bias = scene.shadow_params.y;
    const vec2 poisson[9] = vec2[](
        vec2(-0.6131, 0.0544),
        vec2(0.2548, -0.1740),
        vec2(-0.1768, -0.4352),
        vec2(0.4693, 0.2670),
        vec2(-0.3321, 0.4825),
        vec2(0.0667, 0.7253),
        vec2(0.6067, -0.6122),
        vec2(-0.7041, -0.7359),
        vec2(0.0042, -0.9687)
    );
    float angle = interleaved_gradient_noise(gl_FragCoord.xy) * 6.28318530718;
    float ca = cos(angle);
    float sa = sin(angle);
    float radius = 1.5;
    float shadow = 0.0;
    for (int i = 0; i < 9; ++i) {
        vec2 o = poisson[i];
        vec2 rotated = vec2(o.x * ca - o.y * sa, o.x * sa + o.y * ca);
        vec2 sample_uv = uv + rotated * texel * radius;
        if (sample_uv.x < 0.0 || sample_uv.x > 1.0 || sample_uv.y < 0.0 || sample_uv.y > 1.0) {
            shadow += 1.0;
            continue;
        }
        float map_depth = texture(u_shadow_map, sample_uv).r;
        shadow += (depth - bias <= map_depth) ? 1.0 : 0.0;
    }
    shadow /= 9.0;
    return mix(1.0, shadow, edge_fade);
}

vec3 tangent_normal_from_maps(vec3 N, vec3 world_pos, vec2 uv) {
    vec3 mapped = texture(u_normal, uv).xyz * 2.0 - 1.0;
    mapped.xy *= pc.surface_params.z;
    vec3 dp1 = dFdx(world_pos);
    vec3 dp2 = dFdy(world_pos);
    vec2 duv1 = dFdx(uv);
    vec2 duv2 = dFdy(uv);
    vec3 dp2perp = cross(dp2, N);
    vec3 dp1perp = cross(N, dp1);
    vec3 T = dp2perp * duv1.x + dp1perp * duv2.x;
    vec3 B = dp2perp * duv1.y + dp1perp * duv2.y;
    float max_dot = max(dot(T, T), dot(B, B));
    if (!(max_dot > 1e-12) || isnan(max_dot) || isinf(max_dot)) {
        return N;
    }
    float inv_max = inversesqrt(max_dot);
    T *= inv_max;
    B *= inv_max;
    if (isnan(T.x) || isnan(T.y) || isnan(T.z) || isnan(B.x) || isnan(B.y) || isnan(B.z)) {
        return N;
    }
    vec3 result = normalize(T * mapped.x + B * mapped.y + N * mapped.z);
    if (isnan(result.x) || isnan(result.y) || isnan(result.z) || dot(result, result) < 0.5) {
        return N;
    }
    return result;
}

void main() {
    vec4 albedo_tex = texture(u_albedo, frag_uv);
    vec4 mr = texture(u_metallic_roughness, frag_uv);
    vec4 albedo_factor = pc.base_color;
    float alpha = albedo_tex.a * albedo_factor.a * frag_tint_alpha;
    if (ALPHA_MASK != 0 && alpha < pc.extra.x) {
        discard;
    }

    vec3 albedo = albedo_tex.rgb * frag_color * albedo_factor.rgb;
    float occlusion = mix(1.0, texture(u_occlusion, frag_uv).r, clamp(pc.surface_params.w, 0.0, 1.0));
    float metallic = clamp(pc.surface_params.x * mr.b, 0.0, 1.0);
    float roughness = clamp(pc.surface_params.y * mr.g, 0.04, 1.0);
    if (frag_surface_override.x >= 0.0) {
        metallic = clamp(frag_surface_override.x, 0.0, 1.0);
    }
    if (frag_surface_override.y >= 0.0) {
        roughness = clamp(frag_surface_override.y, 0.04, 1.0);
    }

    vec3 N = normalize(frag_normal);
    if (!gl_FrontFacing) {
        N = -N;
    }
    N = tangent_normal_from_maps(N, frag_world_pos, frag_uv);

    vec3 V = normalize(scene.camera_pos.xyz - frag_world_pos);
    vec3 f0 = mix(vec3(0.04), albedo, metallic);
    vec3 emissive = pc.emissive_unlit.rgb * texture(u_emissive, frag_uv).rgb;
    if (frag_surface_override.z > 0.5) {
        emissive = max(frag_emissive_override.rgb, vec3(0.0));
    }

    vec3 color;
    if (pc.emissive_unlit.w > 0.5) {
        // KHR_materials_unlit: skip lighting and sky IBL entirely.
        color = albedo + emissive;
    } else {
        vec3 sun_dir = normalize(scene.sun_dir_intensity.xyz);
        float sun_intensity = scene.sun_dir_intensity.w;
        float shadow = sample_shadow_pcf(frag_world_pos, N);
        vec3 sun_radiance = scene.sun_color.xyz * sun_intensity * PI * shadow;
        color = eval_brdf(N, V, sun_dir, sun_radiance, albedo, metallic, roughness, f0);

        float ndv = max(dot(N, V), 0.0);
        float ibl_roughness = max(roughness, 0.045);
        vec3 f_ibl = fresnel_schlick_roughness(ndv, f0, ibl_roughness);
        vec3 kd = (vec3(1.0) - f_ibl) * (1.0 - metallic);

        float hemi = clamp(N.y * 0.5 + 0.5, 0.0, 1.0);
        vec3 sky_ambient = scene.ambient_color.xyz;
        vec3 ground_ambient = scene.ambient_color.xyz * scene.ambient_color.w;
        vec3 ambient = mix(ground_ambient, sky_ambient, hemi) * kd * occlusion;
        color += ambient * albedo;
        color += sky_ibl_specular(N, V, roughness, f0, occlusion);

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
                float attenuation = clamp(1.0 - dist / radius, 0.0, 1.0);
                attenuation *= attenuation;
                vec3 radiance = light_color * attenuation * PI;
                color += eval_brdf(N, V, light_dir, radiance, albedo, metallic, roughness, f0);
            }
        }
        color += emissive;
    }

    if (scene.fog_color_enabled.w > 0.5) {
        float dist = length(scene.camera_pos.xyz - frag_world_pos);
        float fog_start = scene.fog_params.x;
        float fog_end = max(scene.fog_params.y, fog_start + 0.0001);
        float fog_amount = clamp((dist - fog_start) / (fog_end - fog_start), 0.0, 1.0);
        color = mix(color, scene.fog_color_enabled.xyz, fog_amount);
    }

    out_color = vec4(color, alpha);
}
