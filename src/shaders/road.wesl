// Roads: asphalt and its painted lines, sidewalks, signs and lamps.

import bevy_pbr::render::mesh_functions;
import bevy_pbr::render::forward_io::{Vertex, VertexOutput, decompress_vertex};
import bevy_pbr::render::mesh_view_bindings::{globals, view};
import bevy_pbr::render::view_transformations::position_world_to_clip;
import package::shaders::common::{Light, Style, above, cel, cloud_shadow, clouded, grazing_light, hash, hazed, puddle, puddles, reflection, shaded, snowed, stone_color, sun, value_noise, weathered};
import package::shaders::inspect::{ROAD, inspected};
import package::shaders::strokes::{Spot, dirt_at, painted, spot_at};
@if(TRIANGLES)
import package::shaders::inspect::{edge_at, with_triangles};

@if(TRIANGLES)
enable primitive_index;

// Mirrors `RoadUniform` in road_mesh.rs.
struct Road {
    // half width, lane width, lanes, centre line (1 dashed, 2 solid, 3 double)
    shape: vec4<f32>,
    // edge lines, crosswalks, side of the traffic (1 right, -1 left)
    options: vec4<f32>,
    // space between the lamps, how far from the middle their light falls
    lamps: vec4<f32>,
}

// The light of the lamps on the asphalt, as `lamps` in road_mesh.rs places them: one at
// each half space, on alternate sides.
fn lamp_light(uv: vec2<f32>) -> f32 {
    let spacing = road.lamps.x;
    if (spacing < 1.0) {
        return 0.0;
    }
    let n = round(uv.y / spacing + 0.5);
    let along = uv.y - (n - 0.5) * spacing;
    let side = select(-1.0, 1.0, (u32(max(n, 0.0)) % 2u) == 0u);
    let across = uv.x - side * road.lamps.y;
    let d = along * along / 30.0 + across * across / 14.0;
    return exp(-d * 1.4);
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> style: Style;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> road: Road;
// See art.rs.
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var paint: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var paint_sampler: sampler;

@vertex
fn vertex(in: Vertex) -> VertexOutput {
    let v = decompress_vertex(in, in.instance_index);
    var out: VertexOutput;
    let world_from_local = mesh_functions::get_world_from_local(in.instance_index);
    out.world_position = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(v.position, 1.0));
    out.world_normal = mesh_functions::mesh_normal_local_to_world(v.normal, in.instance_index);
    out.position = position_world_to_clip(out.world_position.xyz);
    // Drawn slightly closer than it is: the distant ground is made of large quads,
    // which would cut through the road.
    out.position.z *= 1.004;
    out.uv = v.uv;
    out.uv_b = v.uv_b;
    out.color = v.color;
    return out;
}

// How much of a pixel `size` wide, centred on `x`, is between `a` and `b`.
fn cover(x: f32, a: f32, b: f32, size: f32) -> f32 {
    return clamp((min(x + size * 0.5, b) - max(x - size * 0.5, a)) / size, 0.0, 1.0);
}

// The same for dashes of `length` every `period`.
fn dashes(x: f32, length: f32, period: f32, size: f32) -> f32 {
    let at = (fract(x / period) - 0.5) * period;
    let sharp = cover(at, -length * 0.5, length * 0.5, size);
    return mix(sharp, length / period, smoothstep(period * 0.3, period * 0.8, size));
}

// Paint at an end of the road, `d` metres before it. `x` is positive on the side of
// those who arrive.
fn end_lines(mark: f32, x: f32, d: f32, size: vec2<f32>) -> f32 {
    if (mark < 0.5 || d > 8.0) {
        return 0.0;
    }
    let half = road.shape.y * road.shape.z * 0.5;
    let crossing = road.options.y;
    // A single lane is shared by both directions.
    let left = select(0.12, -half, road.shape.z < 1.5);
    let lane = cover(x, left, half, size.x);
    var paint = crossing * cover(d, 2.0, 5.0, size.y) * cover(x, 0.2 - half, half - 0.2, size.x)
        * dashes(x, 0.5, 1.0, size.x);
    if (mark < 1.5) {
        let line = mix(0.5, 5.9, crossing);
        paint = max(paint, lane * cover(d, line, line + 0.5, size.y));
    } else if (mark < 2.5) {
        paint = max(paint, lane * cover(d, 0.4, 0.85, size.y) * dashes(x, 0.5, 0.85, size.x));
    }
    return paint;
}

