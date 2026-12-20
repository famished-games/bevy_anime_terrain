// Draws the plants kept by cull.wesl in the shadow maps.

import package::shaders::plant_field::{Field, Plant, CARD, card_side, card_uv, placed, swayed};

@group(0) @binding(0) var<uniform> field: Field;
@group(0) @binding(1) var<storage, read> draws: array<u32>;
@group(0) @binding(2) var<storage, read> survivors: array<Plant>;
@group(0) @binding(5) var leaves: texture_2d<f32>;
@group(0) @binding(6) var leaves_sampler: sampler;

struct Varyings {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) kind: u32,
}

// Same inputs as in plant.wesl.
@vertex
fn vertex(
    @location(0) place: vec4<i32>,
    @location(1) look_of: vec4<f32>,
    @location(2) lean: vec4<i32>,
    @builtin(instance_index) bunch: u32,
) -> Varyings {
    var out: Varyings;
    let level = u32(lean.w);
    let rank = bunch * field.bunches[level] + u32(place.w);
    if (rank >= draws[15u + level]) {
        out.clip = vec4<f32>(0.0, 0.0, -1.0, 1.0);
        return out;
    }
    let plant = survivors[field.starts[level] + rank];
    let local = vec3<f32>(place.xyz) / 32767.0 * field.scales[level];
    let wave = unpack4x8unorm(plant.look).w;
    let time = field.layer.clock.x;
    var position = plant.position + swayed(field, plant, placed(plant, local), local.y, wave, time);
    out.kind = u32(round(look_of.w * 255.0));
    let corner = u32(round(look_of.r * 255.0));
    if (out.kind == CARD && (corner & 4u) == 4u) {
        // Half of the leaves are enough for a ragged edge: the rest is solid.
        out.clip = vec4<f32>(0.0, 0.0, -1.0, 1.0);
        return out;
    }
    if (out.kind == CARD) {
        // Turned towards the sun.
        let to_sun = normalize(vec3<f32>(field.clip[0].z, field.clip[1].z, field.clip[2].z));
        let right = normalize(cross(vec3<f32>(0.0, 1.0, 0.0), to_sun) + vec3<f32>(1e-5, 0.0, 0.0));
        let up = cross(to_sun, right);
        let size = look_of.b * 0.5 * field.scales[level];
        let side = card_side(corner, time * (1.0 + wave) + plant.luck * 6.3 + local.x * 3.0, wave);
        position += (right * side.x * plant.width + up * side.y * plant.height) * size;
        out.uv = card_uv(corner);
    }
    out.clip = field.clip * vec4<f32>(position, 1.0);
    return out;
}

@fragment
fn fragment(in: Varyings) {
    let cover = textureSample(leaves, leaves_sampler, in.uv).g;
    if (in.kind == CARD && cover < 0.45) {
        discard;
    }
}
