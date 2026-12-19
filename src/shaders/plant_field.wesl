// What cull.wesl and plant.wesl know about a layer of plants.

import package::shaders::common::Style;

// Mirrors `LayerUniform` in material.rs.
struct Layer {
    tints: array<vec4<f32>, 3>,
    center: vec4<f32>,
    // height, width, full-density distance, minimum density
    shape: vec4<f32>,
    // plants per chunk, wind response, relief shading, faceted shading
    misc: vec4<f32>,
    // grows on grass, grows on bare ground, radius and height of the mesh
    habitat: vec4<f32>,
    // grows on rock, on snow, on sand
    surfaces: vec4<f32>,
    // jitter in metres, size variation, maximum distance, rows of chunks
    scatter: vec4<f32>,
    // columns of chunks, seed, cells of the height grid (zw)
    grid: vec4<u32>,
    // time in seconds
    clock: vec4<f32>,
}

// Mirrors `FieldUniform` in cull.rs.
struct Field {
    style: Style,
    layer: Layer,
    world_from_local: mat4x4<f32>,
    // The sides of the view, in local space.
    planes: array<vec4<f32>, 5>,
    // Camera in local space, and whether hills hide plants from it.
    eye: vec4<f32>,
    // First survivor of each mesh, number of jobs.
    starts: vec4<u32>,
    // Plants in an instance of each mesh.
    bunches: vec4<u32>,
}

// A plant to draw.
struct Plant {
    // root, in world space
    position: vec3<f32>,
    luck: f32,
    width: f32,
    height: f32,
    yaw: f32,
    // colour variation, normal xz, wind wave
    look: u32,
}
