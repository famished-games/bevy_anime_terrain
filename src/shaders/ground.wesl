import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::{globals, view};
import package::shaders::common::{Light, Style, above, air, apply_haze, clouded, cloud_shadow, puddle, puddles, snowed, decode_normal, beneath, dapple, far_blur, grass_color, hash, meadow, stone_color, sun, turned, value_noise, wind_wave, gust_sheen, squall};
import package::shaders::inspect::{GROUND, inspected};
import package::shaders::strokes::{Spot, crisp, dirt_at, flat_tones, painted, spot_at};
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
// The whole of the ground around each point: X and Z of its normal, then half of its
// `rise_of` where it is the steepest. See broad.rs.
@group(constants::MATERIAL_BIND_GROUP) @binding(9) var broad: texture_2d<f32>;

// The marks in the snow, see snow.rs. Middle of what the texture shows, how far from it, then
// 1 if there is anything.
@group(constants::MATERIAL_BIND_GROUP) @binding(10) var<uniform> window: vec4<f32>;
// How deep the snow is pressed, then how much is thrown up around.
@group(constants::MATERIAL_BIND_GROUP) @binding(11) var tracks: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(12) var tracks_sampler: sampler;
const SPAN: f32 = 81.92;
const TRACK_DEEPEST: f32 = 0.6;
const TRACK_HIGHEST: f32 = 0.3;

// Only for the tiles near a tunnel, see `ground_of` in generate.rs.
// Whether a point of the ground is in the mouth of a tunnel, where it must open: behind
// its front wall, under its vault.
@if(MOUTHS)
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

struct Rock {
    // Slope of the faces of the stones, in the world.
    tilt: vec3<f32>,
    // The same without their chips, then the tone.
    block: vec4<f32>,
    // Random, the same for a whole stone, from -0.5 to 0.5.
    tone: f32,
    // What the stones above hide from the sky.
    hidden: f32,
}

// The painting is laid on the rock from the nearest of a few directions: walls, slopes and
// flat ground, seen from eight sides.
struct Side {
    right: vec3<f32>,
    up: vec3<f32>,
    // Another part of the painting on each.
    shift: vec2<f32>,
}

// `turn` is in eighths of a turn, `rise` from 0 for a wall to 2 for flat ground.
fn side_of(turn: f32, rise: f32) -> Side {
    let around = select(turn, 0.0, rise > 1.5) * 0.7853982;
    let back = vec3<f32>(-sin(around), 0.0, -cos(around));
    let up = back * sin(rise * 0.7853982) + vec3<f32>(0.0, cos(rise * 0.7853982), 0.0);
    return Side(vec3<f32>(-back.z, 0.0, back.x), up, fract(vec2<f32>(turn * 0.37, 0.0) + rise * vec2<f32>(0.41, 0.23)));
}

// From which side a slope is painted. As `rise` in broad.rs.
fn rise_of(normal: vec3<f32>) -> f32 {
    return clamp((1.15 - acos(clamp(normal.y, 0.0, 1.0))) / 0.48, 0.0, 2.0);
}

// The sides a point is painted from: the nearest one, and the next near a border.
struct Sides {
    first: Side,
    second: Side,
    // From 0, right in front of the first, to 0.5, halfway to the second.
    far: f32,
}

fn sides_of(way: vec2<f32>, rise: f32) -> Sides {
    let at = vec2<f32>(atan2(way.x, way.y) / 0.7853982, rise);
    let nearest = round(at);
    let off = at - nearest;
    let far = abs(off) * vec2<f32>(f32(nearest.y < 1.5), 1.0);
    let step = select(vec2<f32>(0.0, sign(off.y)), vec2<f32>(sign(off.x), 0.0), far.x > far.y);
    let next = nearest + step;
    return Sides(side_of(nearest.x, nearest.y), side_of(next.x, next.y), max(far.x, far.y));
}

// What the rock of a point is a part of.
struct Lie {
    sides: Sides,
    // The normal of all that is around, as steep as it is here.
    whole: vec3<f32>,
    // 1 on the narrow band where a wall meets the ground.
    foot: f32,
}

