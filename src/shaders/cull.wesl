// Places the plants of a chunk, and keeps those the camera can see.

import package::shaders::common::{meadow, value_noise, wind_wave};
import package::shaders::plant_field::{Field, Plant, TREE};

// Mirrors `Job` in plants.rs.
struct Job {
    chunk: u32,
    first: u32,
    count: u32,
    // Nearest mesh its plants may use, then 256 times the farthest.
    levels: u32,
}

@group(0) @binding(0) var<uniform> field: Field;
@group(0) @binding(1) var map_texture: texture_2d<f32>;
@group(0) @binding(2) var map_sampler: sampler;
@group(0) @binding(3) var surface_texture: texture_2d<f32>;
@group(0) @binding(4) var height_texture: texture_2d<f32>;
@group(0) @binding(5) var cover_texture: texture_2d<f32>;
@group(0) @binding(6) var<storage, read> jobs: array<Job>;
// Three indirect draws of five words, then the number of survivors for each. The
// second word of a draw is its number of instances: here, of bunches of plants.
@group(0) @binding(7) var<storage, read_write> draws: array<atomic<u32>>;
@group(0) @binding(8) var<storage, read_write> survivors: array<Plant>;

// Same as in noise.rs.
fn hash_cell(x: u32, y: u32, seed: u32) -> u32 {
    var h = (x * 0x9E3779B1u) ^ (y * 0x85EBCA77u) ^ (seed * 0xC2B2AE3Du);
    h = (h ^ (h >> 15u)) * 0x2C1B3C6Du;
    h = (h ^ (h >> 12u)) * 0x297A2D39u;
    return h ^ (h >> 15u);
}

fn random(x: u32, y: u32, seed: u32) -> f32 {
    return f32(hash_cell(x, y, seed) >> 8u) / 16777216.0;
}

// Same as `TerrainData::bed_at`.
fn ground_height(uv: vec2<f32>) -> f32 {
    let cells = field.layer.grid.zw;
    let g = clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0)) * vec2<f32>(cells);
    let c = min(vec2<u32>(g), cells - 1u);
    let f = g - vec2<f32>(c);
    let near = mix(textureLoad(height_texture, c, 0).r,
        textureLoad(height_texture, c + vec2<u32>(1u, 0u), 0).r, f.x);
    let far = mix(textureLoad(height_texture, c + vec2<u32>(0u, 1u), 0).r,
        textureLoad(height_texture, c + vec2<u32>(1u, 1u), 0).r, f.x);
    return mix(near, far, f.y);
}

// Whether the ground rises above the line from the camera to the top of a plant. Can
// miss a thin ridge, which only costs a useless plant.
fn behind_a_hill(top: vec3<f32>) -> bool {
    let eye = field.eye.xyz;
    let length = distance(eye, top);
    let steps = clamp(u32(length / 6.0), 4u, 24u);
    for (var i = 1u; i < steps; i++) {
        let t = f32(i) / f32(steps);
        let p = mix(eye, top, t);
        let uv = p.xz / field.style.extent.xy + 0.5;
        if (any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0))) {
            continue;
        }
        // Far tiles are drawn with fewer quads, which can be lower than the real ground.
        if (ground_height(uv) > p.y + 0.15 + t * length * 0.004) {
            return true;
        }
    }
    return false;
}

