// Draws the plants kept by cull.wesl.

import bevy_pbr::render::mesh_view_bindings::{globals, view};
import bevy_pbr::render::view_transformations::position_world_to_clip;
import package::shaders::common::{above, Light, apply_haze, clouded, cloud_shadow, gust_sheen, snowed, squall, dapple, decode_normal, far_blur, grass_color, grazing_light, leaf_color, shaded, stone_color, sun, through_leaf, value_noise};
import package::shaders::plant_field::{Field, Plant, CARD, MASKS, OWN, SMOOTH_LEAF, TREE, card_side, card_uv, placed, swayed};
import package::shaders::inspect::{GRASS, LEAVES, PICTURES, SOLID, inspected};
@if(TRIANGLES)
import package::shaders::inspect::{edge_at, with_triangles};
@if(MOTION_VECTOR_PREPASS)
import bevy_pbr::prepass::bindings::previous_view_uniforms;

@if(TRIANGLES)
enable primitive_index;

@group(2) @binding(0) var<uniform> field: Field;
@group(2) @binding(1) var<storage, read> draws: array<u32>;
@group(2) @binding(2) var<storage, read> survivors: array<Plant>;
// See pictures.rs: views of the plant, each one above its normals.
@group(2) @binding(3) var pictures: texture_2d<f32>;
@group(2) @binding(4) var pictures_sampler: sampler;
// See art.rs: leaves, or stones for a boulder.
@group(2) @binding(5) var painting: texture_2d<f32>;
@group(2) @binding(6) var painting_sampler: sampler;

// Same as in pictures.rs.
const AROUND: f32 = 8.0;
const RINGS: vec3<f32> = vec3<f32>(0.09, 0.7, 1.4);
const MARGIN: f32 = 1.1;

// Size of the painting of the stones on a boulder, in metres.
const STONES: f32 = 6.0;

// Besides those of plant_field.wesl: the plant is a picture.
const PICTURE: u32 = 1000u;

struct Varyings {
    // The depth prepass must find exactly the same depth.
    @builtin(position) @invariant clip: vec4<f32>,
    @location(0) world_position: vec3<f32>,
    // Everything flat is shared by a whole plant: one plant is one brush stroke.
    // The root, and how far from a point of the plant its own shadow ends.
    @location(1) @interpolate(flat) root: vec4<f32>,
    @location(2) @interpolate(flat) normal: vec3<f32>,
    // random, colour variation, wind wave, light left by the clouds
    @location(3) @interpolate(flat) traits: vec4<f32>,
    // height along the plant, petal mask
    @location(4) blade: vec2<f32>,
    // colour of its own, or tone of the leaves
    @location(5) @interpolate(flat) own: vec3<f32>,
    // where to read the picture or the leaves
    @location(6) picture: vec2<f32>,
    // the picture looks that way, as angles around and above; or which mesh this is
    @location(7) @interpolate(flat) facing: vec2<f32>,
    @location(8) @interpolate(flat) kind: u32,
    // that of the whole crown rather than of a leaf
    @location(9) soft_normal: vec3<f32>,
    // For a tree, what makes its colour its own. For grass, light in the shade.
    @location(10) @interpolate(flat) mood: vec3<f32>,
}

// Right, top, and towards the eye. Same as in pictures.rs.
fn picture_basis(facing: vec2<f32>) -> mat3x3<f32> {
    let s = sin(facing.x);
    let c = cos(facing.x);
    let forward = vec3<f32>(s * cos(facing.y), sin(facing.y), c * cos(facing.y));
    let right = vec3<f32>(c, 0.0, -s);
    return mat3x3<f32>(right, cross(forward, right), forward);
}

fn towards_eye(position: vec3<f32>) -> vec3<f32> {
    if (view.clip_from_view[3].w == 1.0) {
        return normalize(view.world_from_view[2].xyz);
    }
    return normalize(view.world_position - position);
}

@vertex
fn vertex(
    // position, then the rank of the plant in its bunch
    @location(0) place: vec4<i32>,
    // See `PlantVertex` in plants.rs.
    @location(1) look_of: vec4<f32>,
    // normal, then which mesh this is
    @location(2) lean: vec4<i32>,
    @builtin(instance_index) bunch: u32,
) -> Varyings {
    return placed_vertex(place, look_of, lean, bunch);
}