// Its sides are those of the whole of the cliff, or each of its bumps would cut the stones.
// `normal`: that of the map, `smooth_normal`: without its bumps, `face`: that of the triangle.
fn lie_at(uv: vec2<f32>, normal: vec3<f32>, smooth_normal: vec3<f32>, face: vec3<f32>, around: bool) -> Lie {
    var whole = vec3<f32>(smooth_normal.xz * 0.5 + 0.5, rise_of(face) * 0.5);
    if (!around) {
        whole = textureSampleLevel(broad, map_sampler, uv, 0.0).xyz;
    }
    let way = normalize(whole.xy - 0.5 + vec2<f32>(1e-5));
    var sides = sides_of(way, whole.z * 2.0);
    if (dot(cross(sides.first.right, sides.first.up), face) < 0.5) {
        // The ground turns too fast there: stones would be stretched along it.
        sides = sides_of(face.xz, rise_of(face));
    }
    var foot = 0.0;
    if (whole.z < 0.55 && normal.y > 0.5) {
        let reach = max(0.7 / max(style.extent.xy, vec2<f32>(1.0)), 1.5 / vec2<f32>(textureDimensions(map_texture)));
        let above = decode_normal(textureSampleLevel(map_texture, map_sampler, uv - way * reach, 0.0));
        foot = smoothstep(0.08, 0.16, normal.y - above.y);
    }
    let turned_as = way * length(smooth_normal.xz);
    return Lie(sides, normalize(smooth_normal + vec3<f32>(turned_as.x, smooth_normal.y, turned_as.y)), foot);
}

// Which of two paintings shows where they meet: `part` goes from 0 to 1 as one takes over
// from the other. Whole stones of each stand before those of the other, from `reach` before
// the middle, rather than being cut by a line.
fn meeting(part: f32, first: f32, second: f32, reach: f32, pixel: f32) -> f32 {
    return above(0.5, part + clamp((second - first) * 3.0, -1.0, 1.0) * reach, pixel);
}

// The painting, turned over in one area out of two and taken elsewhere from one to the next:
// no stone is seen twice in a row.
fn stones_in(rank: f32, p: vec2<f32>, x: vec2<f32>, y: vec2<f32>) -> vec4<f32> {
    let over = vec2<f32>(1.0 - 2.0 * fract(rank * 0.5) * 2.0, 1.0);
    let s = textureSampleGrad(rock, rock_sampler, (p + rank * vec2<f32>(0.618, 0.387)) * over, x * over, y * over);
    return vec4<f32>((s.r - 0.5) * over.x + 0.5, s.gba);
}

fn stones_at(p: vec2<f32>, x: vec2<f32>, y: vec2<f32>) -> vec4<f32> {
    let area = value_noise(p * 0.8 + 9.0) * 7.0;
    let rank = floor(area);
    let part = area - rank;
    var here = vec4<f32>(0.0);
    if (part < 0.75) {
        here = stones_in(rank, p, x, y);
    }
    if (part <= 0.25) {
        return here;
    }
    let there = stones_in(rank + 1.0, p, x, y);
    if (part >= 0.75) {
        return there;
    }
    return mix(here, there, meeting(part, here.b / 0.7, there.b / 0.7, 0.25, clamp((length(x) + length(y)) * 3.0, 0.002, 0.1)));
}

fn stones_on(side: Side, position: vec3<f32>, x: vec3<f32>, y: vec3<f32>, k: f32) -> Rock {
    let p = vec2<f32>(dot(position, side.right), dot(position, side.up)) * k + side.shift;
    let s = stones_at(p, vec2<f32>(dot(x, side.right), dot(x, side.up)) * k, vec2<f32>(dot(y, side.right), dot(y, side.up)) * k);
    let slope = (s.rg - 0.5) * 4.0;
    return Rock(side.right * slope.x + side.up * slope.y, vec4<f32>(0.0), (s.b - 0.5) / 0.7, s.a);
}

// The stones of a painting of `size` metres.
fn stones(sides: Sides, position: vec3<f32>, x: vec3<f32>, y: vec3<f32>, size: f32) -> Rock {
    let k = 1.0 / size;
    let first = stones_on(sides.first, position, x, y, k);
    if (sides.far < 0.25) {
        return first;
    }
    let second = stones_on(sides.second, position, x, y, k);
    let part = meeting(sides.far, first.tone, second.tone, 0.25, 0.004);
    return Rock(mix(first.tilt, second.tilt, part), vec4<f32>(0.0), mix(first.tone, second.tone, part), mix(first.hidden, second.hidden, part));
}

