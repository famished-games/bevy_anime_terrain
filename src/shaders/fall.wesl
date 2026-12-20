// Rain and snow around the camera. See weather.rs.

import bevy_pbr::render::forward_io::Vertex;
import bevy_pbr::render::mesh_view_bindings::{globals, view};
import bevy_pbr::render::view_transformations::position_world_to_clip;
import package::shaders::common::{Style, air, hash, lightning_at};

// Mirrors `Fall::uniform` in weather.rs.
struct Fall {
    // 0 for rain, 1 for snow; how much; width then height of the box, in metres
    kind: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> style: Style;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var<uniform> fall: Fall;

struct Varyings {
    @builtin(position) clip: vec4<f32>,
    @location(0) corner: vec2<f32>,
    @location(1) fade: f32,
    @location(2) way: vec3<f32>,
}

@vertex
fn vertex(in: Vertex) -> Varyings {
    let corner = in.position.xy;
    let n = in.position.z;
    var out: Varyings;
    out.corner = corner;
    let snow = fall.kind.x > 0.5;
    let box = vec3<f32>(fall.kind.z, fall.kind.w, fall.kind.z);
    let r = vec3<f32>(hash(vec2<f32>(n, 0.13)), hash(vec2<f32>(n, 2.71)), hash(vec2<f32>(n, 5.37)));
    let t = globals.time;
    let gusts = 1.0 + style.weather.w;
    let wind = vec3<f32>(style.wind.x, 0.0, style.wind.y) * style.wind.z * select(5.0, 2.2, snow) * gusts;
    let speed = select(10.0, 1.1, snow) * mix(0.8, 1.2, r.x);
    let velocity = wind - vec3<f32>(0.0, speed, 0.0);
    var p = r * box + velocity * t;
    if (snow) {
        // Flakes waver as they fall.
        p += vec3<f32>(sin(t * 0.9 + n), 0.0, cos(t * 0.7 + n * 1.3)) * 0.35;
    }
    // In a box around the camera, which they cross again and again.
    let eye = view.world_position;
    p = eye + (fract((p - eye) / box) - 0.5) * box;
    let to_eye = eye - p;
    let distance = length(to_eye);
    let facing = to_eye / max(distance, 1e-3);
    var world = p;
    if (hash(vec2<f32>(n, 1.7)) < fall.kind.y) {
        if (snow) {
            let side = normalize(cross(facing, vec3<f32>(0.0, 1.0, 0.0)));
            let up = cross(side, facing);
            let size = mix(0.012, 0.028, r.y) + distance * 0.0011;
            world += (side * corner.x + up * corner.y) * size;
        } else {
            let along = normalize(velocity);
            let side = normalize(cross(along, facing));
            // Never thinner than about a pixel.
            let width = max(0.006, distance * 0.0011);
            world += along * corner.y * mix(0.35, 0.55, r.z) + side * corner.x * width;
        }
    }
    out.clip = position_world_to_clip(world);
    let flat = length((p - eye).xz) / (box.x * 0.5);
    out.fade = smoothstep(0.8, 2.5, distance) * (1.0 - smoothstep(0.6, 1.0, flat))
        * (1.0 - smoothstep(0.35, 0.5, abs(p.y - eye.y) / box.y));
    out.way = -facing;
    return out;
}

@fragment
fn fragment(in: Varyings) -> @location(0) vec4<f32> {
    let snow = fall.kind.x > 0.5;
    var cover: f32;
    var color: vec3<f32>;
    let sky = air(style, normalize(in.way));
    if (snow) {
        cover = smoothstep(1.0, 0.55, length(in.corner)) * 0.95;
        color = mix(sky, vec3<f32>(1.0), 0.8);
    } else {
        // Thin at both ends.
        cover = (1.0 - abs(in.corner.x)) * smoothstep(1.0, 0.2, abs(in.corner.y)) * 0.42;
        color = mix(sky, vec3<f32>(0.92, 0.95, 1.0), 0.45);
    }
    // As dark as the night around it.
    color *= mix(vec3<f32>(1.0), vec3<f32>(0.3, 0.36, 0.5), style.weather.x);
    color += vec3<f32>(0.5, 0.55, 0.7) * lightning_at(style).y * 0.5;
    return vec4<f32>(color, cover * in.fade);
}
