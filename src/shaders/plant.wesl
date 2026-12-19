// Draws the plants kept by cull.wesl.

import bevy_pbr::render::mesh_view_bindings::{globals, view};
import bevy_pbr::render::view_transformations::position_world_to_clip;
import package::shaders::common::{apply_haze, decode_normal, grass_color, sun};
import package::shaders::plant_field::{Field, Plant};

@group(2) @binding(0) var<uniform> field: Field;
@group(2) @binding(1) var<storage, read> draws: array<u32>;
@group(2) @binding(2) var<storage, read> survivors: array<Plant>;

struct Varyings {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_position: vec3<f32>,
    // Everything flat is shared by a whole plant: one plant is one brush stroke.
    @location(1) @interpolate(flat) root: vec3<f32>,
    @location(2) @interpolate(flat) normal: vec3<f32>,
    // random, colour variation, wind wave
    @location(3) @interpolate(flat) traits: vec3<f32>,
    // height along the plant, petal mask
    @location(4) blade: vec2<f32>,
    // colour of its own, if w is 1
    @location(5) @interpolate(flat) own: vec4<f32>,
}

@vertex
fn vertex(
    // position, petal mask
    @location(0) local: vec4<f32>,
    // rank of the plant in its bunch, and which mesh this is
    @location(1) info: vec2<u32>,
    @builtin(instance_index) bunch: u32,
) -> Varyings {
    var out: Varyings;
    let rank = bunch * field.bunches[info.y] + info.x;
    if (rank >= draws[15u + info.y]) {
        // The last bunch is seldom full. Behind the far plane: not drawn.
        out.clip = vec4<f32>(0.0, 0.0, -1.0, 1.0);
        return out;
    }
    let plant = survivors[field.starts[info.y] + rank];
    let look = unpack4x8unorm(plant.look);
    let root = plant.position;
    let s = sin(plant.yaw);
    let c = cos(plant.yaw);
    var offset = vec3<f32>(
        (local.x * c - local.z * s) * plant.width,
        local.y * plant.height,
        (local.x * s + local.z * c) * plant.width,
    );

    let wave = look.w;
    let phase = plant.luck * 6.283 + root.x * 1.7;
    let flutter = sin(globals.time * 6.0 + phase) * field.style.wind_detail.y;
    // Trees are modelled at their real size, the others about one metre tall.
    let tall = max(field.layer.habitat.w, 1.0);
    let up = local.y / tall;
    let bend = (wave * field.style.wind.z + flutter) * field.layer.misc.y * up * up;
    offset.x += field.style.wind.x * bend * plant.height * tall;
    offset.z += field.style.wind.y * bend * plant.height * tall;
    offset.y *= 1.0 - 0.35 * bend * bend;

    out.world_position = root + offset;
    out.clip = position_world_to_clip(out.world_position);
    out.root = root;
    out.normal = (field.world_from_local * vec4<f32>(decode_normal(vec4<f32>(0.0, look.xyz)), 0.0)).xyz;
    out.traits = vec3<f32>(plant.luck, look.x, wave);
    out.blade = vec2<f32>(local.y, local.w);
    if (local.w < 0.0) {
        // See `packed` in plants.rs.
        let code = u32(-local.w) - 1u;
        let srgb = vec3<f32>(vec3<u32>(code >> 16u, (code >> 8u) & 255u, code & 255u)) / 255.0;
        out.own = vec4<f32>(pow(srgb, vec3<f32>(2.2)), 1.0);
        out.blade.y = 1.0;
    }
    return out;
}

@fragment
fn fragment(in: Varyings) -> @location(0) vec4<f32> {
    let style = field.style;
    let layer = field.layer;
    // Lit at the root, so that cast shadows have grass-shaped borders too.
    let light = sun(normalize(in.normal), in.root + vec3<f32>(0.0, 0.1, 0.0), in.clip.xy);
    let random = in.traits.x;

    var color = grass_color(style, light, random - 0.5, in.traits.y);
    color *= mix(1.0 - style.wind_detail.w, 1.0, clamp(in.blade.x, 0.0, 1.0));
    color *= 1.0 - in.traits.z * style.wind_detail.z;

    // Derivatives must be taken outside of any branch.
    let across = cross(dpdx(in.world_position), dpdy(in.world_position));

    if (in.blade.y > 0.25) {
        let tint = layer.tints[min(u32(fract(random * 7.31) * 3.0), 2u)].rgb;
        var petal = select(layer.center.rgb, tint, in.blade.y > 0.75);
        petal = mix(petal, in.own.rgb, in.own.a);
        var lit = smoothstep(0.25, 0.75, light.shadow);
        // The same cel edge as the grass below, so a sea of flowers has waves too.
        let soft = max(style.cel.z, 0.001);
        let v = light.value + (random - 0.5) * style.cel.w;
        lit *= mix(1.0, smoothstep(style.cel.x - soft, style.cel.x + soft, v), layer.misc.z);
        // Solid objects: one tone per face, turned towards the camera.
        let facing = across * sign(dot(across, view.world_position - in.world_position));
        let facet = dot(facing, light.direction) / max(length(facing), 1e-9);
        lit *= mix(1.0, smoothstep(0.05, 0.25, facet), layer.misc.w);
        // Petals catch the light one by one.
        let sheen = mix(0.74, 1.06, smoothstep(0.35, 0.6, facet));
        petal *= mix(1.0, sheen, layer.misc.z);
        let shaded = petal * vec3<f32>(0.55, 0.6, 0.75);
        color = mix(shaded, petal, lit) * light.tint;
        color *= 1.0 - in.traits.z * style.wind_detail.z * layer.misc.z;
    }
    return vec4<f32>(apply_haze(style, color, in.world_position), 1.0);
}
