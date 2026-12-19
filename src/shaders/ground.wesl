import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::{globals, view};
import package::shaders::common::{Light, Style, apply_haze, cel, decode_normal, dirt_color, grass_color, sun, value_noise, wind_wave};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> style: Style;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var map_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var map_sampler: sampler;
// r = rock, g = snow, b = sand, a = depth of the water
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var surface_texture: texture_2d<f32>;

// Same as `DEEPEST` in data.rs.
const DEEPEST: f32 = 12.0;

// Cliffs: wide cracks running down, and thin beds of stone.
fn rock_color(light: Light, position: vec3<f32>, normal: vec3<f32>) -> vec3<f32> {
    let around = position.x * 0.8 + position.z * 0.6 + position.y * 0.13;
    let across = position.x * 0.6 - position.z * 0.8;
    let cracks = value_noise(vec2<f32>(around * 0.55, position.y * 0.16)) * 0.6
        + value_noise(vec2<f32>(across * 0.9 + 40.0, position.y * 0.3)) * 0.4;
    let beds = value_noise(vec2<f32>(position.y * 0.9 + cracks * 1.5, around * 0.05));
    let base = mix(style.rock_a.rgb, style.rock_b.rgb, smoothstep(0.42, 0.58, beds));
    return cel(style, light, (cracks - 0.5) * 3.4, base, style.rock_shadow.rgb, style.rock_b.rgb * 1.1);
}