// The same from close, where the border between two faces is several pixels wide: it would be
// a line of all the tones between theirs. A point there is on the nearest of the two.
fn sharp_stones(sides: Sides, position: vec3<f32>, x: vec3<f32>, y: vec3<f32>, size: f32, towards: vec3<f32>) -> Rock {
    let here = stones(sides, position, x, y, size);
    let v = dot(here.tilt, towards);
    let change = vec2<f32>(dpdx(v), dpdy(v));
    // As in art.rs.
    let texel = size / 1024.0;
    if (texel < 1.3 * max(length(x), length(y))) {
        return here;
    }
    // From one face to the other, along the ground.
    let across = cross(x, y);
    let u = cross(y, across);
    let slope = (u * change.x + cross(across, x) * change.y) / dot(x, u);
    let steep = length(slope) * texel;
    if (steep < 0.01 || steep > 1.0) {
        return here;
    }
    let step = slope / length(slope) * texel * 2.0;
    let bright = stones(sides, position + step, x, y, size);
    let dark = stones(sides, position - step, x, y, size);
    let low = dot(dark.tilt, towards);
    let range = dot(bright.tilt, towards) - low;
    if (range < steep * 2.0) {
        // Not the border of two faces, but the end of another one.
        return here;
    }
    let part = above(0.5, (v - low) / range, (abs(change.x) + abs(change.y)) / range);
    return Rock(mix(dark.tilt, bright.tilt, part), vec4<f32>(0.0), mix(dark.tone, bright.tone, part), mix(dark.hidden, bright.hidden, part));
}

// Which of two stones is before the other, rather than a mix of both. `part`: how much of
// the second.
fn before(first: Rock, second: Rock, part: f32, pixel: f32) -> Rock {
    let shown = above(0.5, part + (second.tone - first.tone) * 0.4 * (1.0 - abs(part * 2.0 - 1.0)), pixel);
    return Rock(mix(first.tilt, second.tilt, shown), vec4<f32>(0.0), mix(first.tone, second.tone, shown), mix(first.hidden, second.hidden, shown));
}

// The stones of the cliff, then smaller ones between them, as long as they can be told
// apart. They keep their size up to 300 metres: nothing changes as one walks. Further away,
// larger ones take their place, or they would be specks.
fn rock_at(position: vec3<f32>, x: vec3<f32>, y: vec3<f32>, normal: vec3<f32>, sides: Sides, light: vec3<f32>) -> Rock {
    // Beds rise and fall over a cliff.
    let p = position + vec3<f32>(0.0, value_noise(position.xz * 0.03 + 19.0) * 6.0, 0.0);
    let away = distance(position, view.world_position);
    // What would only be a few pixels wide melts into the stone it is on.
    let calm = mix(1.0, 3.0, smoothstep(25.0, 130.0, away));
    let level = max(log2(away / 230.0) / 1.585, 0.0);
    let size = 34.0 * exp2(floor(level) * 1.585);
    let part = smoothstep(0.25, 0.65, fract(level));
    var found = sharp_stones(sides, p, x * calm, y * calm, size, light);
    if (part > 0.0) {
        found = before(found, stones(sides, p, x * calm, y * calm, size * 3.0), part, 0.05);
    }
    found.block = vec4<f32>(found.tilt, found.tone);
    let small = smoothstep(45.0, 18.0, away);
    if (small > 0.0) {
        let chip = sharp_stones(sides, p, x, y, 6.1, light);
        let left = small * mix(0.28, 0.7, max(smoothstep(-0.1, -0.35, found.tone), found.hidden));
        found.tilt += chip.tilt * left;
        found.tone += chip.tone * left * 0.6;
        found.hidden = max(found.hidden, chip.hidden * left);
    }
    // Slabs rather than blocks where one can walk.
    let steep = smoothstep(0.92, 0.6, normal.y);
    found.tilt *= mix(0.5, 1.0, steep);
    found.block *= vec4<f32>(vec3<f32>(mix(0.5, 1.0, steep)), 1.0);
    found.hidden *= mix(0.4, 1.0, steep);
    return found;
}

