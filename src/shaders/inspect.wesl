// What the shaders show instead of the picture. See inspect.rs.

import package::shaders::common::{Light, hash};

// Values of `TerrainView`.
const WIREFRAME: f32 = 1.0;
const TRIANGLES_VIEW: f32 = 2.0;
const NORMALS: f32 = 3.0;
const LEVELS: f32 = 4.0;
const LIGHT: f32 = 5.0;

// Parts of the shaders.
const GROUND: u32 = 0u;
const ROAD: u32 = 1u;
const GRASS: u32 = 2u;
const LEAVES: u32 = 3u;
const SOLID: u32 = 4u;
const PICTURES: u32 = 5u;
const MESH: u32 = 6u;

fn linear_of(color: vec3<f32>) -> vec3<f32> {
    return pow(color, vec3<f32>(2.2));
}

fn part_color(part: u32) -> vec3<f32> {
    switch part {
        case 0u: { return vec3<f32>(0.72, 0.55, 0.36); }
        case 1u: { return vec3<f32>(0.45, 0.50, 0.62); }
        case 2u: { return vec3<f32>(0.55, 0.85, 0.30); }
        case 3u: { return vec3<f32>(0.10, 0.60, 0.45); }
        case 4u: { return vec3<f32>(0.70, 0.30, 0.25); }
        case 5u: { return vec3<f32>(0.75, 0.40, 0.90); }
        default: { return vec3<f32>(0.98, 0.72, 0.20); }
    }
}

fn level_color(level: f32) -> vec3<f32> {
    switch u32(round(level)) {
        case 0u: { return vec3<f32>(0.30, 0.80, 0.35); }
        case 1u: { return vec3<f32>(0.95, 0.85, 0.25); }
        case 2u: { return vec3<f32>(0.95, 0.50, 0.20); }
        case 3u: { return vec3<f32>(0.88, 0.25, 0.30); }
        case 4u: { return vec3<f32>(0.78, 0.28, 0.72); }
        default: { return vec3<f32>(0.42, 0.34, 0.85); }
    }
}

// `shown` is the usual colour.
fn inspected(mode: f32, shown: vec3<f32>, normal: vec3<f32>, light: Light, level: f32, part: u32) -> vec3<f32> {
    if (mode < NORMALS - 0.5) {
        return shown;
    }
    if (mode < NORMALS + 0.5) {
        return linear_of(clamp(normal * 0.5 + 0.5, vec3<f32>(0.0), vec3<f32>(1.0)));
    }
    let facing = dot(normal, light.direction);
    if (abs(mode - LIGHT) < 0.5) {
        return mix(vec3<f32>(0.07, 0.08, 0.12), vec3<f32>(0.8), smoothstep(-0.1, 0.9, facing) * light.shadow);
    }
    // Some relief, to tell things apart.
    let relief = 0.6 + 0.4 * smoothstep(-0.4, 0.8, facing);
    if (mode < LEVELS + 0.5) {
        return linear_of(level_color(level) * relief);
    }
    return linear_of(part_color(part) * relief);
}

// How much of an edge there is, from where one is in the triangle. Derivatives: to call
// outside of any branch.
fn edge_at(inside: vec3<f32>) -> f32 {
    let size = max(fwidth(inside), vec3<f32>(1e-6));
    let near = smoothstep(vec3<f32>(0.4), vec3<f32>(1.4), inside / size);
    let edge = 1.0 - min(near.x, min(near.y, near.z));
    // Triangles of a few pixels would be nothing but edges.
    return edge * (1.0 - smoothstep(0.2, 0.6, max(size.x, max(size.y, size.z))) * 0.85);
}

fn with_triangles(mode: f32, shown: vec3<f32>, edge: f32, rank: u32, seed: f32) -> vec3<f32> {
    if (mode < WIREFRAME + 0.5) {
        return mix(shown, vec3<f32>(0.95), edge * 0.85);
    }
    let p = vec2<f32>(f32(rank % 4096u) + seed * 91.7, f32(rank / 4096u) + seed * 37.3);
    let own = vec3<f32>(hash(p), hash(p + 17.3), hash(p + 41.9));
    return mix(linear_of(own * 0.8 + 0.15), vec3<f32>(0.01), edge * 0.8);
}