// The open sea: turquoise over the shallows, with crests rolling to the shore.
fn sea_color(position: vec3<f32>, depth: f32, grazing: f32) -> vec3<f32> {
    let time = globals.time;
    let wobble = value_noise(position.xz * 0.22 + time * 0.05) * 2.0
        + value_noise(position.xz * 0.9 - time * 0.08) * 0.6;
    let shade = smoothstep(0.2, 5.5, depth + wobble * 0.6);
    // A few flat tones rather than a gradient.
    let steps = mix(shade, floor(shade * 4.0 + 0.5) / 4.0, 0.65);
    var water = mix(style.shallow_water.rgb, style.water.rgb, steps);
    // Long swells.
    let swell = value_noise(position.xz * vec2<f32>(0.05, 0.16) + vec2<f32>(time * 0.05, time * 0.12));
    water *= 0.93 + 0.12 * smoothstep(0.45, 0.55, swell);
    let drift = position.xz * vec2<f32>(0.35, 1.5) + vec2<f32>(time * 0.2, time * 0.12);
    let far = smoothstep(220.0, 60.0, distance(position, view.world_position));
    let glints = smoothstep(0.75, 0.79, value_noise(drift) * 0.7 + value_noise(drift * 2.7) * 0.3) * far;
    water = mix(water, style.haze.rgb, clamp(grazing * 0.6, 0.0, 1.0));
    // Crests follow the depth, hence the shore, and break as they reach it.
    let phase = fract(depth * 0.55 + time * 0.11 + wobble * 0.22);
    let crest = smoothstep(0.86, 0.9, phase) * (1.0 - smoothstep(0.96, 1.0, phase));
    let broken = smoothstep(0.32, 0.4, value_noise(position.xz * 0.7 + 9.0));
    let rolling = crest * broken * smoothstep(3.6, 1.2, depth);
    let lapping = smoothstep(0.3, 0.22, depth + (wobble - 1.3) * 0.12 + sin(time * 0.9) * 0.07);
    return mix(water, style.foam.rgb, clamp(max(max(rolling, lapping), glints * 0.45), 0.0, 1.0));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let map = textureSample(map_texture, map_sampler, in.uv);
    let position = in.world_position.xyz;
    let normal = decode_normal(map);
    let light = sun(normal, position, in.position.xy);
    let to_view = normalize(view.world_position - position);

    let wave = wind_wave(style, position.xz, globals.time);
    // Seen between the tufts, hence as dark as their roots.
    var grass = grass_color(style, light, 0.0, map.g)
        * (1.0 - style.wind_detail.w) * (1.0 - wave * style.wind_detail.z);
    // Further than the flowers are drawn, the ground takes their colour.
    let soft = max(style.cel.z, 0.001);
    let sunny = smoothstep(style.cel.x - soft, style.cel.x + soft, light.value)
        * smoothstep(0.25, 0.75, light.shadow);
    let flowers = style.far_tint.rgb * light.tint * mix(vec3<f32>(0.55, 0.6, 0.75), vec3<f32>(0.95), sunny);
    let reach = distance(position, view.world_position) / style.wet.z;
    grass = mix(grass, flowers, style.far_tint.a * smoothstep(0.65, 0.95, reach));
    // Broad strokes on the bare ground.
    let strokes = smoothstep(0.4, 0.6, value_noise(position.xz * vec2<f32>(0.9, 2.3)));
    // Ragged shadow edges, as the tufts give to the grass.
    let dabs = value_noise(position.xz * vec2<f32>(3.1, 6.3)) - 0.5;
    var dirt = dirt_color(style, light, dabs, strokes);
    // Wet mud: short streaks of sky, on the sides facing the sun.
    let gloss = dot(normal, normalize(light.direction + to_view));
    let streak = smoothstep(0.74, 0.8, value_noise(position.xz * vec2<f32>(6.0, 19.0) + 31.0));
    dirt = mix(dirt, style.haze.rgb, smoothstep(0.78, 0.95, gloss) * streak * light.shadow * style.wet.x * 0.4);

    // A ragged border reads as paint rather than as a blur.
    let border = map.r + (value_noise(position.xz * 5.0) - 0.5) * 0.35;
    var color = mix(dirt, grass, smoothstep(0.35, 0.55, border));

    let cover = textureSample(surface_texture, map_sampler, in.uv);
    let edge = (value_noise(position.xz * 1.7 + 3.0) - 0.5) * 0.45 + dabs * 0.2;
    let sandy = smoothstep(0.4, 0.5, cover.b + edge * 0.5);
    let sand = cel(style, light, dabs * 0.6, style.sand.rgb * mix(0.96, 1.03, strokes),
        style.sand_shadow.rgb, style.sand.rgb);
    color = mix(color, sand, sandy);
    let rocky = smoothstep(0.42, 0.52, cover.r + edge * 0.7);
    if (rocky > 0.0) {
        color = mix(color, rock_color(light, position, normal), rocky);
    }
    let snowy = smoothstep(0.42, 0.5, cover.g + edge * 0.8);
    let snow = cel(style, light, dabs * 0.7, style.snow.rgb * mix(0.965, 1.0, strokes),
        style.snow_shadow.rgb, vec3<f32>(1.0));
    color = mix(color, snow, snowy);

    // Still water: a flat tone, lighter at grazing angles, with a few drifting dabs.
    let depth = in.uv_b.x - style.wet.y + dabs * 0.05;
    let shore = 1.0 - smoothstep(-0.02, 0.02, depth);
    let grazing = pow(1.0 - max(to_view.y, 0.0), 2.0);
    let drift = position.xz * vec2<f32>(0.7, 2.6) + vec2<f32>(globals.time * 0.15, globals.time * 0.05);
    let ripples = smoothstep(0.66, 0.7, value_noise(drift));
    var water = mix(style.water.rgb, style.haze.rgb, clamp(grazing * 0.75 + ripples * 0.14, 0.0, 1.0));
    if (style.wet.w > 0.5) {
        // Nothing but deep water beyond the terrain.
        let out = max(abs(in.uv.x - 0.5), abs(in.uv.y - 0.5)) - 0.5;
        let bed = max(cover.a, smoothstep(0.0, 0.02, out));
        water = sea_color(position, bed * bed * DEEPEST, grazing);
    }
    // Soaked earth all around.
    color *= mix(0.6, 1.0, smoothstep(0.06, 0.3, depth));
    color = mix(color, water * mix(0.65, 1.0, light.shadow), shore);
    return vec4<f32>(apply_haze(style, color, position), 1.0);
}