// Shared by the picture and the depth prepass, which must agree to the last bit. Time
// is that of the field, and not `globals`, which the prepass does not have.
fn placed_vertex(place: vec4<i32>, look_of: vec4<f32>, lean: vec4<i32>, bunch: u32) -> Varyings {
    var out: Varyings;
    let level = u32(lean.w);
    let rank = bunch * field.bunches[level] + u32(place.w);
    if (rank >= draws[15u + level]) {
        // The last bunch is seldom full. Behind the far plane: not drawn.
        out.clip = vec4<f32>(0.0, 0.0, -1.0, 1.0);
        return out;
    }
    let plant = survivors[field.starts[level] + rank];
    let local = vec3<f32>(place.xyz) / 32767.0 * field.scales[level];
    let code = u32(round(look_of.w * 255.0));
    let look = unpack4x8unorm(plant.look);
    let root = plant.position;
    let s = sin(plant.yaw);
    let c = cos(plant.yaw);

    let wave = look.w;
    let tall = field.layer.habitat.w;
    let reach = length(vec2<f32>(field.layer.habitat.z, tall * 0.5)) * MARGIN;
    out.root = vec4<f32>(root, field.layer.surfaces.w * reach * 2.0 * max(plant.width, plant.height));
    out.normal = (field.world_from_local * vec4<f32>(decode_normal(vec4<f32>(0.0, look.xyz)), 0.0)).xyz;
    out.traits = vec4<f32>(plant.luck, look.x, wave, cloud_shadow(field.style, root.xz, field.layer.clock.x));
    out.kind = code;
    if (tall > TREE) {
        // Each tree has its tone, and each part of the forest too.
        let stand = value_noise(root.xz / 55.0 + 3.0) * 0.6 + fract(plant.luck * 37.7) * 0.4;
        out.mood = mix(vec3<f32>(0.74, 0.86, 1.04), vec3<f32>(1.34, 1.16, 0.86), stand);
    } else {
        out.mood = vec3<f32>(dapple(root.xz, distance(root, view.world_position)) * (0.88 + 0.24 * fract(plant.luck * 5.3)));
    }
    if (level == 2u && field.bunches.w == 1u) {
        // Turned towards the camera, at the angle of the nearest picture.
        let center = root + vec3<f32>(0.0, tall * 0.5 * plant.height, 0.0);
        let to_eye = towards_eye(center);
        let above = asin(clamp(to_eye.y, -1.0, 1.0));
        let ring = select(select(2u, 1u, above < 1.05), 0u, above < 0.395);
        out.facing = vec2<f32>(atan2(to_eye.x, to_eye.z), RINGS[ring]);
        let basis = picture_basis(out.facing);
        let side = (basis[0] * local.x + basis[1] * local.y) * reach;
        out.world_position = center + side * vec3<f32>(plant.width, plant.height, plant.width);
        out.clip = position_world_to_clip(out.world_position);
        // Around the plant itself, which has its own orientation.
        let seen = atan2(to_eye.x * c + to_eye.z * s, to_eye.z * c - to_eye.x * s);
        let column = fract(round(seen / 6.2831853 * AROUND) / AROUND + 1.0);
        let inside = vec2<f32>(local.x, -local.y) * 0.5 + 0.5;
        out.picture = vec2<f32>(column + inside.x / AROUND, (f32(ring) * 2.0 + inside.y) / 6.0);
        out.kind = PICTURE;
        out.blade = vec2<f32>(1.0);
        return out;
    }

    out.world_position = root + swayed(field, plant, placed(plant, local), local.y, wave, field.layer.clock.x);
    out.facing = vec2<f32>(f32(level), 0.0);
    out.blade = vec2<f32>(local.y, min(look_of.w * 255.0 / MASKS, 1.0));
    out.own = look_of.rgb;
    let normal = vec3<f32>(lean.xyz) / 127.0;
    out.soft_normal = vec3<f32>(normal.x * c - normal.z * s, normal.y, normal.x * s + normal.z * c);
    if (code == CARD) {
        // Turned towards the camera, whatever the tree does.
        let to_eye = towards_eye(out.world_position);
        let right = normalize(cross(vec3<f32>(0.0, 1.0, 0.0), to_eye) + vec3<f32>(1e-5, 0.0, 0.0));
        let up = cross(to_eye, right);
        let corner = u32(round(look_of.r * 255.0));
        let size = look_of.b * 0.5 * field.scales[level];
        let side = card_side(corner, field.layer.clock.x * (1.0 + wave) + plant.luck * 6.3 + local.x * 3.0, wave);
        out.world_position += (right * side.x * plant.width + up * side.y * plant.height + to_eye * 0.35 * plant.width) * size;
        out.picture = card_uv(corner);
        // Each bunch of leaves is a little round too.
        out.soft_normal += (right * side.x + up * side.y) * 0.4;
    }
    out.clip = position_world_to_clip(out.world_position);
    return out;
}

