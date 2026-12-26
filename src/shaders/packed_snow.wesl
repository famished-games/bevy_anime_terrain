// Packed snow: snowballs, snowmen. Painted as the snow of the ground, but the strokes are held
// by the thing, and turn with it. See packed_snow.rs.

import bevy_pbr::render::forward_io::Vertex;
import bevy_pbr::render::mesh_functions::{get_world_from_local, mesh_normal_local_to_world};
import bevy_pbr::render::view_transformations::position_world_to_clip;
import package::shaders::common::{Style, above, apply_haze, sun};
import package::shaders::strokes::{crisp, flat_tones, spot_at};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> style: Style;
// See art.rs.
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var paint: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var paint_sampler: sampler;

struct Varyings {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) local: vec3<f32>,
    @location(3) local_normal: vec3<f32>,
}

@vertex
fn vertex(in: Vertex) -> Varyings {
    var out: Varyings;
    out.world = (get_world_from_local(in.instance_index) * vec4<f32>(in.position, 1.0)).xyz;
    out.clip = position_world_to_clip(out.world);
    out.normal = mesh_normal_local_to_world(in.normal, in.instance_index);
    out.local = in.position;
    out.local_normal = in.normal;
    return out;
}

@fragment
fn fragment(in: Varyings) -> @location(0) vec4<f32> {
    let normal = normalize(in.normal);
    // Painted from three sides.
    let p = in.local * 0.3;
    let sides = pow(abs(in.local_normal), vec3<f32>(6.0));
    let strokes = (textureSample(paint, paint_sampler, p.zy) * sides.x
        + textureSample(paint, paint_sampler, p.xz + 0.37) * sides.y
        + textureSample(paint, paint_sampler, p.xy + 0.71) * sides.z) / (sides.x + sides.y + sides.z);
    // Off its own surface: only what is around it casts a shadow there.
    var light = sun(normal, in.world + normal * 0.05, in.clip.xy, 0.0);
    // It is lit by the side of the sun, wherever the sun is, unlike a ground.
    light.value = style.cel.x + dot(normal, light.direction) - 0.12;
    var spot = spot_at(style, light, in.world, normal, strokes);
    // Broad strokes break the border of the shade.
    spot.value += (strokes.r - 0.5) * 0.3;
    spot.pixel.z = fwidth(spot.value);
    let powder = style.snow.rgb * mix(vec3<f32>(0.82, 0.875, 0.96), vec3<f32>(1.0), above(0.45, strokes.r, spot.pixel.x));
    // Bluer underneath, away from the sky.
    let under = -normal.y + (strokes.r - 0.5) * 0.5 + spot.dabs * 0.2;
    let shade = style.snow_shadow.rgb * mix(vec3<f32>(1.0), vec3<f32>(0.8, 0.84, 0.91), above(0.3, under, fwidth(under)));
    let color = flat_tones(style, spot, powder, mix(powder, shade, 0.45), shade, crisp(light.shadow));
    return vec4<f32>(apply_haze(style, color, in.world), 1.0);
}