fn rock_color(light: Light, position: vec3<f32>, normal: vec3<f32>, lie: Lie, rock: Rock) -> vec3<f32> {
    let facet = normalize(normal + rock.tilt);
    // Two stones, in beds a little tilted. Each block is of one of them.
    let bed = position.y + position.x * 0.2 - position.z * 0.12;
    let layers = value_noise(vec2<f32>(bed * 0.06, (position.x + position.z) * 0.004)) + rock.block.w * 0.8;
    let base = mix(style.rock_a.rgb, style.rock_b.rgb, above(0.5, layers, fwidth(layers))) * (1.0 + rock.block.w * 0.08);
    // Whichever way a cliff faces, its tones must show its stones: they are told from the
    // light the whole of it gets.
    let given = dot(normal, light.direction);
    let middle = vec2<f32>(given * 0.75 + 0.04, given * 0.7 + 0.2);
    let sun = mix(dot(facet, light.direction) + rock.tone * 0.1, middle.x - 0.1, lie.foot);
    // As a tree, a cliff has a side in the sun and a side in the shade, which its blocks
    // only make ragged. Flat ground is in the sun, however low it is.
    let block = dot(normalize(normal + rock.block.xyz), light.direction);
    let side = dot(lie.whole, light.direction) - lie.whole.y * (light.direction.y - 0.45) + (block - given) * 0.4 - 0.23;
    let sky = facet.y - normal.y * 0.75 + rock.tone * 0.15 - max(rock.hidden, lie.foot) * 0.5;
    let lit = above(-0.5, -rock.hidden, fwidth(rock.hidden)) * crisp(light.shadow) * clouded(style);
    return stone_color(style, light, base, style.rock_shadow.rgb, sun, middle, side, sky, lit);
}

// A point of the land, and what is there.
struct Land {
    spot: Spot,
    // Those of the textures of the same names.
    map: vec4<f32>,
    cover: vec4<f32>,
    // How much is under trees too far to be drawn.
    woods: f32,
    // What makes the borders between two grounds ragged.
    edge: f32,
}

// Seen between the tufts, hence as dark as their roots.
fn grass_at(land: Land) -> vec3<f32> {
    let spot = land.spot;
    let light = spot.light;
    let p = spot.position.xz;
    let broad = spot.strokes.r - 0.5;
    var between = light;
    between.blur = far_blur(spot.away);
    between.shade = vec3<f32>(dapple(p, spot.away));
    let calm = mix(1.0, 0.5, smoothstep(80.0, 500.0, spot.away));
    var grass = grass_color(style, between, ((spot.strokes.a - 0.5) * 1.2 + broad * 0.5) * calm,
        clamp(meadow(land.map.g, p, spot.away) + broad * 0.3, 0.0, 1.0))
        * (1.0 - style.wind_detail.w);
    let wave = wind_wave(style, p, globals.time, spot.away);
    let gust = squall(style, p, globals.time);
    grass = gust_sheen(style, grass * (1.0 - wave * style.wind_detail.z * (1.0 - gust)), gust * 0.8);
    // Trees too far to be more than a colour.
    grass = mix(grass, style.grass_shadow.rgb * light.tint * mix(0.62, 1.15, spot.strokes.a * light.shadow), land.woods * 0.8);
    // Further than the flowers are drawn, the ground takes their colour.
    let reach = smoothstep(0.65, 0.95, spot.away / style.wet.z);
    if (reach > 0.0) {
        let soft = max(style.cel.z, 0.001);
        let sunny = smoothstep(style.cel.x - soft, style.cel.x + soft, light.value)
            * smoothstep(0.25, 0.75, light.shadow);
        let flowers = style.far_tint.rgb * light.tint * mix(vec3<f32>(0.55, 0.6, 0.75), vec3<f32>(0.95), sunny);
        grass = mix(grass, flowers, style.far_tint.a * reach);
    }
    // Rain darkens what it soaks.
    return grass * mix(1.0, 0.86, style.weather.y);
}

// Bare earth, which shines once soaked.
fn mud_at(spot: Spot, grass: f32) -> vec3<f32> {
    let dirt = dirt_at(style, spot, grass);
    if (style.wet.x <= 0.0) {
        return dirt;
    }
    // Wet mud: short streaks of sky, on the sides facing the sun.
    let to_view = normalize(view.world_position - spot.position);
    let gloss = dot(spot.normal, normalize(spot.light.direction + to_view));
    let streak = smoothstep(0.74, 0.8, value_noise(spot.position.xz * vec2<f32>(6.0, 19.0) + 31.0));
    return mix(dirt, style.haze.rgb, smoothstep(0.78, 0.95, gloss) * streak * spot.light.shadow * style.wet.x * 0.4);
}

