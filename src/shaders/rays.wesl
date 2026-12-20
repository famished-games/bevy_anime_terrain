// Rays of the sun: what is brighter than white, the sun and the sky around it, spreads
// away from it, except behind what hides it.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

struct Rays {
    // on the screen, strength, width of the screen for its height
    sun: vec4<f32>,
    tint: vec4<f32>,
}

@group(0) @binding(0) var screen: texture_2d<f32>;
@group(0) @binding(1) var screen_sampler: sampler;
@group(0) @binding(2) var<uniform> rays: Rays;

const STEPS: i32 = 28;

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let here = textureSampleLevel(screen, screen_sampler, in.uv, 0.0);
    if (rays.sun.z <= 0.001) {
        return here;
    }
    let away = (in.uv - rays.sun.xy) * vec2<f32>(rays.sun.w, 1.0);
    let reach = exp(-dot(away, away) * 1.1);
    // Another start for each pixel, rather than visible steps.
    let start = fract(52.9829189 * fract(dot(in.position.xy, vec2<f32>(0.06711056, 0.00583715))));
    let stride = (rays.sun.xy - in.uv) / f32(STEPS);
    var sum = 0.0;
    var total = 0.0;
    for (var i = 0; i < STEPS; i += 1) {
        let at = in.uv + stride * (f32(i) + start);
        let inside = all(at > vec2<f32>(0.0)) && all(at < vec2<f32>(1.0));
        let weight = 0.35 + f32(i) / f32(STEPS);
        total += weight;
        if (inside) {
            let seen = textureSampleLevel(screen, screen_sampler, at, 0.0).rgb;
            sum += clamp(max(seen.r, max(seen.g, seen.b)) - 1.0, 0.0, 1.0) * weight;
        }
    }
    let light = rays.tint.rgb * (sum / total * reach * rays.sun.z * 1.5);
    // As a screen over a picture: never burnt.
    return vec4<f32>(here.rgb + light * max(vec3<f32>(1.0) - here.rgb * 0.7, vec3<f32>(0.0)), here.a);
}