fn road_lines(uv: vec2<f32>, to_end: f32, marks: vec2<f32>) -> f32 {
    let size = max(fwidth(uv), vec2<f32>(0.0001));
    let lane = road.shape.y;
    let lanes = round(road.shape.z);
    let half = lane * lanes * 0.5;
    let x = uv.x;

    // How far the next painted end is, and where the lines must stop before it.
    let near = min(select(1e6, uv.y, marks.x > 0.5), select(1e6, to_end, marks.y > 0.5));
    let clear = mix(0.6, 6.4, road.options.y);
    let open = smoothstep(clear - size.y * 0.5, clear + size.y * 0.5, near);

    var paint = road.options.x * cover(abs(x), half - 0.02, half + 0.14, size.x);
    let k = round((x + half) / lane);
    if (k > 0.5 && k < lanes - 0.5) {
        let off = x + half - k * lane;
        let dashed = cover(off, -0.07, 0.07, size.x) * dashes(uv.y, 3.0, 8.0, size.y);
        let solid = cover(off, -0.07, 0.07, size.x);
        var line = dashed;
        if (abs(k * 2.0 - lanes) < 0.5) {
            let kind = road.shape.w;
            if (kind < 0.5) {
                line = 0.0;
            } else if (kind > 2.5) {
                line = cover(abs(off), 0.08, 0.2, size.x);
            } else if (kind > 1.5 || near < clear + 15.0) {
                // No overtaking close to a junction.
                line = solid;
            }
        }
        paint = max(paint, line * open);
    }
    let side = road.options.z;
    paint = max(paint, end_lines(marks.x, -x * side, uv.y, size));
    return max(paint, end_lines(marks.y, x * side, to_end, size));
}

// A road is smooth: its whole width has one tone, which changes little by little as it turns
// away from the sun. The dabs of the ground would cover it with spots of shade.
fn even_tones(spot: Spot, base: vec3<f32>, shadow: vec3<f32>) -> vec3<f32> {
    let light = spot.light;
    let reaching = smoothstep(0.25, 0.75, light.shadow);
    let sun = reaching * smoothstep(style.cel.x - 0.14, style.cel.x + 0.06, light.value) * clouded(style);
    return mix(shaded(style, base, shadow), base * light.tint * grazing_light(style, reaching), sun);
}

// Broad flat patches, paler where the wheels pass, with darker dabs. `lines`: how much of it
// is under their paint.
fn asphalt(spot: Spot, wheels: f32, lines: f32) -> vec3<f32> {
    let grey = style.asphalt.rgb * mix(1.0, 0.7, style.weather.y);
    let worn = wheels + spot.dabs * 0.9;
    let rare = smoothstep(10.0, 34.0, spot.away) * 0.25;
    var tar = grey * mix(0.94, 1.0, above(0.42, spot.strokes.r, spot.pixel.x));
    tar = mix(tar, grey * 1.08, above(0.6, worn, fwidth(worn)));
    tar = mix(tar, grey * 0.88, above(0.3 + rare, spot.dabs, spot.pixel.y));
    let ground = even_tones(spot, tar, style.asphalt_shadow.rgb * (tar / max(grey, vec3<f32>(0.001))));
    let white = even_tones(spot, style.road_lines.rgb, style.road_lines.rgb * vec3<f32>(0.5, 0.52, 0.64));
    // Worn by the traffic, by whole flakes.
    return mix(ground, white, lines * mix(0.45, 1.0, above(-0.36, spot.dabs, spot.pixel.y)));
}

// Slabs behind a curb, each of its own tone. `at`: metres from the curb and along it.
fn slabs(spot: Spot, at: vec2<f32>, size: vec2<f32>) -> vec3<f32> {
    let curb = at.x < 0.22;
    let slab = vec2<f32>(floor((at.x - 0.22) / 0.9), floor(at.y / 1.2));
    var tone = select(0.95 + 0.09 * hash(slab), 1.09, curb);
    let joint = max(cover(fract(at.y / 1.2) * 1.2, 0.0, 0.05, size.y), cover(at.x, 0.2, 0.25, size.x));
    let row = cover(fract((at.x - 0.22) / 0.9) * 0.9, 0.0, 0.05, size.x) * f32(!curb);
    tone *= 1.0 - 0.24 * max(joint, row);
    return stone_ground(spot, tone * mix(1.0, 0.95, above(0.32, spot.dabs, spot.pixel.y)));
}

fn stone_ground(spot: Spot, tone: f32) -> vec3<f32> {
    let base = style.sidewalk.rgb * tone;
    return even_tones(spot, base, base * vec3<f32>(0.5, 0.53, 0.66));
}

// Which tone the stone at a point of a wall has, from -0.5 to 0.5. `at`: see `Masonry` in
// road_mesh.rs, as `opening`.
fn stone_at(at: vec2<f32>, opening: vec3<f32>) -> f32 {
    // Around the opening, longer stones stand out.
    let over = max(at.y - opening.y, 0.0);
    let ring = length(vec2<f32>(at.x / opening.x, over / opening.z));
    let row = floor(at.y);
    if ((ring - 1.0) * min(opening.x, opening.z) < 0.95) {
        let turn = floor(atan2(over / opening.z, at.x / opening.x) * 4.1);
        return hash(vec2<f32>(select(turn, row + 40.0 * sign(at.x), over <= 0.0), 77.0)) * 0.5;
    }
    let long = 1.7 + 0.9 * hash(vec2<f32>(row, 3.0));
    return hash(vec2<f32>(floor(at.x / long + hash(vec2<f32>(row, 9.0))), row)) - 0.5;
}