fn sand_at(spot: Spot) -> vec3<f32> {
    var grains = style.sand.rgb * mix(vec3<f32>(0.94, 0.93, 0.92), vec3<f32>(1.0), above(0.4, spot.strokes.r, spot.pixel.x));
    grains = mix(grains, style.sand.rgb * vec3<f32>(1.05, 1.05, 1.08), above(0.72, spot.strokes.r, spot.pixel.x));
    return flat_tones(style, spot, grains, grains * vec3<f32>(0.93, 0.88, 0.8), style.sand_shadow.rgb, smoothstep(0.25, 0.75, spot.light.shadow));
}

fn snow_at(spot: Spot, deep: f32) -> vec3<f32> {
    var powder = style.snow.rgb * mix(vec3<f32>(0.93, 0.955, 0.985), vec3<f32>(1.0), above(0.36, spot.strokes.r, spot.pixel.x));
    // Packed at the bottom of a mark, and bluer: in the shade too.
    let packed = above(0.035, deep, fwidth(deep));
    powder = mix(powder, style.snow_shadow.rgb * 1.08, 0.55 * packed);
    let shade = style.snow_shadow.rgb * mix(vec3<f32>(1.0), vec3<f32>(0.76, 0.8, 0.88), packed);
    return flat_tones(style, spot, powder, mix(powder, shade, 0.45), shade, crisp(spot.light.shadow));
}

// The land, from the top down: what is under another ground is not painted. As a derivative
// also reads the next pixels, each is still told a little further than its border.
// Height of the snow next to its own surface, in metres, around the marks.
fn pressed(p: vec2<f32>) -> f32 {
    let mark = textureSampleLevel(tracks, tracks_sampler, p / SPAN, 0.0).rg;
    return mark.g * TRACK_HIGHEST - mark.r * TRACK_DEEPEST;
}

struct Marked {
    spot: Spot,
    // How deep, in metres.
    deep: f32,
}

// The same point, at the bottom or on the walls of the marks: they are only painted, but as
// if they were dug. `p`: where it is on the terrain.
fn marked(spot: Spot, p: vec2<f32>) -> Marked {
    var found = Marked(spot, 0.0);
    let there = 1.0 - smoothstep(0.75, 1.0, distance(p, window.xy) / max(window.z, 0.01));
    if (window.w < 0.5 || there <= 0.0) {
        return found;
    }
    // What is deep is seen further along the way of the eye: goes down along it until it
    // meets the snow.
    let to_eye = (view.world_position - spot.position) / max(spot.away, 0.01);
    // Less than it should: the bottom of a footprint must show from the height of a player.
    let slant = to_eye.xz / max(to_eye.y, 0.45) * 0.5;
    var depth = 0.0;
    let first = -pressed(p);
    var above_snow = first;
    if (above_snow > 0.004) {
        let down = 0.05;
        for (var i = 0; i < 12; i++) {
            let next = depth + down;
            let left = -pressed(p - slant * next) - next;
            if (left <= 0.0) {
                depth += down * above_snow / max(above_snow - left, 0.0001);
                break;
            }
            depth = next;
            above_snow = left;
        }
    }
    let at = p - slant * depth;
    let here = pressed(at);
    let step = 0.06;
    let slope = vec2<f32>(
        pressed(at + vec2<f32>(step, 0.0)) - pressed(at - vec2<f32>(step, 0.0)),
        pressed(at + vec2<f32>(0.0, step)) - pressed(at - vec2<f32>(0.0, step)),
    ) / (2.0 * step) * there;
    // The walls have the tone of the bottom: the mark is one shape.
    found.deep = max(max(-here, first), 0.0) * there;
    if (found.deep < 0.002 && dot(slope, slope) < 0.0004) {
        return found;
    }
    // The walls hide the sun.
    let sunward = spot.light.direction;
    var hidden = 0.0;
    for (var i = 1; i <= 7; i++) {
        let far = f32(i) * f32(i) * 0.014 + 0.02;
        hidden = max(hidden, pressed(at + sunward.xz * far) - here - max(sunward.y, 0.12) * far);
    }
    // Only what is thrown up around turns to the sun or away from it: in the hollow, one tone
    // for the shade and one for the rest.
    let around = 1.0 - smoothstep(0.01, 0.05, found.deep);
    let normal = normalize(spot.normal - vec3<f32>(slope.x, 0.0, slope.y) * 0.7 * around);
    var turn = dot(normal - spot.normal, sunward);
    turn = max(turn, turn * 0.5);
    found.spot.normal = normal;
    found.spot.light.value += turn;
    found.spot.value += turn;
    found.spot.pixel.z = max(fwidth(found.spot.value), 0.02);
    found.spot.light.shadow *= 1.0 - smoothstep(0.0, 0.03, hidden * there);
    return found;
}

