import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::{globals, view};
import package::shaders::common::{Light, Style, air, apply_haze, cel, clouded, cloud_shadow, puddle, puddles, snowed, decode_normal, dirt_color, beneath, dapple, far_blur, grass_color, grazing_light, hash, meadow, shaded, sun, turned, value_noise, wind_wave, gust_sheen, squall};
import package::shaders::inspect::{GROUND, inspected};
@if(TRIANGLES)
import package::shaders::inspect::{edge_at, with_triangles};

@if(TRIANGLES)
enable primitive_index;

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> style: Style;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var map_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var map_sampler: sampler;
// r = rock, g = snow, b = sand, a = depth of the water
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var surface_texture: texture_2d<f32>;

// See art.rs.
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var paint: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(5) var paint_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(6) var rock: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(7) var rock_sampler: sampler;

// Mirrors `PortalUniform` in material.rs.
struct Portals {
    count: vec4<u32>,
    boxes: array<vec4<f32>, 32>,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(8) var<uniform> portals: Portals;

// Whether a point of the ground is in the mouth of a tunnel, where it must open: behind
// its front wall, under its vault.
fn in_mouth(position: vec3<f32>) -> bool {
    for (var i = 0u; i < portals.count.x; i++) {
        let a = portals.boxes[2u * i];
        let b = portals.boxes[2u * i + 1u];
        let local = position - a.xyz;
        let along = dot(local.xz, b.xy);
        let across = abs(dot(local.xz, vec2<f32>(-b.y, b.x)));
        if (along > 0.05 && along < b.w && across < a.w && local.y > -1.5 && local.y < b.z) {
            return true;
        }
    }
    return false;
}

// Same as `DEEPEST` in data.rs.
const DEEPEST: f32 = 12.0;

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
fn strokes_at(p: vec2<f32>, x: vec2<f32>, y: vec2<f32>) -> vec4<f32> {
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

// See art.rs. Strokes lie on the ground, seen from above.
fn painted(position: vec3<f32>, x: vec3<f32>, y: vec3<f32>) -> vec4<f32> {
    let scale = scale_at(position, 13.0, 38.0);
    let k = 1.0 / scale.size;
    let close = strokes_at(position.xz * k, x.xz * k, y.xz * k);
    if (scale.next <= 0.0) {
        return close;
    }
    let far = strokes_at(position.xz * k * 0.5, x.xz * k * 0.5, y.xz * k * 0.5);
    return mix(close, far, scale.next);
}

struct Rock {
    // Which way the blocks lean, all sizes together.
    tilt: vec3<f32>,
    // Random, the same for a whole block.
    tone: f32,
    // 1 in the cracks.
    crack: f32,
}

// As `strokes_at`: no block is seen twice in a row.
fn blocks_at(p: vec2<f32>, x: vec2<f32>, y: vec2<f32>) -> vec4<f32> {
    let area = value_noise(p * 0.8 + 9.0) * 7.0;
    let rank = floor(area);
    let part = smoothstep(0.42, 0.58, area - rank);
    var here = vec4<f32>(0.0);
    if (part < 1.0) {
        here = textureSampleGrad(rock, rock_sampler, p + fract(rank * vec2<f32>(0.618, 0.387)), x, y);
    }
    if (part <= 0.0) {
        return here;
    }
    let there = textureSampleGrad(rock, rock_sampler, p + fract((rank + 1.0) * vec2<f32>(0.618, 0.387)), x, y);
    return mix(here, there, part);
}

// The painting of the rock, projected from the sides and from above.
fn rock_side(position: vec3<f32>, x: vec3<f32>, y: vec3<f32>, weights: vec3<f32>, size: f32) -> Rock {
    let k = 1.0 / size;
    var all = Rock(vec3<f32>(0.0), 0.0, 0.0);
    if (weights.x > 0.01) {
        let s = blocks_at(position.zy * k, x.zy * k, y.zy * k);
        let t = (s.rg - 0.5) / 0.7;
        all.tilt += vec3<f32>(0.0, t.y, t.x) * weights.x;
        all.tone += s.b * weights.x;
        all.crack += s.a * weights.x;
    }
    if (weights.z > 0.01) {
        let s = blocks_at(position.xy * k + 0.37, x.xy * k, y.xy * k);
        let t = (s.rg - 0.5) / 0.7;
        all.tilt += vec3<f32>(t.x, t.y, 0.0) * weights.z;
        all.tone += s.b * weights.z;
        all.crack += s.a * weights.z;
    }
    if (weights.y > 0.01) {
        let s = blocks_at(position.xz * k + 0.71, x.xz * k, y.xz * k);
        let t = (s.rg - 0.5) / 0.7;
        all.tilt += vec3<f32>(t.x, 0.0, t.y) * weights.y;
        all.tone += s.b * weights.y;
        all.crack += s.a * weights.y * 0.5;
    }
    return all;
}

fn rock_at(position: vec3<f32>, x: vec3<f32>, y: vec3<f32>, normal: vec3<f32>) -> Rock {
    let steep = abs(normal) * vec3<f32>(1.0, 0.8, 1.0);
    var weights = steep * steep * steep * steep;
    weights *= weights;
    weights /= weights.x + weights.y + weights.z;
    // The small part of a side would only blur the others.
    weights = max(weights - 0.06, vec3<f32>(0.0));
    weights /= weights.x + weights.y + weights.z;
    // Beds rise and fall over a cliff.
    let p = position + vec3<f32>(0.0, value_noise(position.xz * 0.03 + 19.0) * 9.0, 0.0);
    let scale = scale_at(position, 17.0, 50.0);
    var found = rock_side(p, x, y, weights, scale.size);
    if (scale.next > 0.0) {
        let far = rock_side(p, x, y, weights, scale.size * 2.0);
        found.tilt = mix(found.tilt, far.tilt, scale.next);
        found.tone = mix(found.tone, far.tone, scale.next);
        found.crack = mix(found.crack, far.crack, scale.next);
    }
    found.tone = (found.tone - 0.5) / 0.7;
    return found;
}

fn rock_color(light: Light, position: vec3<f32>, normal: vec3<f32>, rock: Rock) -> vec3<f32> {
    let facet = normalize(normal + rock.tilt);
    // Layers of another stone, a little tilted.
    let height = position.y + position.x * 0.2 - position.z * 0.12 + rock.tone * 2.0;
    let layers = value_noise(vec2<f32>(height * 0.16, (position.x + position.z) * 0.004));
    var base = mix(style.rock_a.rgb, style.rock_b.rgb, smoothstep(0.4, 0.6, layers));
    base *= 1.0 + rock.tone * 0.14;
    // Between the sun and the shade, faces that only catch some of it.
    let sun_value = dot(facet, light.direction) - light.direction.y + 0.56;
    let edge = style.cel.x;
    let shadow = smoothstep(0.25, 0.75, light.shadow) * clouded(style);
    let grazed = smoothstep(edge - 0.3, edge - 0.25, sun_value);
    let lit = smoothstep(edge - 0.07, edge - 0.02, sun_value);
    let bright = smoothstep(style.cel.y, style.cel.y + 0.05, sun_value);
    // In the shade too, some faces see more of the sky than others.
    let toward = normalize(light.direction.xz + vec2<f32>(1e-4, 0.0));
    let open = facet.y * 0.75 + dot(facet.xz, toward) * 0.35 + rock.tone * 0.1;
    let shade = mix(0.84, 1.0, smoothstep(0.25, 0.32, open)) * mix(1.0, 1.2, smoothstep(0.58, 0.65, open));
    let dark = shaded(style, base, style.rock_shadow.rgb) * shade;
    let dim = mix(dark, base * vec3<f32>(0.72, 0.72, 0.8) * light.tint, 0.62);
    let warm = light.tint * grazing_light(style, lit);
    let sunny = mix(mix(dark, dim, grazed), mix(base, style.rock_b.rgb * 1.12, bright) * warm, lit);
    let color = mix(dark, sunny, shadow);
    return color * (1.0 - rock.crack * 0.4);
}

// What still water reflects of the air.
fn mirrored(position: vec3<f32>) -> vec3<f32> {
    let way = normalize(position - view.world_position);
    return air(style, vec3<f32>(way.x, -way.y, way.z));
}

// Distance to the nearest of points drifting in a grid of cells, in cells.
fn bubbles(p: vec2<f32>, time: f32) -> f32 {
    let i = floor(p);
    let f = p - i;
    var nearest = 8.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let c = vec2<f32>(f32(x), f32(y));
            let h = vec2<f32>(hash(i + c), hash(i + c + 17.31));
            let o = 0.5 + 0.38 * sin(time * 0.6 + 6.2831853 * h);
            nearest = min(nearest, length(c + o - f));
        }
    }
    return nearest;
}

