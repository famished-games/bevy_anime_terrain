// Grounds painted in flat tones with broad strokes: the land, and the roads on it.

import bevy_pbr::render::mesh_view_bindings::view;
import package::shaders::common::{Light, Style, above, clouded, grazing_light, shaded, value_noise};

// A texture must have the size of brush strokes from anywhere: `size` metres around a
// camera `near` metres away, twice as large each time it is twice as far.
struct Scale {
    size: f32,
    // How much of the next size.
    next: f32,
}

fn scale_at(position: vec3<f32>, size: f32, near: f32) -> Scale {
    let level = log2(max(distance(position, view.world_position) / near, 1.0));
    return Scale(size * exp2(floor(level)), smoothstep(0.6, 1.0, fract(level)));
}

// The same painting, taken elsewhere from one area to the next, so that it never seems
// to repeat itself.
fn strokes_at(paint: texture_2d<f32>, paint_sampler: sampler, p: vec2<f32>, x: vec2<f32>, y: vec2<f32>) -> vec4<f32> {
    let area = value_noise(p * 0.9 + 4.0) * 7.0;
    let rank = floor(area);
    let part = smoothstep(0.35, 0.65, area - rank);
    var here = vec4<f32>(0.0);
    if (part < 1.0) {
        here = textureSampleGrad(paint, paint_sampler, p + fract(rank * vec2<f32>(0.618, 0.387)), x, y);
    }
    if (part <= 0.0) {
        return here;
    }
    let there = textureSampleGrad(paint, paint_sampler, p + fract((rank + 1.0) * vec2<f32>(0.618, 0.387)), x, y);
    return mix(here, there, part);
}

// The painting of `paint` in art.rs, lying on the ground. `x` and `y`: how much the position
// changes from one pixel to the next.
fn painted(paint: texture_2d<f32>, paint_sampler: sampler, position: vec3<f32>, x: vec3<f32>, y: vec3<f32>) -> vec4<f32> {
    let scale = scale_at(position, 13.0, 38.0);
    let k = 1.0 / scale.size;
    let close = strokes_at(paint, paint_sampler, position.xz * k, x.xz * k, y.xz * k);
    if (scale.next <= 0.0) {
        return close;
    }
    let far = strokes_at(paint, paint_sampler, position.xz * k * 0.5, x.xz * k * 0.5, y.xz * k * 0.5);
    return mix(close, far, scale.next);
}

// A point of a painted ground.
struct Spot {
    position: vec3<f32>,
    normal: vec3<f32>,
    // From the camera, in metres.
    away: f32,
    light: Light,
    // See art.rs.
    strokes: vec4<f32>,
    // The dabs, from -0.5 to 0.5.
    dabs: f32,
    // `light.value`, for a border which the dabs make ragged.
    value: f32,
    // How much the broad strokes, the dabs and `value` change from one pixel to the next.
    pixel: vec3<f32>,
}

fn spot_at(style: Style, light: Light, position: vec3<f32>, normal: vec3<f32>, strokes: vec4<f32>) -> Spot {
    let dabs = strokes.g - 0.5;
    let value = light.value + dabs * style.cel.w;
    return Spot(position, normal, distance(position, view.world_position), light, strokes, dabs, value,
        fwidth(vec3<f32>(strokes.r, dabs, value)));
}

// The border of a shadow, as sharp from afar as from close.
fn crisp(shadow: f32) -> f32 {
    return above(0.5, shadow, fwidth(shadow));
}

// The shade, a border where the light only grazes and colours are the richest, then the sun.
// `reaching`: how much of the sun the shadows let through.
fn flat_tones(style: Style, spot: Spot, base: vec3<f32>, grazed: vec3<f32>, shadow: vec3<f32>, reaching: f32) -> vec3<f32> {
    let light = spot.light;
    let sun = reaching * clouded(style);
    let sunny = mix(grazed, base, above(style.cel.x + 0.03, spot.value, spot.pixel.z)) * light.tint
        * grazing_light(style, sun);
    return mix(shaded(style, base, shadow), sunny, above(style.cel.x - 0.02, spot.value, spot.pixel.z) * sun);
}

// Packed earth: worn paler here and there, with darker dabs. `grass`: how much of it grows
// there, 0 on the shoulders of the roads.
fn dirt_at(style: Style, spot: Spot, grass: f32) -> vec3<f32> {
    let pale = mix(style.dirt_a.rgb, style.dirt_b.rgb, 0.7);
    var earth = mix(style.dirt_a.rgb, pale, above(0.55, spot.strokes.r, spot.pixel.x));
    // Less trodden along the grass.
    let trodden = grass + spot.dabs * 0.25;
    earth = mix(earth, pale, above(0.16, trodden, fwidth(trodden)));
    // From afar, dabs would only be specks.
    let rare = smoothstep(10.0, 34.0, spot.away) * 0.25;
    earth = mix(earth, style.dirt_b.rgb * 0.94, above(0.27 + rare, spot.dabs, spot.pixel.y));
    earth = mix(earth, style.dirt_a.rgb * vec3<f32>(1.1, 1.09, 1.04), above(0.3 + rare, -spot.dabs, spot.pixel.y));
    return flat_tones(style, spot, earth, earth * vec3<f32>(0.9, 0.86, 0.8), style.dirt_shadow.rgb,
        smoothstep(0.25, 0.75, spot.light.shadow)) * mix(1.0, 0.72, style.weather.y);
}