fn land_at(land: Land, uv: vec2<f32>, x: vec3<f32>, y: vec3<f32>, smooth_normal: vec3<f32>, around: bool) -> vec3<f32> {
    let spot = land.spot;
    let on_snow = land.cover.g + land.edge * 0.8;
    let in_snow = fwidth(on_snow);
    let on_sand = land.cover.b + land.edge * 0.5;
    let in_sand = fwidth(on_sand);
    // A ragged border reads as paint rather than as a blur.
    let on_grass = land.map.r + spot.dabs * 0.35;
    let in_grass = fwidth(on_grass);

    let snowy = above(0.46, on_snow, in_snow);
    var hidden = on_snow > 0.46 + in_snow * 2.0;
    var rocky = 0.0;
    var stone = vec3<f32>(0.0);
    // What the snow falls on.
    var top = spot.normal;
    if (land.cover.r > 0.08 && !hidden) {
        let lie = lie_at(uv, spot.normal, smooth_normal, normalize(cross(y, x)), around);
        let found = rock_at(spot.position, x, y, smooth_normal, lie.sides, spot.light.direction);
        // Whole blocks come out of the ground.
        let on_rock = land.cover.r + land.edge * 0.35 + found.tone * 0.28;
        let in_rock = fwidth(on_rock);
        rocky = above(0.46, on_rock, in_rock);
        stone = rock_color(spot.light, spot.position, smooth_normal, lie, found);
        top = mix(top, normalize(smooth_normal + found.tilt), rocky);
        hidden = rocky >= 1.0;
    }
    var color = vec3<f32>(0.0);
    if (!hidden) {
        let sandy = above(0.45, on_sand, in_sand);
        if (sandy < 1.0) {
            let grassy = above(0.45, on_grass, in_grass);
            if (grassy > 0.0) {
                color = grass_at(land);
            }
            if (grassy < 1.0) {
                color = mix(mud_at(spot, land.map.r), color, grassy);
            }
        }
        if (sandy > 0.0) {
            color = mix(color, sand_at(spot), sandy);
        }
    }
    color = mix(color, stone, rocky);
    if (snowy > 0.0) {
        let mark = marked(spot, (uv - 0.5) * style.extent.xy);
        color = mix(color, snow_at(mark.spot, mark.deep), snowy);
    }
    if (style.weather.y > 0.0) {
        let bare = 1.0 - smoothstep(0.35, 0.55, on_grass);
        color = mix(color, puddle(style, color, spot.position), puddles(style, spot.position, spot.normal) * bare * (1.0 - snowy));
    }
    if (style.cover.x <= 0.0) {
        return color;
    }
    // A thin layer: what is under it shows in the marks.
    let mark = marked(spot, (uv - 0.5) * style.extent.xy);
    let white = snowed(style, mark.spot.light, color, top, spot.strokes.b);
    return mix(white, color, above(0.03, mark.deep, fwidth(mark.deep)));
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
    if (amount <= 0.04) {
        return 0.0;
    }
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
    var glints = 0.0;
    if (far > 0.0) {
        glints = smoothstep(0.75, 0.79, value_noise(drift) * 0.7 + value_noise(drift * 2.7) * 0.3) * far;
    }
    // Churned water, lighter, around what the waves beat against: where the land drops into
    // deep water, rather than along beaches, where the crests are enough.
    let steep = smoothstep(0.4, 2.5, depth);
    var near = 0.0;
    if (steep > 0.0) {
        near = coast(uv) * steep;
    }
    water = mix(water, style.shallow_water.rgb * 1.08, near * 0.45);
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
    // Waves surge against rocks and cliffs, then draw back.
    let surge = 0.5 + 0.5 * sin(time * 1.1 + wobble * 1.5 + value_noise(position.xz * 0.05) * 6.2831853);
    let churn = clamp(near * (0.6 + 0.5 * surge), 0.0, 1.0);
    let froth = lace(position, max(trail * 0.7, churn), time);
    let foam = max(max(rolling, lapping), max(glints * 0.45, froth * 0.92));
    return mix(water, style.foam.rgb, clamp(foam, 0.0, 1.0));
}