// A sheet of foam full of round holes, which grow as it thins: 1 where it covers.
// `amount` goes from 0, nothing, to 1, solid. Far away, only how much of it covers.
fn lace(position: vec3<f32>, amount: f32, time: f32) -> f32 {
    let bent = vec2<f32>(value_noise(position.xz * 0.3), value_noise(position.zx * 0.3 + 5.0)) * 0.9;
    let p = position.xz * 0.5 + bent;
    let pixel = length(fwidth(p));
    let radius = mix(0.78, 0.08, amount);
    let width = max(pixel, 0.03);
    let sheet = smoothstep(radius - width, radius + width, bubbles(p, time));
    return mix(sheet, amount, smoothstep(0.25, 0.8, pixel)) * smoothstep(0.04, 0.2, amount);
}

// How close the land is, from 1 at the water's edge to 0 some metres away, around
// sea stacks and at the foot of cliffs as along beaches.
fn coast(uv: vec2<f32>) -> f32 {
    let metre = 1.0 / max(style.extent.xy, vec2<f32>(1.0));
    var near = 0.0;
    for (var k = 0; k < 8; k++) {
        let angle = f32(k) * 0.7853982 + 0.31;
        let way = vec2<f32>(cos(angle), sin(angle));
        for (var ring = 0; ring < 2; ring++) {
            let reach = select(3.0, 8.0, ring == 1);
            let at = uv + way * reach * metre;
            let inside = all(at > vec2<f32>(0.0)) && all(at < vec2<f32>(1.0));
            // The depth is stored as a square root: 0.25 is 0.75 metres.
            let land = 1.0 - smoothstep(0.0, 0.25, textureSampleLevel(surface_texture, map_sampler, at, 0.0).a);
            near = max(near, land * f32(inside) * select(1.0, 0.5, ring == 1));
        }
    }
    return near;
}

