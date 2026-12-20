// Laid over the meshes which do not use the shaders of the terrain.

import bevy_pbr::render::forward_io::VertexOutput;
import package::shaders::common::sun;
import package::shaders::inspect::{MESH, WIREFRAME, inspected};
@if(TRIANGLES)
import package::shaders::inspect::{edge_at, with_triangles};

@if(TRIANGLES)
enable primitive_index;

struct Inspect {
    mode: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> inspect: Inspect;

@fragment
fn fragment(
    in: VertexOutput,
    @if(TRIANGLES) @builtin(barycentric) inside: vec3<f32>,
    @if(TRIANGLES) @builtin(primitive_index) rank: u32,
) -> @location(0) vec4<f32> {
    let normal = normalize(in.world_normal);
    let light = sun(normal, in.world_position.xyz, in.position.xy, 0.05);
    var color = inspected(inspect.mode.x, vec3<f32>(1.0), normal, light, 0.0, MESH);
    @if(TRIANGLES) {
        let edge = edge_at(inside);
        if (inspect.mode.x < WIREFRAME + 0.5 && edge < 0.4) {
            discard;
        }
        color = with_triangles(inspect.mode.x, color, edge, rank, 0.0);
    }
    return vec4<f32>(color, 1.0);
}