// On the shores of the sea, each wave runs up the sand in a thin sheet, edged with foam, then
// draws back.
fn lapped(position: vec3<f32>, sand: vec3<f32>, depth: f32, grazing: f32, shadow: f32) -> vec3<f32> {
    let run = 0.17 * (0.5 + 0.5 * sin(globals.time * 0.55 + value_noise(position.xz * 0.04) * 8.0));
    let film = (1.0 - smoothstep(run - 0.012, run + 0.012, depth)) * step(0.0, depth);
    let foam = lace(position * 1.6, smoothstep(run - 0.06, run - 0.01, depth), globals.time);
    if (film <= 0.0) {
        return sand;
    }
    // Clear and shining: the sand shows through, lighter where it mirrors the sky.
    let sheet = mix(sand * 1.08, mirrored(position), clamp(0.3 + grazing * 0.5, 0.0, 1.0));
    let wet = mix(sand, mix(sheet, style.shallow_water.rgb, 0.2), film * 0.7);
    return mix(wet, style.foam.rgb * mix(0.8, 1.0, shadow), foam * film);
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
    // A shader which may leave a hole also runs for all that is hidden: only where there are
    // tunnels. Like the water level, in the space of the terrain, which stays where it is.
    @if(MOUTHS) {
        if (in_mouth(position)) {
            discard;
        }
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
    let grazing = pow(1.0 - max(to_view.y, 0.0), 2.0);
    // Derivatives are taken before any branch.
    let x = dpdx(position);
    let y = dpdy(position);
    let level = select(in.uv_b.x - style.wet.y, 1.0, around);
    var color = vec3<f32>(0.0);
    var depth = level;
    // Nothing shows under the water.
    if (level > -0.1 - fwidth(level) * 2.0) {
        let strokes = painted(paint, paint_sampler, position, x, y);
        let spot = spot_at(style, light, position, normal, strokes);
        let edge = (strokes.b - 0.5) * 0.4 + (strokes.r - 0.5) * 0.3 + spot.dabs * 0.15;
        color = land_at(Land(spot, map, cover, woods, edge), in.uv, x, y, normalize(in.world_normal), around);
        // Soaked earth all around the water, then damp.
        depth += select(spot.dabs * 0.05, 0.0, around);
        let soaked = depth + (strokes.r - 0.5) * 0.12;
        let in_soaked = fwidth(soaked);
        color *= mix(vec3<f32>(0.62, 0.62, 0.66), vec3<f32>(1.0), 0.5 * above(0.09, soaked, in_soaked) + 0.5 * above(0.22, soaked, in_soaked));
        if (style.wet.w > 0.5) {
            color = lapped(position, color, depth, grazing, light.shadow);
        }
    }
    let shore = 1.0 - smoothstep(-0.02, 0.02, depth);
    if (shore > 0.0) {
        var water = vec3<f32>(0.0);
        if (style.wet.w > 0.5) {
            // Nothing but deep water beyond the terrain.
            let bed = max(cover.a, smoothstep(0.0, 0.02, beyond));
            water = sea_color(position, in.uv, bed * bed * DEEPEST, grazing);
        } else {
            // Still water: a flat tone, lighter at grazing angles, with a few drifting dabs.
            let drift = position.xz * vec2<f32>(0.7, 2.6) + vec2<f32>(globals.time * 0.15, globals.time * 0.05);
            let ripples = smoothstep(0.66, 0.7, value_noise(drift));
            water = mix(style.water.rgb, mirrored(position), clamp(grazing * 0.75 + ripples * 0.14, 0.0, 1.0));
        }
        color = mix(color, water * mix(0.65, 1.0, light.shadow), shore);
    }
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