// The open sea: turquoise over the shallows, with crests rolling to the shore.
fn sea_color(position: vec3<f32>, uv: vec2<f32>, depth: f32, grazing: f32) -> vec3<f32> {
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
    // Churned water, lighter, around what the waves beat against.
    let near = coast(uv);
    water = mix(water, style.shallow_water.rgb * 1.08, near * smoothstep(0.4, 2.5, depth) * 0.45);
    water = mix(water, mirrored(position), clamp(grazing * 0.6, 0.0, 1.0));
    // Crests follow the depth, hence the shore, and break as they reach it.
    let phase = fract(depth * 0.55 + time * 0.11 + wobble * 0.22);
    let crest = smoothstep(0.86, 0.9, phase) * (1.0 - smoothstep(0.96, 1.0, phase));
    let broken = smoothstep(0.32, 0.4, value_noise(position.xz * 0.7 + 9.0));
    let shallow = smoothstep(3.6, 1.2, depth);
    let rolling = crest * broken * shallow;
    let lapping = smoothstep(0.3, 0.22, depth + (wobble - 1.3) * 0.12 + sin(time * 0.9) * 0.07);
    // A broken crest leaves foam behind it, which thins out.
    let since = fract(phase - 0.94);
    let trail = smoothstep(0.22, 0.0, since) * broken * shallow;
    // Waves surge against rocks and cliffs, then draw back: where the land drops into
    // deep water, rather than along beaches, where the crests are enough.
    let surge = 0.5 + 0.5 * sin(time * 1.1 + wobble * 1.5 + value_noise(position.xz * 0.05) * 6.2831853);
    let steep = smoothstep(0.4, 2.5, depth);
    let churn = clamp(near * steep * (0.6 + 0.5 * surge), 0.0, 1.0);
    let froth = lace(position, max(trail * 0.7, churn), time);
    let foam = max(max(rolling, lapping), max(glints * 0.45, froth * 0.92));
    return mix(water, style.foam.rgb, clamp(foam, 0.0, 1.0));
}