fn tint_of(in: Varyings) -> vec3<f32> {
    return field.layer.tints[min(u32(fract(in.traits.x * 7.31) * 3.0), 2u)].rgb;
}

fn petal_of(in: Varyings) -> vec3<f32> {
    if (in.kind == OWN) {
        return pow(in.own, vec3<f32>(2.2));
    }
    return select(field.layer.center.rgb, tint_of(in), in.blade.y > 0.75);
}

@fragment
fn fragment(
    in: Varyings,
    @if(TRIANGLES) @builtin(barycentric) inside: vec3<f32>,
    @if(TRIANGLES) @builtin(primitive_index) rank: u32,
) -> @location(0) vec4<f32> {
    // Derivatives must be taken outside of any branch.
    let across = cross(dpdx(in.world_position), dpdy(in.world_position));
    var shown = solid(in, across);
    @if(TRIANGLES) {
        shown = vec4<f32>(with_triangles(field.style.horizon.w, shown.rgb, edge_at(inside), rank, in.traits.x), shown.a);
    }
    return shown;
}

fn solid(in: Varyings, across: vec3<f32>) -> vec4<f32> {
    if (in.kind == SMOOTH_LEAF) {
        return foliage(in, tint_of(in), in.own.g, normalize(in.soft_normal), 1.0);
    }
    if (in.kind > SMOOTH_LEAF) {
        return shade(in, field.layer.center.rgb, normalize(in.soft_normal));
    }
    return shade(in, petal_of(in), normal_of(in, across));
}

// For the layers with leaves, or whose far mesh is a card.
@fragment
fn fragment_cutout(
    in: Varyings,
    @if(TRIANGLES) @builtin(barycentric) inside: vec3<f32>,
    @if(TRIANGLES) @builtin(primitive_index) rank: u32,
) -> @location(0) vec4<f32> {
    var shown = cutout(in);
    @if(TRIANGLES) {
        shown = vec4<f32>(with_triangles(field.style.horizon.w, shown.rgb, edge_at(inside), rank, in.traits.x), shown.a);
    }
    return shown;
}

