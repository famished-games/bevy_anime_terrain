// Shared by the ground and the plants, so both always get the same colours.

import bevy_pbr::render::mesh_view_bindings::{lights, view};
import bevy_pbr::render::mesh_view_types::DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT;
import bevy_pbr::render::shadows::fetch_directional_shadow;

// Mirrors `StyleUniform` in material.rs.
struct Style {
    grass_a: vec4<f32>,
    grass_b: vec4<f32>,
    grass_shadow: vec4<f32>,
    grass_highlight: vec4<f32>,
    dirt_a: vec4<f32>,
    dirt_b: vec4<f32>,
    dirt_shadow: vec4<f32>,
    haze: vec4<f32>,
    // shadow threshold, highlight threshold, softness, brush
    cel: vec4<f32>,
    // direction (xy), strength, speed
    wind: vec4<f32>,
    // wavelength, flutter, shade, root darkening
    wind_detail: vec4<f32>,
    // terrain size (xy), haze start, haze end
    extent: vec4<f32>,
    water: vec4<f32>,
    // wetness, water level, distance where `far_tint` replaces the plants, 1 for a sea
    wet: vec4<f32>,
    // colour of a sea of flowers too far to be drawn, and how much it covers
    far_tint: vec4<f32>,
    asphalt: vec4<f32>,
    asphalt_shadow: vec4<f32>,
    road_lines: vec4<f32>,
    sidewalk: vec4<f32>,
    shallow_water: vec4<f32>,
    foam: vec4<f32>,
    rock_a: vec4<f32>,
    rock_b: vec4<f32>,
    rock_shadow: vec4<f32>,
    snow: vec4<f32>,
    snow_shadow: vec4<f32>,
    sand: vec4<f32>,
    sand_shadow: vec4<f32>,
    // then how many clouds
    sky: vec4<f32>,
    // height of what is painted on the horizon, 0 for nothing, then 1 if it
    // stands on the sea, 1 if on snow; then what to show, see inspect.wesl
    horizon: vec4<f32>,
}

// The baked map: r = grass, g = colour variation, ba = normal xz.
fn decode_normal(map: vec4<f32>) -> vec3<f32> {
    let xz = map.ba * 2.0 - 1.0;
    return vec3<f32>(xz.x, sqrt(max(1.0 - dot(xz, xz), 0.0)), xz.y);
}

fn hash(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash(i), hash(i + vec2<f32>(1.0, 0.0)), u.x),
        mix(hash(i + vec2<f32>(0.0, 1.0)), hash(i + vec2<f32>(1.0, 1.0)), u.x),
        u.y,
    );
}

// Slow wave travelling across the field, 0..1. Moves the blades and tints them.
fn wind_wave(style: Style, world_xz: vec2<f32>, time: f32) -> f32 {
    let direction = style.wind.xy;
    let across = vec2<f32>(-direction.y, direction.x);
    let p = world_xz - direction * style.wind.w * time;
    // Stretched across the wind, so gusts look like fronts rather than dots.
    let q = vec2<f32>(dot(p, direction), dot(p, across) * 0.45) / style.wind_detail.x;
    let n = value_noise(q * 2.0) * 0.7 + value_noise(q * 4.3 + 7.7) * 0.3;
    return smoothstep(0.3, 0.75, n);
}

struct Light {
    // 0.5 on flat ground, whatever the elevation of the sun.
    value: f32,
    shadow: f32,
    tint: vec3<f32>,
    direction: vec3<f32>,
}

// What the drifting clouds let through: 1 in the sun.
fn cloud_shadow(style: Style, world_xz: vec2<f32>, time: f32) -> f32 {
    let amount = style.sky.w;
    if (amount <= 0.0) {
        return 1.0;
    }
    let p = (world_xz - style.wind.xy * style.wind.w * 0.8 * time) / 130.0;
    let n = value_noise(p) * 0.62 + value_noise(p * 2.3 + 5.0) * 0.28 + value_noise(p * 7.0 + 9.0) * 0.1;
    let edge = mix(0.86, 0.5, amount);
    return 1.0 - 0.75 * smoothstep(edge - 0.02, edge + 0.02, n);
}

// Uses the first directional light of the scene. Shadows are looked for `away` metres
// closer to the sun, for what must not be in its own.
fn sun(normal: vec3<f32>, position: vec3<f32>, frag_coord: vec2<f32>, away: f32) -> Light {
    var light: Light;
    light.value = 0.5;
    light.shadow = 1.0;
    light.tint = vec3<f32>(1.0);
    light.direction = vec3<f32>(0.0, 1.0, 0.0);
    if (lights.n_directional_lights > 0u) {
        let direction = lights.directional_lights[0].direction_to_light;
        let color = lights.directional_lights[0].color.rgb;
        light.direction = direction;
        light.value = dot(normal, direction) - direction.y + 0.5;
        light.tint = color / max(max(color.r, max(color.g, color.b)), 1e-5);
        if ((lights.directional_lights[0].flags & DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT) != 0u) {
            let at = vec4<f32>(position + direction * away, 1.0);
            // Of the same sharpness as around the plant.
            let view_z = (view.view_from_world * vec4<f32>(position, 1.0)).z;
            light.shadow = fetch_directional_shadow(
                0u, at, vec3<f32>(0.0, 1.0, 0.0), view_z, frag_coord);
        }
    }
    return light;
}

fn cel(style: Style, light: Light, jitter: f32, base: vec3<f32>, shadow: vec3<f32>, highlight: vec3<f32>) -> vec3<f32> {
    let v = light.value + jitter * style.cel.w;
    let soft = max(style.cel.z, 0.001);
    let lit = smoothstep(style.cel.x - soft, style.cel.x + soft, v)
        * smoothstep(0.25, 0.75, light.shadow);
    let bright = smoothstep(style.cel.y - soft, style.cel.y + soft, v);
    return mix(shadow, mix(base, highlight, bright), lit) * light.tint;
}

fn grass_color(style: Style, light: Light, jitter: f32, variation: f32) -> vec3<f32> {
    let base = mix(style.grass_a.rgb, style.grass_b.rgb, variation);
    let shadow = style.grass_shadow.rgb * mix(0.85, 1.3, variation);
    return cel(style, light, jitter, base, shadow, style.grass_highlight.rgb);
}

fn dirt_color(style: Style, light: Light, jitter: f32, variation: f32) -> vec3<f32> {
    let base = mix(style.dirt_a.rgb, style.dirt_b.rgb, variation);
    return cel(style, light, jitter, base, style.dirt_shadow.rgb, style.dirt_a.rgb);
}

fn apply_haze(style: Style, color: vec3<f32>, position: vec3<f32>) -> vec3<f32> {
    let d = distance(position, view.world_position);
    return mix(color, style.haze.rgb, smoothstep(style.extent.z, style.extent.w, d));
}