// A wall of large stones cut in the rock of the place, each of one tone.
fn masonry(light: Light, normal: vec3<f32>, at: vec2<f32>, opening: vec3<f32>) -> vec3<f32> {
    // No line is quite straight.
    let bent = at + (vec2<f32>(value_noise(at * 1.3), value_noise(at.yx * 1.3 + 7.0)) - 0.5) * 0.16;
    // Four points of the pixel, for borders without steps.
    let x = dpdx(at) * 0.25;
    let y = dpdy(at) * 0.25;
    let tone = (stone_at(bent + x + y, opening) + stone_at(bent + x - y, opening)
        + stone_at(bent - x + y, opening) + stone_at(bent - x - y, opening)) * 0.25;
    let base = mix(style.rock_a.rgb, style.rock_b.rgb, tone + 0.5) * mix(0.85, 1.0, above(0.5, at.y, fwidth(at.y)));
    let given = dot(normal, light.direction);
    return stone_color(style, light, base, style.rock_shadow.rgb, given + tone * 0.5, vec2<f32>(given - 0.19, given + 0.17),
        given, normal.y * 0.4 + tone * 0.45, smoothstep(0.25, 0.75, light.shadow) * clouded(style));
}

@fragment
fn fragment(
    in: VertexOutput,
    @if(TRIANGLES) @builtin(barycentric) inside: vec3<f32>,
    @if(TRIANGLES) @builtin(primitive_index) rank: u32,
) -> @location(0) vec4<f32> {
    let position = in.world_position.xyz;
    let matter = in.color.a;
    var normal = normalize(in.world_normal);
    if (matter < 2.5) {
        // Gentle slopes keep an even tone.
        normal = normalize(normal + vec3<f32>(0.0, 1.5, 0.0));
    }
    // What stands has sides which the sun only grazes: they would be in their own shadow.
    let clear = select(0.0, 0.12, matter > 4.5);
    var light = sun(normal, position + normal * clear, in.position.xy, 0.0);
    light.shadow *= cloud_shadow(style, position.xz, globals.time);
    let size = max(fwidth(in.uv), vec2<f32>(0.0001));
    let lines = road_lines(in.uv, in.uv_b.x, in.color.rg);
    let edge = in.color.r * cover(in.uv.x, 0.24, 0.4, size.x);
    let spot = spot_at(style, light, position, normal, painted(paint, paint_sampler, position, dpdx(position), dpdy(position)));

    var color: vec3<f32>;
    if (matter < 0.5) {
        // Lighter where the wheels pass.
        let lane = road.shape.y;
        let in_lane = abs(fract(in.uv.x / lane + fract(road.shape.z * 0.5)) - 0.5) * lane;
        let wheels = 1.0 - smoothstep(0.25, 0.6, abs(in_lane - 0.8));
        color = asphalt(spot, wheels, lines);
    } else if (matter < 1.5) {
        color = asphalt(spot, 0.0, edge);
    } else if (matter < 2.5) {
        color = slabs(spot, in.uv, size);
    } else if (matter < 3.5) {
        color = stone_ground(spot, 0.86);
    } else if (matter < 4.5) {
        color = dirt_at(style, spot, 0.0);
    } else if (matter < 5.5) {
        let base = in.color.rgb;
        color = cel(style, light, 0.0, base, base * vec3<f32>(0.5, 0.52, 0.66), base * 1.08);
    } else {
        color = masonry(light, normal, in.uv, in.color.rgb);
    }
    if (matter < 1.5) {
        // Wet asphalt mirrors the sky, and holds puddles.
        let to_view = normalize(view.world_position - position);
        let grazing = pow(1.0 - max(to_view.y, 0.0), 3.0);
        color = mix(color, reflection(style, position), style.weather.y * grazing * 0.35);
        color = mix(color, puddle(style, color, position), puddles(style, position, normal) * 0.8);
    }
    color = snowed(style, light, color, normal, spot.strokes.b);
    var seen = weathered(style, color);
    let dark = smoothstep(0.25, 0.6, style.weather.x);
    if (matter < 1.5) {
        // Lit after the night has darkened the rest.
        let pool = lamp_light(in.uv);
        seen += (color * vec3<f32>(1.5, 1.25, 0.8) + vec3<f32>(0.16, 0.12, 0.05)) * pool * dark;
    } else if (matter > 4.5 && matter < 5.5 && in.color.r > 0.9 && in.color.b < in.color.r * 0.8) {
        // The glass of a lamp.
        seen = mix(seen, vec3<f32>(4.0, 3.4, 2.2), dark);
    }
    var shown = inspected(style.horizon.w, hazed(style, seen, position), normal, light, 0.0, ROAD);
    @if(TRIANGLES) {
        shown = with_triangles(style.horizon.w, shown, edge_at(inside), rank, 0.0);
    }
    return vec4<f32>(shown, 1.0);
}