fn cutout(in: Varyings) -> vec4<f32> {
    let across = cross(dpdx(in.world_position), dpdy(in.world_position));
    let x = dpdx(in.picture);
    let y = dpdy(in.picture);
    var cover = 1.0;
    var seen = vec4<f32>(0.0);
    var look = vec4<f32>(0.0);
    if (in.kind == PICTURE) {
        seen = textureSampleGrad(pictures, pictures_sampler, in.picture, x, y);
        look = textureSampleGrad(pictures, pictures_sampler, in.picture + vec2<f32>(0.0, 1.0 / 6.0), x, y);
        cover = seen.a;
    } else if (in.kind == CARD) {
        seen = textureSampleGrad(painting, painting_sampler, in.picture, x, y);
        cover = seen.g;
    }
    // An edge one pixel wide, for the antialiasing.
    let opacity = clamp((cover - 0.45) / max(fwidth(cover), 0.02) + 0.5, 0.0, 1.0);
    if (opacity < 0.05) {
        discard;
    }
    if (in.kind == PICTURE) {
        let flat_normal = (look.xy - 0.5) * 2.0 / seen.a;
        let depth = sqrt(max(1.0 - dot(flat_normal, flat_normal), 0.0));
        let normal = normalize(picture_basis(in.facing) * vec3<f32>(flat_normal, depth));
        let leafy = clamp(look.z / seen.a, 0.0, 1.0);
        let petal = (seen.rgb + tint_of(in) * look.z + field.layer.center.rgb * look.w) / seen.a;
        if (field.bunches2.x == 1u && leafy > 0.3) {
            // The tone of the leaves is already in the picture.
            return foliage(in, petal, 0.5 + (leafy - 0.86) * 1.5, normal, opacity);
        }
        return vec4<f32>(shade(in, petal, normal).rgb, opacity);
    }
    if (in.kind == CARD) {
        let tone = clamp(seen.r + in.own.g - 0.5, 0.0, 1.0);
        return foliage(in, tint_of(in) * (0.72 + 0.28 * tone), tone, normalize(in.soft_normal), opacity);
    }
    return vec4<f32>(solid(in, across).rgb, opacity);
}

// That of the face, turned towards the camera.
fn normal_of(in: Varyings, across: vec3<f32>) -> vec3<f32> {
    let facing = across * sign(dot(across, view.world_position - in.world_position));
    return facing / max(length(facing), 1e-9);
}

// Painted leaves: see `leaf_color` in common.wesl.
fn foliage(in: Varyings, plain: vec3<f32>, tone: f32, normal: vec3<f32>, opacity: f32) -> vec4<f32> {
    // Out of its own shadow, but not of that of the others.
    let light = sun(normal, in.world_position, in.clip.xy, in.root.w);
    let lit = smoothstep(0.25, 0.75, light.shadow * in.traits.w) * clouded(field.style);
    var color = leaf_color(field.style, light, plain * in.mood, tone, in.traits.x, normal, in.world_position, lit);
    color *= (1.0 - in.traits.z * field.style.wind_detail.z * 0.3);
    color = snowed(field.style, light, color, normal, tone);
    return vec4<f32>(seen_as(in, apply_haze(field.style, color, in.world_position), normal, light), opacity);
}

// See inspect.wesl.
fn seen_as(in: Varyings, shown: vec3<f32>, normal: vec3<f32>, light: Light) -> vec3<f32> {
    var part = GRASS;
    if (in.kind == PICTURE) {
        part = PICTURES;
    } else if (in.kind == CARD || in.kind == SMOOTH_LEAF) {
        part = LEAVES;
    } else if (in.kind > SMOOTH_LEAF || field.layer.misc.w > 0.5) {
        part = SOLID;
    }
    return inspected(field.style.horizon.w, shown, normal, light, select(in.facing.x, 2.0, in.kind == PICTURE), part);
}

// The stones of the cliffs on the faces of a boulder, each seen from the front: how much they
// lean, then what they hide from the sky. As `stones_on` in ground.wesl.
fn painted_stone(in: Varyings, normal: vec3<f32>, away: f32) -> vec4<f32> {
    let left = smoothstep(60.0, 25.0, away) * f32(field.layer.misc.w > 1.5);
    if (left <= 0.0) {
        return vec4<f32>(0.0);
    }
    let right = normalize(vec3<f32>(normal.z, 0.0, -normal.x) + vec3<f32>(1e-4, 0.0, 0.0));
    let up = cross(normal, right);
    let side = mat2x3<f32>(right, up);
    let at = (in.world_position - in.root.xyz) * side / STONES + in.traits.x * vec2<f32>(7.31, 3.17);
    let s = textureSampleGrad(painting, painting_sampler, at, dpdx(in.world_position) * side / STONES, dpdy(in.world_position) * side / STONES);
    // Its hollows are near the ground.
    return vec4<f32>(side * (s.rg - 0.5) * 4.0 * 0.6 * left, s.a * left * smoothstep(0.5, 0.2, in.blade.x));
}

