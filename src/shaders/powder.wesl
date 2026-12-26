// Powder thrown out of the snow: small round clouds, painted in two tones. See snow.rs.

import bevy_pbr::render::forward_io::Vertex;
import bevy_pbr::render::mesh_functions::get_world_from_local;
import bevy_pbr::render::mesh_view_bindings::{globals, view};
import bevy_pbr::render::view_transformations::position_world_to_clip;
import package::shaders::common::{Style, above, apply_haze, clouded, hash, shaded, sun, value_noise};

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> style: Style;

struct Varyings {
    @builtin(position) clip: vec4<f32>,
    @location(0) corner: vec2<f32>,
    @location(1) @interpolate(flat) center: vec3<f32>,
    // How old it is, from 0 to 1, then which one it is.
    @location(2) @interpolate(flat) life: vec2<f32>,
}

@vertex
fn vertex(in: Vertex) -> Varyings {
    var out: Varyings;
    let which = hash(in.position.xz * 91.7 + in.normal.xz);
    let age = globals.time - in.uv_b.x;
    // At most `LIFE` in snow.rs.
    let life = age / mix(0.6, 1.4, which);
    out.corner = in.uv;
    out.life = vec2<f32>(life, which);
    if (age < 0.0 || life >= 1.0) {
        return out;
    }
    // It soon stops in the air, then settles, carried by the wind.
    let flown = in.normal * (1.0 - exp(-3.2 * age)) / 3.2;
    let wind = vec3<f32>(style.wind.x, 0.0, style.wind.y) * style.wind.z * (1.0 + style.cover.z);
    let place = in.position + flown + wind * age * age * 0.5 - vec3<f32>(0.0, 1.5 * age * age, 0.0);
    let center = (get_world_from_local(in.instance_index) * vec4<f32>(place, 1.0)).xyz;
    // Swells, then melts away.
    let size = in.uv_b.y * (0.55 + 1.1 * sqrt(life)) * (1.0 - life * life * life);
    let facing = normalize(view.world_position - center);
    let side = normalize(cross(vec3<f32>(0.0, 1.0, 0.0), facing));
    let up = cross(facing, side);
    out.center = center;
    out.clip = position_world_to_clip(center + (side * in.uv.x + up * in.uv.y) * size);
    return out;
}

@fragment
fn fragment(in: Varyings) -> @location(0) vec4<f32> {
    let lumps = value_noise(in.corner * 2.1 + in.life.y * 57.0) - 0.5;
    let out = length(in.corner) + lumps * 0.45;
    let edge = fwidth(out);
    let cover = above(-0.8, -out, edge);
    let facing = normalize(view.world_position - in.center);
    let side = normalize(cross(vec3<f32>(0.0, 1.0, 0.0), facing));
    let up = cross(facing, side);
    let round = sqrt(max(1.0 - dot(in.corner, in.corner), 0.0));
    let normal = normalize(side * in.corner.x + up * in.corner.y + facing * round);
    let light = sun(vec3<f32>(0.0, 1.0, 0.0), in.center, in.clip.xy, 0.0);
    let v = dot(normal, light.direction) + lumps * 0.5;
    let snow = style.snow.rgb;
    let sunny = above(0.05, v, fwidth(v)) * light.shadow * clouded(style);
    let color = mix(shaded(style, snow, style.snow_shadow.rgb), snow * light.tint, sunny);
    return vec4<f32>(apply_haze(style, color, in.center), cover * mix(0.95, 0.6, in.life.x));
}
