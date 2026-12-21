// Shafts of sunlight, where they are placed: thin beams from the sun down to a patch of
// ground, added to what is behind them. See shafts.rs.

import bevy_pbr::render::forward_io::Vertex;
import bevy_pbr::render::mesh_functions;
import bevy_pbr::render::mesh_view_bindings::{globals, lights, view};
import bevy_pbr::render::view_transformations::position_world_to_clip;
import package::shaders::common::{Style, cloud_shadow, hash, value_noise};

// Mirrors `ShaftUniform` in shafts.rs.
struct Shaft {
    // radius on the ground, length, strength, beams
    shape: vec4<f32>,
    // towards the sun or the moon, then the seed
    sun: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> style: Style;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> shaft: Shaft;

struct Varyings {
    @builtin(position) clip: vec4<f32>,
    // across the beam, from -1 to 1; along it, from 0 on the ground to 1
    @location(0) corner: vec2<f32>,
    // brightness of the beam, from its own flicker, the angle it is seen at and the distance
    @location(1) glow: f32,
    @location(2) world: vec3<f32>,
    // number of the beam, then its length
    @location(3) beam: vec2<f32>,
}

// The lights cannot be read in the vertex shader: the way to the sun comes with the shaft.
fn to_sun() -> vec3<f32> {
    let way = shaft.sun.xyz;
    // From below the horizon, it would light the ground from inside.
    return normalize(vec3<f32>(way.x, max(way.y, 0.12), way.z));
}

@vertex
fn vertex(in: Vertex) -> Varyings {
    var out: Varyings;
    let corner = in.position.xy;
    let n = in.position.z;
    out.corner = corner;
    out.beam = vec2<f32>(n, 0.0);
    if (n >= shaft.shape.w) {
        // Folded into a point: nothing is drawn.
        out.clip = vec4<f32>(0.0, 0.0, 0.0, 1.0);
        return out;
    }
    let world_from_local = mesh_functions::get_world_from_local(in.instance_index);
    let base = world_from_local[3].xyz;
    let s = shaft.sun.w;
    let r = vec4<f32>(hash(vec2<f32>(n, s + 0.13)), hash(vec2<f32>(n, s + 2.71)),
        hash(vec2<f32>(n, s + 5.37)), hash(vec2<f32>(n, s + 7.19)));
    let radius = shaft.shape.x;
    // Spread over the patch of light, more towards its middle.
    let angle = r.x * 6.2831853;
    let spot = base + vec3<f32>(cos(angle), 0.0, sin(angle)) * sqrt(r.y) * radius * 0.85;
    let along = to_sun();
    let reach = shaft.shape.y * mix(0.55, 1.0, r.z);
    out.beam.y = reach;
    // It starts a little under the ground, so that it never ends in the air on a slope.
    let p = spot + along * (corner.y * (reach + 1.5) - 1.5);
    let eye = view.world_position;
    let to_eye = eye - p;
    let distance = length(to_eye);
    let facing = to_eye / max(distance, 1e-3);
    var side = cross(along, facing);
    let sideways = length(side);
    side = select(vec3<f32>(1.0, 0.0, 0.0), side / max(sideways, 1e-4), sideways > 1e-4);
    // Light spreads a little as it comes down.
    let width = radius * mix(0.18, 0.45, r.w) * mix(1.0, 0.75, corner.y);
    let world = p + side * corner.x * width;
    out.world = world;
    out.clip = position_world_to_clip(world);
    // Each beam comes and goes slowly, as the leaves or clouds it comes through move.
    let flicker = 0.6 + 0.4 * sin(globals.time * mix(0.25, 0.7, r.z) + n * 2.3 + s);
    // Seen along the beam, it would be a bright stick.
    let seen = smoothstep(0.08, 0.45, sideways);
    let near = smoothstep(2.0, 14.0, distance);
    // Light in the air shines most against the sun, as dust and haze scatter it forward.
    let against = max(dot(-facing, along), 0.0);
    let forward = 0.55 + 1.6 * pow(against, 4.0);
    out.glow = mix(0.45, 1.0, r.w) * flicker * seen * near * forward;
    return out;
}

@fragment
fn fragment(in: Varyings) -> @location(0) vec4<f32> {
    let across = 1.0 - abs(in.corner.x);
    let soft = across * across * (3.0 - 2.0 * across);
    let t = in.corner.y;
    // Gone into the ground at the bottom, and into the air at the top.
    let ends = smoothstep(0.02, 0.1, t) * (1.0 - smoothstep(0.35, 1.0, t));
    // Dust drifting through the light.
    let metres = t * in.beam.y;
    let dust = 0.7 + 0.3 * value_noise(vec2<f32>(in.corner.x * 1.3 + in.beam.x * 7.1,
        metres * 0.35 - globals.time * 0.25));
    var color = vec3<f32>(1.0, 0.95, 0.85);
    if (lights.n_directional_lights > 0u) {
        let light = lights.directional_lights[0].color.rgb;
        color = light / max(max(light.r, max(light.g, light.b)), 1e-5);
    }
    // Warmer when the sun is low.
    color = mix(color, color * vec3<f32>(1.0, 0.82, 0.55), style.light.x * 0.6);
    let moon = style.moon.x > 0.5;
    var amount = shaft.shape.z * 0.42 * soft * ends * dust * in.glow;
    // Only where the sun shines: not while it hands over to the moon, nor under clouds,
    // in the rain or the fog of the distance.
    amount *= (1.0 - style.moon.y) * select(1.0, 0.35, moon);
    amount *= (1.0 - style.cover.y * 0.9) * (1.0 - style.weather.y * 0.85);
    amount *= cloud_shadow(style, in.world.xz, globals.time);
    let d = distance(in.world, view.world_position);
    amount *= 1.0 - smoothstep(style.extent.z, style.extent.w, d);
    // Added to what is behind: the alpha of 0 makes it so.
    return vec4<f32>(color * amount, 0.0);
}