@fragment
fn fragment(
    in: VertexOutput,
    @if(TRIANGLES) @builtin(barycentric) inside: vec3<f32>,
    @if(TRIANGLES) @builtin(primitive_index) rank: u32,
) -> @location(0) vec4<f32> {
    var map = textureSample(map_texture, map_sampler, in.uv);
    var cover = textureSample(surface_texture, map_sampler, in.uv);
    let position = in.world_position.xyz;
    // Like the water level, in the space of the terrain, which stays where it is.
    if (in_mouth(position)) {
        discard;
    }
    var normal = decode_normal(map);
    // Beyond the border: see surroundings.rs.
    let beyond = max(abs(in.uv.x - 0.5), abs(in.uv.y - 0.5)) - 0.5;
    let around = beyond > 0.0 && style.wet.w < 0.5;
    var woods = 0.0;
    if (around) {
        let out = max(abs(in.uv - 0.5) - 0.5, vec2<f32>(0.0)) * style.extent.xy;
        let left = smoothstep(0.0, 14.0, length(out));
        // The same bumps as on the map.
        let bump = vec2<f32>(value_noise(position.xz / 6.5), value_noise(position.zx / 6.5 + 31.0)) - 0.5;
        let smooth_normal = normalize(in.world_normal) + vec3<f32>(bump.x, 0.0, bump.y) * 0.6;
        normal = normalize(mix(normal, smooth_normal, left));
        map = mix(map, vec4<f32>(1.0, 0.5, map.ba), left);
        cover = mix(cover, vec4<f32>(in.uv_b.x, in.uv_b.y, 0.0, 0.0), left);
        let p = turned(position.xz);
        woods = smoothstep(0.5, 0.58, value_noise(p / 170.0) * 0.6 + value_noise(p / 43.0) * 0.28 + value_noise(p / 7.0) * 0.12)
            * left * smoothstep(0.75, 0.88, normal.y);
    }
    var light = sun(normal, position, in.position.xy, 0.0);
    light.shadow *= cloud_shadow(style, position.xz, globals.time);
    let to_view = normalize(view.world_position - position);
    // Derivatives must be taken outside of any branch.
    let x = dpdx(position);
    let y = dpdy(position);
    let strokes = painted(position, x, y);
    let dabs = strokes.g - 0.5;

    let away = distance(position, view.world_position);
    let wave = wind_wave(style, position.xz, globals.time, away);
    // Seen between the tufts, hence as dark as their roots.
    var meadow_light = light;
    meadow_light.blur = far_blur(away);
    let calm = mix(1.0, 0.5, smoothstep(80.0, 500.0, away));
    meadow_light.shade = vec3<f32>(dapple(position.xz, away));
    var grass = grass_color(style, meadow_light, ((strokes.a - 0.5) * 1.2 + (strokes.r - 0.5) * 0.5) * calm,
        clamp(meadow(map.g, position.xz, away) + (strokes.r - 0.5) * 0.3, 0.0, 1.0))
        * (1.0 - style.wind_detail.w);
    let gust = squall(style, position.xz, globals.time);
    grass = gust_sheen(style, grass * (1.0 - wave * style.wind_detail.z * (1.0 - gust)), gust * 0.8);
    // Trees too far to be more than a colour.
    grass = mix(grass, style.grass_shadow.rgb * light.tint * mix(0.62, 1.15, strokes.a * light.shadow), woods * 0.8);
    // Further than the flowers are drawn, the ground takes their colour.
    let soft = max(style.cel.z, 0.001);
    let sunny = smoothstep(style.cel.x - soft, style.cel.x + soft, light.value)
        * smoothstep(0.25, 0.75, light.shadow);
    let flowers = style.far_tint.rgb * light.tint * mix(vec3<f32>(0.55, 0.6, 0.75), vec3<f32>(0.95), sunny);
    let reach = away / style.wet.z;
    grass = mix(grass, flowers, style.far_tint.a * smoothstep(0.65, 0.95, reach));
    // Rain darkens what it soaks.
    grass *= mix(1.0, 0.86, style.weather.y);
    var dirt = dirt_color(style, light, dabs, strokes.r) * mix(1.0, 0.72, style.weather.y);
    // Wet mud: short streaks of sky, on the sides facing the sun.
    let gloss = dot(normal, normalize(light.direction + to_view));
    let streak = smoothstep(0.74, 0.8, value_noise(position.xz * vec2<f32>(6.0, 19.0) + 31.0));
    dirt = mix(dirt, style.haze.rgb, smoothstep(0.78, 0.95, gloss) * streak * light.shadow * style.wet.x * 0.4);

    // A ragged border reads as paint rather than as a blur.
    let border = map.r + dabs * 0.35;
    var color = mix(dirt, grass, smoothstep(0.35, 0.55, border));

    let edge = (strokes.b - 0.5) * 0.4 + (strokes.r - 0.5) * 0.3 + dabs * 0.15;
    let sandy = smoothstep(0.4, 0.5, cover.b + edge * 0.5);
    let sand = cel(style, light, dabs * 0.6, style.sand.rgb * mix(0.94, 1.04, strokes.r),
        style.sand_shadow.rgb, style.sand.rgb);
    color = mix(color, sand, sandy);
    if (cover.r > 0.08) {
        let stone = rock_at(position, x, y, normal);
        // Whole blocks come out of the ground.
        let rocky = smoothstep(0.43, 0.49, cover.r + edge * 0.35 + stone.tone * 0.28);
        color = mix(color, rock_color(light, position, normal, stone), rocky);
    }
    let snowy = smoothstep(0.42, 0.5, cover.g + edge * 0.8);
    let snow = cel(style, light, dabs * 0.7, style.snow.rgb * mix(0.955, 1.0, strokes.r),
        style.snow_shadow.rgb, vec3<f32>(1.0));
    color = mix(color, snow, snowy);
    let bare = 1.0 - smoothstep(0.35, 0.55, border);
    color = mix(color, puddle(style, color, position), puddles(style, position, normal) * bare * (1.0 - snowy));
    color = snowed(style, light, color, normal, strokes.b);

    // Still water: a flat tone, lighter at grazing angles, with a few drifting dabs.
    let depth = select(in.uv_b.x - style.wet.y + dabs * 0.05, 1.0, around);
    let shore = 1.0 - smoothstep(-0.02, 0.02, depth);
    let grazing = pow(1.0 - max(to_view.y, 0.0), 2.0);
    let drift = position.xz * vec2<f32>(0.7, 2.6) + vec2<f32>(globals.time * 0.15, globals.time * 0.05);
    let ripples = smoothstep(0.66, 0.7, value_noise(drift));
    var water = mix(style.water.rgb, mirrored(position), clamp(grazing * 0.75 + ripples * 0.14, 0.0, 1.0));
    if (style.wet.w > 0.5) {
        // Nothing but deep water beyond the terrain.
        let bed = max(cover.a, smoothstep(0.0, 0.02, beyond));
        water = sea_color(position, in.uv, bed * bed * DEEPEST, grazing);
    }
    // Soaked earth all around.
    color *= mix(0.6, 1.0, smoothstep(0.06, 0.3, depth));
    // On the shores of the sea, each wave runs up the sand in a thin sheet, edged with
    // foam, then draws back.
    let run = 0.17 * (0.5 + 0.5 * sin(globals.time * 0.55 + value_noise(position.xz * 0.04) * 8.0));
    let film = (1.0 - smoothstep(run - 0.012, run + 0.012, depth)) * step(0.0, depth) * style.wet.w;
    // Clear and shining: the sand shows through, lighter where it mirrors the sky.
    let sheet = mix(color * 1.08, mirrored(position), clamp(0.3 + grazing * 0.5, 0.0, 1.0));
    color = mix(color, mix(sheet, style.shallow_water.rgb, 0.2), film * 0.7);
    let edge_foam = lace(position * 1.6, smoothstep(run - 0.06, run - 0.01, depth), globals.time);
    color = mix(color, style.foam.rgb * mix(0.8, 1.0, light.shadow), edge_foam * film);
    color = mix(color, water * mix(0.65, 1.0, light.shadow), shore);
    color = apply_haze(style, color, position);
    if (around) {
        // As `reach` in surroundings.rs.
        let out = length(max(abs(in.uv - 0.5) - 0.5, vec2<f32>(0.0)) * style.extent.xy);
        let reach = clamp(max(style.extent.x, style.extent.y) * 0.8, 120.0, 2600.0);
        let banks = (value_noise(position.xz / reach * 9.0) - 0.5) * 0.25;
        color = mix(color, beneath(style, -to_view), smoothstep(0.12, 0.8, out / reach + banks * smoothstep(0.0, 0.2, out / reach)));
    }
    var shown = inspected(style.horizon.w, color, normal, light, select(in.uv_b.y, 5.0, around), GROUND);
    @if(TRIANGLES) {
        shown = with_triangles(style.horizon.w, shown, edge_at(inside), rank, 0.0);
    }
    return vec4<f32>(shown, 1.0);
}
