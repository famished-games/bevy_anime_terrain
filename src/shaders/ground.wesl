import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::{globals, view};
import package::shaders::common::{Style, apply_haze, decode_normal, dirt_color, grass_color, sun, value_noise, wind_wave};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> style: Style;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var map_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var map_sampler: sampler;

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

    // Still water: a flat tone, lighter at grazing angles, with a few drifting dabs.
    let depth = in.uv_b.x - style.wet.y + dabs * 0.05;
    let shore = 1.0 - smoothstep(-0.02, 0.02, depth);
    let grazing = pow(1.0 - max(to_view.y, 0.0), 2.0);
    let drift = position.xz * vec2<f32>(0.7, 2.6) + vec2<f32>(globals.time * 0.15, globals.time * 0.05);
    let ripples = smoothstep(0.66, 0.7, value_noise(drift));
    let water = mix(style.water.rgb, style.haze.rgb, clamp(grazing * 0.75 + ripples * 0.14, 0.0, 1.0));
    // Soaked earth all around.
    color *= mix(0.6, 1.0, smoothstep(0.06, 0.3, depth));
    color = mix(color, water * mix(0.65, 1.0, light.shadow), shore);
    return vec4<f32>(apply_haze(style, color, position), 1.0);
}
