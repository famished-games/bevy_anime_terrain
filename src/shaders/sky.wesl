import bevy_pbr::render::forward_io::{Vertex, decompress_vertex};
import bevy_pbr::render::mesh_view_bindings::{globals, lights, view};
import package::shaders::common::{Style, air, beneath, hash, lightning_at, value_noise, weathered};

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
    let haze = air(style, way);
    // The evening reddens the blue overhead.
    let night = style.weather.x;
    let overcast = style.cover.y;
    var zenith = style.sky.rgb * mix(vec3<f32>(1.0), vec3<f32>(2.1, 1.02, 0.9), style.light.x);
    zenith = mix(zenith, vec3<f32>(dot(haze, vec3<f32>(0.3, 0.59, 0.11)) * 0.85), overcast * 0.8);
    zenith = mix(zenith, vec3<f32>(0.008, 0.015, 0.045), night);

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
    var color = mix(haze, zenith,
        smoothstep(0.0, 0.62, up + (wisps.r - 0.5) * 0.035 * smoothstep(0.02, 0.3, up)));
    let facing = max(dot(way, to_sun), 0.0);
    // Both fade while the sun hands over to the moon.
    let direct = 1.0 - style.moon.y;
    color += tint * (pow(facing, 6.0) * 0.07 + pow(facing, 60.0) * 0.16) * direct;
    // The sun itself is brighter than white: that is where rays.wesl finds it.
    let warmth = style.light.w * (1.0 - night) * (1.0 - overcast) * (1.0 - style.moon.x) * direct;
    color += tint * (pow(facing, 900.0) * 0.7 + smoothstep(0.99955, 0.9997, facing) * 1.5) * warmth;
    // At night, the light is the moon's: a large pale disk, and stars.
    let moonish = smoothstep(0.3, 0.6, night) * (1.0 - overcast * 0.85);
    // Only the moon has a disk: before it rises, the light is still the sun's.
    let moon_disk = moonish * style.moon.x * direct;
    if (moonish > 0.0) {
        // Clouds hide them, even where their edge is still soft.
        let clear = 1.0 - smoothstep(0.02, 0.3, cloud.a) * f32(height < 1.0);
        let sky_up = smoothstep(0.02, 0.25, way.y) * (1.0 - overcast) * clear;
        let q = way.xz / (1.0 + max(way.y, 0.0)) * 150.0;
        let cell = floor(q);
        let h = hash(cell);
        let spot = vec2<f32>(hash(cell + 0.37), hash(cell + 0.71)) * 0.6 + 0.2;
        let d = length(q - cell - spot);
        let twinkle = 0.65 + 0.35 * sin(globals.time * (2.0 + h * 3.0) + h * 40.0);
        let size = mix(0.07, 0.16, smoothstep(0.985, 1.0, h));
        let star = smoothstep(size, size * 0.3, d) * step(0.95, h) * twinkle;
        color += vec3<f32>(0.85, 0.9, 1.0) * star * sky_up * night * 1.2;
        let disk = smoothstep(0.99978, 0.99984, facing);
        // Grey seas on the disk, as seen with the naked eye.
        let side = normalize(cross(to_sun, vec3<f32>(0.0, 1.0, 0.0)));
        let on = vec2<f32>(dot(way, side), dot(way, cross(side, to_sun))) * 55.0;
        let seas = smoothstep(0.45, 0.6, value_noise(on * 3.0 + 4.0) * 0.6 + value_noise(on * 7.0) * 0.4);
        let moon = vec3<f32>(0.95, 0.94, 0.86) * mix(0.95, 0.68, seas);
        color += vec3<f32>(0.45, 0.52, 0.72) * (pow(facing, 2000.0) * 0.14 + pow(facing, 200.0) * 0.05) * moon_disk;
        color = mix(color, moon, disk * moon_disk);
    }
    let amount = style.sky.a;
    let thin = smoothstep(0.5, 0.72, veil.b * 0.65 + wisps.r * 0.35 + (amount - 0.5) * 0.3);
    // At night, only a faint grey: they would show far more than by day.
    let veil_color = mix(mix(haze, vec3<f32>(1.0), 0.75), haze * 1.25, night);
    color = mix(color, veil_color, thin * mix(0.42, 0.25, night) * smoothstep(0.1, 0.45, up) * smoothstep(0.0, 0.15, amount));

    if (cloud.a > 0.004 && height < 1.0 && way.y > -0.02) {
        let shape = cloud.rgb / cloud.a;
        // Seen from inside of the circle of clouds.
        let right = vec3<f32>(cos(turn * 6.2831853), 0.0, sin(turn * 6.2831853));
        let side = (shape.xy - 0.5) * 2.0;
        let depth = sqrt(max(1.0 - dot(side, side), 0.05));
        let normal = normalize(right * side.x + vec3<f32>(0.0, side.y, 0.0) - vec3<f32>(way.x, 0.0, way.z) * depth);
        // Light comes from the sun, and from all of the sky above.
        let light = dot(normal, to_sun) * 0.4 + normal.y * 0.5 + facing * 0.2 + 0.08;
        // Against a golden sky, the clouds are lilac.
        let cool = mix(mix(haze, zenith, 0.4) * vec3<f32>(0.80, 0.94, 0.90) + vec3<f32>(0.15, 0.14, 0.13), vec3<f32>(0.50, 0.42, 0.62), style.light.x * 0.6);
        let soft = mix(haze, vec3<f32>(1.0, 0.99, 0.95), 0.6) * 0.96;
        var body = mix(cool, soft, smoothstep(0.04, 0.22, light));
        body = mix(body, vec3<f32>(1.0, 0.985, 0.91), smoothstep(0.41, 0.57, light));
        body += tint * (pow(facing, 14.0) * (1.0 - smoothstep(0.3, 0.95, cloud.a)) * 0.5 * warmth);
        // The sky between us and the farthest ones.
        body = mix(body * mix(vec3<f32>(1.0), tint, 0.75), haze, smoothstep(0.28, 0.0, height) * 0.75);
        // Grey under the rain, dark blue with silver edges at night.
        body = mix(body, vec3<f32>(dot(body, vec3<f32>(0.3, 0.59, 0.11))) * 0.82, overcast * 0.6);
        body = mix(body, body * vec3<f32>(0.14, 0.18, 0.3) + vec3<f32>(0.25, 0.28, 0.36) * smoothstep(0.4, 0.6, light) * 0.35, night);
        let there = smoothstep(shape.z - 0.04, shape.z + 0.04, amount * 1.1 - 0.05);
        color = mix(color, body, smoothstep(0.25, 0.75, cloud.a) * there);
    }
    // A low grey ceiling, in wide bands, when it rains or snows.
    if (overcast > 0.0) {
        let bands = veil.b * 0.55 + wisps.r * 0.45;
        let deck = haze * mix(0.8, 1.05, smoothstep(0.35, 0.65, bands)) * (1.0 - style.weather.w * 0.3);
        color = mix(color, deck, overcast * 0.9 * smoothstep(-0.02, 0.1, way.y));
    }
    // Lightning: the whole sky, and a bolt somewhere around.
    let strike = lightning_at(style);
    if (strike.y > 0.01) {
        let around = fract(turn - hash(vec2<f32>(strike.x, 4.2)) + 0.5) - 0.5;
        let h = way.y;
        let jag = (value_noise(vec2<f32>(h * 38.0, strike.x * 7.0)) - 0.5) * 0.012
            + (value_noise(vec2<f32>(h * 7.0, strike.x * 3.0 + 1.0)) - 0.5) * 0.03;
        let width = max(fwidth(around), 0.0004) * 1.5;
        let bolt = smoothstep(width, 0.0, abs(around - jag)) * step(0.0, h) * smoothstep(0.42, 0.3, h);
        color = mix(color, vec3<f32>(1.5, 1.5, 1.7), bolt * strike.y);
    }
    // Under the horizon, what the haze hides.
    color = mix(haze, color, smoothstep(-0.005, 0.03, way.y));
    if (style.horizon.x > 0.0 && angle < 0.0) {
        color = beneath(style, way);
    }
    // The outermost rows touch each other.
    if (style.horizon.x > 0.0 && far.a > 0.004 && far_v > 0.02 && far_v < 0.98) {
        let shape = far.rgb / far.a;
        let right = vec3<f32>(cos(turn * 6.2831853), 0.0, sin(turn * 6.2831853));
        let lean = (shape.r - 0.5) * 2.0 + (grain.r - 0.5) * 0.4;
        let normal = normalize(right * lean * 1.6 + vec3<f32>(0.0, 0.55, 0.0)
            - normalize(vec3<f32>(way.x, 0.0, way.z)) * 0.6);
        let lit = smoothstep(0.4, 0.52, dot(normal, to_sun));
        let plants = mix(style.grass_shadow.rgb, mix(style.grass_a.rgb, style.grass_b.rgb, 0.2 + grain.g * 0.3), lit);
        let stone = mix(style.rock_shadow.rgb, style.rock_b.rgb, lit);
        let white = mix(style.snow_shadow.rgb, style.snow.rgb, lit);
        let matter = shape.g + (grain.b - 0.5) * 0.05;
        var body = mix(plants, stone, smoothstep(0.2, 0.3, matter));
        body = weathered(style, mix(body, white, smoothstep(0.7, 0.8, matter)) * mix(vec3<f32>(1.0), tint, 0.5));
        // Against the sun, the sides still differ a little.
        body *= mix(mix(0.7, 1.12, smoothstep(-0.12, 0.12, lean)), 1.0, lit);
        // The air before it takes the blue of the sky, then the colour of the haze.
        let before = mix(haze, zenith, 0.3 * (1.0 - shape.b));
        body = mix(body, before, shape.b);
        color = mix(color, body, smoothstep(0.3, 0.7, far.a) * smoothstep(-0.05, -0.005, angle));
    }
    return vec4<f32>(color, 1.0);
}