@compute @workgroup_size(64)
fn cull(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(local_invocation_index) rank_in_job: u32,
) {
    let job_index = group.y * 256u + group.x;
    if (job_index >= field.starts.w) {
        return;
    }
    let job = jobs[job_index];
    if (rank_in_job >= job.count) {
        return;
    }
    let layer = field.layer;
    let extent = field.style.extent.xy;
    let index = job.first + rank_in_job;
    let chunk = vec2<u32>(job.chunk % layer.grid.x, job.chunk / layer.grid.x);
    let seed = hash_cell(chunk.x, chunk.y, layer.grid.y);

    // R2 sequence, in fixed point: any prefix covers the chunk evenly, so thinning out
    // is simply taking a shorter prefix.
    let start = vec2<u32>(hash_cell(0xFFFFFFFFu, 0u, seed), hash_cell(0xFFFFFFFFu, 1u, seed));
    let even = vec2<f32>(start + vec2<u32>(3242174889u, 2447445414u) * (index + 1u)) / 4294967296.0;
    let chunks = vec2<f32>(f32(layer.grid.x), layer.scatter.w);
    let chunk_size = extent / chunks;
    let jitter = (vec2<f32>(random(index, 0u, seed), random(index, 1u, seed)) - 0.5) * layer.scatter.x;
    let inside = clamp(even * chunk_size + jitter, vec2<f32>(0.0), chunk_size);
    let uv = (vec2<f32>(chunk) + inside / chunk_size) / chunks;

    let ground = ground_height(uv);
    if (ground <= field.style.wet.y) {
        return;
    }
    let local = vec3<f32>((uv.x - 0.5) * extent.x, ground, (uv.y - 0.5) * extent.y);

    // Thin out with distance: plants shrink one after the other, and the remaining
    // ones widen. Keep in sync with `needed_density` in plants.rs.
    let d = distance(local, field.eye.xyz);
    let density = clamp(pow(layer.shape.z / max(d, 0.01), 1.5), layer.shape.w, 1.0);
    let rank = (f32(index) + 0.5) / layer.misc.x;
    // Sink into the ground at the end of the range, instead of popping.
    let end = 1.0 - smoothstep(0.85, 1.0, d / layer.scatter.z);
    let kept = clamp((density * 1.1 - rank) * 10.0, 0.0, 1.0) * end;
    if (kept <= 0.0) {
        return;
    }

    let cover = textureSampleLevel(cover_texture, map_sampler, uv, 0.0).r;
    let map = textureSampleLevel(map_texture, map_sampler, uv, 0.0);
    // Only roads are that bare: see `TerrainData::bake`.
    if (map.r < 0.004) {
        return;
    }
    let soil = mix(layer.habitat.y, layer.habitat.x, smoothstep(0.2, 0.8, map.r));
    let others = smoothstep(vec3<f32>(0.25), vec3<f32>(0.6),
        textureSampleLevel(surface_texture, map_sampler, uv, 0.0).rgb);
    // Grass painted over the rest grows there all the same.
    let bare = clamp(others.r + others.g + others.b, 0.0, 1.0);
    let home = soil * (1.0 - bare) + min(dot(others, layer.surfaces.xyz), bare);
    if (cover < 0.3 || home <= 0.0) {
        return;
    }
    var size = cover * (1.0 + (random(index, 2u, seed) * 2.0 - 1.0) * layer.scatter.y);
    var slim = 1.0;
    if (layer.habitat.w > TREE) {
        // Old and young parts of a forest, slender and broad trees.
        size *= mix(0.72, 1.22, smoothstep(0.2, 0.8, value_noise(local.xz / 42.0 + 8.0)));
        slim = mix(0.82, 1.16, random(index, 5u, seed));
    }
    let grown = home * size * kept;
    let width = layer.shape.y * grown * slim * min(inverseSqrt(density), 2.5);
    let height = layer.shape.x * grown;

    // The wind can lay a plant flat, hence its height on all sides.
    let tall = height * layer.habitat.w;
    let reach = width * layer.habitat.z + tall;
    let middle = vec4<f32>(local + vec3<f32>(0.0, tall * 0.5, 0.0), 1.0);
    for (var i = 0u; i < 5u; i++) {
        if (dot(field.planes[i], middle) < -reach) {
            return;
        }
    }
    if (field.eye.w > 0.5 && behind_a_hill(local + vec3<f32>(0.0, tall, 0.0))) {
        return;
    }

    var plant: Plant;
    plant.position = (field.world_from_local * vec4<f32>(local, 1.0)).xyz;
    plant.luck = random(index, 4u, seed);
    plant.width = width;
    plant.height = height;
    plant.yaw = random(index, 3u, seed) * 6.2831853;
    let wave = wind_wave(field.style, plant.position.xz, layer.clock.x, d);
    let green = meadow(map.g, plant.position.xz, d);
    plant.look = pack4x8unorm(vec4<f32>(green, map.ba, wave));

    // Each plant changes mesh at its own distance, so that they do not all change at
    // once along a line.
    let nearest = job.levels & 255u;
    let last = job.levels >> 8u;
    var level = nearest;
    if (last > nearest) {
        let early = 1.0 + field.fades.z * (random(index, 6u, seed) * 2.0 - 1.0);
        var own = 0u;
        if (d > field.fades.x * early) {
            own = 1u;
        }
        if (d > field.fades.y * early) {
            own = 2u;
        }
        level = clamp(own, nearest, last);
    }
    let slot = atomicAdd(&draws[15u + level], 1u);
    if (slot % field.bunches[level] == 0u) {
        atomicAdd(&draws[level * 5u + 1u], 1u);
    }
    survivors[field.starts[level] + slot] = plant;
}