fn shade(in: Varyings, own: vec3<f32>, normal: vec3<f32>) -> vec4<f32> {
    let style = field.style;
    let layer = field.layer;
    // Lit at the root, so that cast shadows have grass-shaped borders too. What has a
    // shadow of its own is lit where it is: a trunk stands in the shade of its crown.
    var at = in.root.xyz + vec3<f32>(0.0, 0.1, 0.0);
    if (layer.surfaces.w > 0.5) {
        at = in.world_position;
    }
    let itself = select(in.root.w, 0.35, in.kind > SMOOTH_LEAF && in.kind != PICTURE);
    var light = sun(normalize(in.normal), at, in.clip.xy, select(0.0, itself, layer.surfaces.w > 0.5));
    light.shadow *= in.traits.w;
    let random = in.traits.x;

    // Far away, a lone bright tuft is a speck.
    let away = distance(in.root.xyz, view.world_position);
    let jitter = (random - 0.5) * mix(1.0, 0.3, smoothstep(60.0, 350.0, away));
    light.blur = far_blur(away);
    if (layer.habitat.w <= TREE) {
        // Tips stand out of the shade, under the open sky.
        let open = clamp(in.blade.x, 0.0, 1.0);
        light.shade = in.mood * mix(vec3<f32>(0.9), vec3<f32>(1.3, 1.34, 1.3), open * open);
    }
    var color = grass_color(style, light, jitter, in.traits.y);
    let sunlit = smoothstep(0.25, 0.75, light.shadow) * clouded(style);
    let tip = clamp(in.blade.x, 0.0, 1.0);
    if (layer.misc.w < 0.5) {
        color += through_leaf(style, light, color, in.world_position) * sunlit * tip * tip;
    }
    color *= mix(1.0 - style.wind_detail.w, 1.0, tip);
    let gust = squall(style, in.root.xz, globals.time);
    color *= 1.0 - in.traits.z * style.wind_detail.z * (1.0 - gust);
    if (layer.habitat.w <= TREE) {
        color = gust_sheen(style, color, gust * tip);
    }

    if (in.blade.y > 0.25) {
        var petal = own;
        var lit = smoothstep(0.25, 0.75, light.shadow) * clouded(style);
        // The same cel edge as the grass below, so a sea of flowers has waves too.
        let soft = max(style.cel.z, 0.001);
        let v = light.value + (random - 0.5) * style.cel.w;
        lit *= mix(1.0, smoothstep(style.cel.x - soft, style.cel.x + soft, v), layer.misc.z);
        let facet = dot(normal, light.direction);
        // Petals catch the light one by one.
        let sheen = mix(0.74, 1.06, smoothstep(0.35, 0.6, facet));
        petal *= mix(1.0, sheen, layer.misc.z);
        let dark = shaded(style, petal, petal * vec3<f32>(0.55, 0.6, 0.75));
        color = mix(dark, petal * light.tint * grazing_light(style, lit), lit);
        if (layer.misc.w < 0.5) {
            color += through_leaf(style, light, petal, in.world_position) * lit * 0.6;
        }
        color *= 1.0 - in.traits.z * style.wind_detail.z * layer.misc.z;
        if (layer.misc.w > 0.5) {
            // Solid objects: one tone per face, as the stones of the cliffs. Pale on top, and
            // darker where they stand.
            let rock = painted_stone(in, normal, away);
            let face = normalize(normal + rock.xyz);
            let height = in.blade.x;
            let stone = own * mix(vec3<f32>(0.84, 0.83, 0.88), vec3<f32>(1.0), above(0.14, height, fwidth(height)));
            color = stone_color(style, light, stone, own * vec3<f32>(0.28, 0.33, 0.55),
                dot(face, light.direction) + max(face.y - 0.4, 0.0) * 0.25, vec2<f32>(0.34, 0.6), facet, face.y - 0.1 - rock.w,
                above(-0.5, -rock.w, fwidth(rock.w)) * smoothstep(0.25, 0.75, light.shadow) * clouded(style));
        }
    }
    // Blades of grass are lit as the ground below.
    let own_normal = select(normalize(in.normal), normal, in.blade.y > 0.25);
    // Snow settles on the tips of the blades, and on top of the rest.
    let bearing = select(vec3<f32>(0.0, mix(0.78, 1.0, tip), 0.0), own_normal, layer.misc.w > 0.5);
    color = snowed(style, light, color, bearing, random);
    return vec4<f32>(seen_as(in, apply_haze(style, color, in.world_position), own_normal, light), 1.0);
}

