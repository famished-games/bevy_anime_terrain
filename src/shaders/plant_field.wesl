// What cull.wesl and plant.wesl know about a layer of plants.

import package::shaders::common::Style;

// Mirrors `LayerUniform` in material.rs.
struct Layer {
    tints: array<vec4<f32>, 3>,
    center: vec4<f32>,
    // height, width, full-density distance, minimum density
    shape: vec4<f32>,
    // plants per chunk, wind response, relief shading, faceted shading: 2 for the boulders,
    // painted as the cliffs
    misc: vec4<f32>,
    // grows on grass, grows on bare ground, radius and height of the mesh
    habitat: vec4<f32>,
    // grows on rock, on snow, on sand, then 1 if it casts shadows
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
    // Plants in an instance of each mesh, then 1 if the far one is a picture.
    bunches: vec4<u32>,
    // 1 if the leaves of the far picture are painted as those of a tree.
    bunches2: vec4<u32>,
    // Largest coordinate in each mesh.
    scales: vec4<f32>,
    // Where the middle and far meshes start, and by how much each plant changes early or
    // late.
    fades: vec4<f32>,
    // World to clip, only for the shadow maps.
    clip: mat4x4<f32>,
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

// What a vertex is, from the last byte of its look. See `PlantVertex` in plants.rs: up
// to MASKS, the petal mask.
const MASKS: f32 = 200.0;
const OWN: u32 = 255u;
const CARD: u32 = 230u;
// Above, the smooth wood.
const SMOOTH_LEAF: u32 = 210u;
// Plants whose mesh is taller, in metres, are trees.
const TREE: f32 = 2.5;

// From the root of the plant, without wind.
fn placed(plant: Plant, local: vec3<f32>) -> vec3<f32> {
    let s = sin(plant.yaw);
    let c = cos(plant.yaw);
    return vec3<f32>(
        (local.x * c - local.z * s) * plant.width,
        local.y * plant.height,
        (local.x * s + local.z * c) * plant.width,
    );
}

fn swayed(field: Field, plant: Plant, still: vec3<f32>, height: f32, wave: f32, time: f32) -> vec3<f32> {
    // Each plant at its own pace: in step, they would draw stripes.
    let phase = plant.luck * 6.283 + dot(plant.position.xz, vec2<f32>(1.7, 1.1));
    let pace = 4.6 + 2.8 * fract(plant.luck * 13.7);
    let flutter = sin(time * pace + phase) * field.style.wind_detail.y * (0.6 + 0.8 * wave);
    let aside = sin(time * pace * 0.43 + phase * 1.7) * field.style.wind_detail.y * (0.4 + wave);
    // Trees are modelled at their real size, the others about one metre tall.
    let tall = max(field.layer.habitat.w, 1.0);
    let up = height / tall;
    // Gusts lay the grass down, and only shake the trees.
    let gusts = field.style.cover.z * select(2.6, 0.4, field.layer.habitat.w > TREE);
    let push = wave * field.style.wind.z * (1.0 + gusts * smoothstep(0.55, 1.0, wave));
    let bend = (push + flutter) * field.layer.misc.y * up * up;
    var offset = still;
    let wind = field.style.wind.xy;
    let lean = (wind * bend + vec2<f32>(-wind.y, wind.x) * aside * field.layer.misc.y * up * up)
        * plant.height * tall;
    offset.x += lean.x;
    offset.z += lean.y;
    if (field.layer.habitat.w > TREE) {
        // None stands quite straight.
        let turn = plant.luck * 91.0;
        offset += vec3<f32>(cos(turn), 0.0, sin(turn)) * still.y * 0.07 * fract(plant.luck * 17.3);
    }
    offset.y *= max(1.0 - 0.35 * bend * bend, 0.2);
    return offset;
}

// The corner of a bunch of leaves, -1 to 1, rocked by the wind.
fn card_side(corner: u32, time: f32, wave: f32) -> vec2<f32> {
    let side = vec2<f32>(f32(corner & 1u), f32((corner >> 1u) & 1u)) * 2.0 - 1.0;
    let turn = sin(time * 1.9) * (0.03 + 0.09 * wave);
    return vec2<f32>(side.x * cos(turn) - side.y * sin(turn), side.x * sin(turn) + side.y * cos(turn));
}

// In the painting of the leaves: four bunches a row, broad leaves then needles.
fn card_uv(corner: u32) -> vec2<f32> {
    let cell = vec2<f32>(f32((corner >> 2u) & 3u), f32(corner >> 4u));
    let inside = vec2<f32>(f32(corner & 1u), 1.0 - f32((corner >> 1u) & 1u));
    return (cell + mix(vec2<f32>(0.01), vec2<f32>(0.99), inside)) / vec2<f32>(4.0, 2.0);
}
