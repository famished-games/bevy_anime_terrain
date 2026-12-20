import bevy_pbr::render::forward_io::{Vertex, decompress_vertex};
import bevy_pbr::render::mesh_view_bindings::{globals, lights, view};
import package::shaders::common::Style;

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> style: Style;
// See art.rs.
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var clouds: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var clouds_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var paint: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var paint_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var horizon: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var horizon_sampler: sampler;

// Height of the painting of the clouds, in radians.
const CLOUDS_TOP: f32 = 0.95;
// Those of the painting of the horizon, and of its part under it. See horizon.rs.
const HORIZON_SPAN: f32 = 0.3927;
const HORIZON_UNDER: f32 = 0.0614;

struct Varyings {
    @builtin(position) clip: vec4<f32>,
    @location(0) direction: vec3<f32>,
}

@vertex
fn vertex(in: Vertex) -> Varyings {
    let v = decompress_vertex(in, in.instance_index);
    var out: Varyings;
    // As far as can be.
    out.clip = vec4<f32>(v.position.xy, 0.0, 1.0);
    let near = view.world_from_clip * vec4<f32>(v.position.xy, 1.0, 1.0);
    out.direction = near.xyz / near.w - view.world_position;
    return out;
}

@fragment
fn fragment(in: Varyings) -> @location(0) vec4<f32> {
    let way = normalize(in.direction);
    var to_sun = vec3<f32>(0.0, 1.0, 0.0);
    var tint = vec3<f32>(1.0);
    if (lights.n_directional_lights > 0u) {
        to_sun = lights.directional_lights[0].direction_to_light;
        let color = lights.directional_lights[0].color.rgb;
        tint = color / max(max(color.r, max(color.g, color.b)), 1e-5);
    }
    let haze = style.haze.rgb;

    // The seam is behind a jump of the angle: the derivatives are taken before it.
    let turn = atan2(way.x, -way.z) / 6.2831853;
    let drift = globals.time * 0.00012 * style.wind.w;
    let height = asin(clamp(way.y, -1.0, 1.0)) / CLOUDS_TOP;
    let uv = vec2<f32>(turn + drift, 1.0 - height);
    let wrapped = vec2<f32>(fract(turn), uv.y);
    let here = dpdx(vec2<f32>(turn, uv.y));
    let there = dpdx(wrapped);
    let x = select(here, there, abs(there.x) < abs(here.x));
    let here_y = dpdy(vec2<f32>(turn, uv.y));
    let there_y = dpdy(wrapped);
    let y = select(here_y, there_y, abs(there_y.x) < abs(here_y.x));
    let cloud = textureSampleGrad(clouds, clouds_sampler, uv, x, y);
    // How high it stands only counts above the horizon.
    let angle = height * CLOUDS_TOP;
    let stretch = 1.0 / select(1.0, max(style.horizon.x, 0.01), angle > 0.0);
    let far_v = 1.0 - (angle * stretch + HORIZON_UNDER) / HORIZON_SPAN;
    let scale = vec2<f32>(1.0, stretch * CLOUDS_TOP / HORIZON_SPAN);
    let far = textureSampleGrad(horizon, horizon_sampler, vec2<f32>(turn, far_v), x * scale, y * scale);
    let grain = textureSample(paint, paint_sampler, vec2<f32>(turn * 24.0, angle * 5.0));
    // A plain far below, which slides as one moves.
    let plain = (view.world_position.xz + way.xz / max(-way.y, 0.012) * 500.0) / 1000.0;
    let land = textureSample(paint, paint_sampler, plain * 0.35);
    let fields = textureSample(paint, paint_sampler, plain * 1.3);
    // High, thin clouds, on a flat ceiling.
    let ceiling = way.xz / max(way.y + 0.12, 0.05);
    let wisps = textureSample(paint, paint_sampler, ceiling * vec2<f32>(0.11, 0.16) + drift * 3.0);
    let veil = textureSample(paint, paint_sampler, ceiling * 0.05 + drift * 2.0);

    if (style.haze.a < 0.5) {
        discard;
    }
    if (view.clip_from_view[3].w == 1.0) {
        return vec4<f32>(haze, 1.0);
    }
    if (style.horizon.w > 1.5) {
        // Nothing to learn from it: see inspect.wesl.
        return vec4<f32>(0.018, 0.022, 0.03, 1.0);
    }
    // Lighter in wide brush strokes.
    let up = max(way.y, 0.0);
    var color = mix(haze, style.sky.rgb,
        smoothstep(0.0, 0.62, up + (wisps.r - 0.5) * 0.035 * smoothstep(0.02, 0.3, up)));
    let facing = max(dot(way, to_sun), 0.0);
    color += tint * (pow(facing, 6.0) * 0.07 + pow(facing, 60.0) * 0.16);
    let amount = style.sky.a;
    let thin = smoothstep(0.5, 0.72, veil.b * 0.65 + wisps.r * 0.35 + (amount - 0.5) * 0.3);
    color = mix(color, mix(haze, vec3<f32>(1.0), 0.75), thin * 0.42 * smoothstep(0.1, 0.45, up) * smoothstep(0.0, 0.15, amount));

    if (cloud.a > 0.004 && height < 1.0 && way.y > -0.02) {
        let shape = cloud.rgb / cloud.a;
        // Seen from inside of the circle of clouds.
        let right = vec3<f32>(cos(turn * 6.2831853), 0.0, sin(turn * 6.2831853));
        let side = (shape.xy - 0.5) * 2.0;
        let depth = sqrt(max(1.0 - dot(side, side), 0.05));
        let normal = normalize(right * side.x + vec3<f32>(0.0, side.y, 0.0) - vec3<f32>(way.x, 0.0, way.z) * depth);
        // Light comes from the sun, and from all of the sky above.
        let light = dot(normal, to_sun) * 0.55 + normal.y * 0.45 + facing * 0.15;
        let cool = mix(haze, style.sky.rgb, 0.3) * 0.86 + 0.1;
        let soft = mix(haze, vec3<f32>(1.0), 0.6) * 0.98;
        var body = mix(cool, soft, smoothstep(-0.08, 0.06, light));
        body = mix(body, vec3<f32>(1.0, 0.995, 0.97), smoothstep(0.26, 0.4, light));
        // The sky between us and the farthest ones.
        body = mix(body * mix(vec3<f32>(1.0), tint, 0.5), haze, smoothstep(0.28, 0.0, height) * 0.75);
        let there = smoothstep(shape.z - 0.04, shape.z + 0.04, amount * 1.1 - 0.05);
        color = mix(color, body, smoothstep(0.25, 0.75, cloud.a) * there);
    }
    // Under the horizon, what the haze hides.
    color = mix(haze, color, smoothstep(-0.005, 0.03, way.y));
    if (style.horizon.x > 0.0 && angle < 0.0) {
        // The country around the map, which the haze hides little by little.
        let woods = smoothstep(0.5, 0.56, land.b * 0.7 + fields.r * 0.3);
        var body = mix(mix(style.grass_a.rgb, style.grass_b.rgb, fields.g), style.grass_shadow.rgb, woods * 0.75);
        body = mix(body, mix(style.snow.rgb, style.snow_shadow.rgb, woods), style.horizon.z);
        let sea = mix(style.water.rgb, mix(style.water.rgb, haze, 0.4), smoothstep(0.5, 0.62, fields.r));
        body = mix(body, sea, style.horizon.y) * mix(vec3<f32>(1.0), tint, 0.5);
        color = mix(body, haze, 0.5 + 0.35 * smoothstep(-0.16, 0.0, angle));
    }
    // The outermost rows touch each other.
    if (style.horizon.x > 0.0 && far.a > 0.004 && far_v > 0.02 && far_v < 0.98) {
        let shape = far.rgb / far.a;
        let right = vec3<f32>(cos(turn * 6.2831853), 0.0, sin(turn * 6.2831853));
        let lean = (shape.r - 0.5) * 2.0 + (grain.r - 0.5) * 0.9;
        let normal = normalize(right * lean * 1.6 + vec3<f32>(0.0, 0.55, 0.0)
            - normalize(vec3<f32>(way.x, 0.0, way.z)) * 0.6);
        let lit = smoothstep(0.4, 0.52, dot(normal, to_sun));
        let plants = mix(style.grass_shadow.rgb, mix(style.grass_a.rgb, style.grass_b.rgb, grain.g * 0.7), lit);
        let stone = mix(style.rock_shadow.rgb, style.rock_b.rgb, lit);
        let white = mix(style.snow_shadow.rgb, style.snow.rgb, lit);
        let matter = shape.g + (grain.b - 0.5) * 0.12;
        var body = mix(plants, stone, smoothstep(0.2, 0.3, matter));
        body = mix(body, white, smoothstep(0.7, 0.8, matter)) * mix(vec3<f32>(1.0), tint, 0.5);
        // Against the sun, the sides still differ a little.
        body *= mix(mix(0.7, 1.12, smoothstep(-0.12, 0.12, lean)), 1.0, lit);
        // The air before it takes the blue of the sky, then the colour of the haze.
        let air = mix(haze, style.sky.rgb, 0.3 * (1.0 - shape.b));
        body = mix(body, air, shape.b);
        color = mix(color, body, smoothstep(0.3, 0.7, far.a) * smoothstep(-0.05, -0.005, angle));
    }
    return vec4<f32>(color, 1.0);
}