// The depth prepass, with the normals and the motion of the view when the camera asks for
// them. See `PlantPipeline::prepass_pipeline` in cull.rs.

struct PrepassVaryings {
    @builtin(position) @invariant clip: vec4<f32>,
    @location(0) world_position: vec3<f32>,
    @location(1) @interpolate(flat) normal: vec3<f32>,
    @location(2) soft_normal: vec3<f32>,
    @location(3) picture: vec2<f32>,
    @location(4) @interpolate(flat) kind: u32,
}

// Only when the camera asks for normals or motion: a struct cannot be empty.
@if(NORMAL_PREPASS || MOTION_VECTOR_PREPASS)
struct PrepassOutput {
    @if(NORMAL_PREPASS) @location(0) normal: vec4<f32>,
    @if(MOTION_VECTOR_PREPASS) @location(1) motion: vec2<f32>,
}

@vertex
fn prepass_vertex(
    @location(0) place: vec4<i32>,
    @location(1) look_of: vec4<f32>,
    @location(2) lean: vec4<i32>,
    @builtin(instance_index) bunch: u32,
) -> PrepassVaryings {
    let v = placed_vertex(place, look_of, lean, bunch);
    var out: PrepassVaryings;
    out.clip = v.clip;
    out.world_position = v.world_position;
    out.normal = v.normal;
    out.soft_normal = v.soft_normal;
    out.picture = v.picture;
    out.kind = v.kind;
    return out;
}

@if(NORMAL_PREPASS || MOTION_VECTOR_PREPASS)
fn prepass_output(in: PrepassVaryings) -> PrepassOutput {
    var out: PrepassOutput;
    @if(NORMAL_PREPASS) {
        // Leaves and wood have their own normal, grass and pictures that of the ground.
        let own = in.kind >= SMOOTH_LEAF && in.kind < PICTURE && dot(in.soft_normal, in.soft_normal) > 1e-6;
        let normal = normalize(select(in.normal, in.soft_normal, own));
        out.normal = vec4<f32>(normal * 0.5 + 0.5, 1.0);
    }
    @if(MOTION_VECTOR_PREPASS) {
        // The motion of the camera only: the wind is left out.
        let now = view.unjittered_clip_from_world * vec4<f32>(in.world_position, 1.0);
        let before = previous_view_uniforms.unjittered_clip_from_world * vec4<f32>(in.world_position, 1.0);
        out.motion = (now.xy / now.w - before.xy / before.w) * vec2<f32>(0.5, -0.5);
    }
    return out;
}

// Whether this point is not solid enough for the prepass. Only where the leaves are
// solid: their soft edge is drawn over what is behind them.
fn see_through(in: PrepassVaryings) -> bool {
    let x = dpdx(in.picture);
    let y = dpdy(in.picture);
    var cover = 1.0;
    if (in.kind == PICTURE) {
        cover = textureSampleGrad(pictures, pictures_sampler, in.picture, x, y).a;
    } else if (in.kind == CARD) {
        cover = textureSampleGrad(painting, painting_sampler, in.picture, x, y).g;
    }
    // Same edge as in `cutout`.
    let opacity = clamp((cover - 0.45) / max(fwidth(cover), 0.02) + 0.5, 0.0, 1.0);
    return opacity < 0.999;
}

@if(NORMAL_PREPASS || MOTION_VECTOR_PREPASS)
@fragment
fn prepass_fragment(in: PrepassVaryings) -> PrepassOutput {
    return prepass_output(in);
}

@if(NORMAL_PREPASS || MOTION_VECTOR_PREPASS)
@fragment
fn prepass_cutout(in: PrepassVaryings) -> PrepassOutput {
    if (see_through(in)) {
        discard;
    }
    return prepass_output(in);
}

// Depth only, for the layers with holes.
@fragment
fn prepass_depth_cutout(in: PrepassVaryings) {
    if (see_through(in)) {
        discard;
    }
}
