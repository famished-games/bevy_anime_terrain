//! What the main world knows about the plants: their meshes, and the grid of chunks
//! they are spread over. See `cull.rs` for how they get drawn.

use std::sync::Arc;

use bevy::{
    mesh::{PrimitiveTopology, VertexAttributeValues},
    platform::collections::HashMap,
    prelude::*,
};

use crate::{
    material::{LayerUniform, StyleUniform},
    BuiltinPlants, PlantMesh, ScatterLayer,
};

/// Number of versions of a mesh: near, middle, far.
pub(crate) const LEVELS: usize = 3;
/// Rough number of vertices in an instance.
const BUNCH_VERTICES: u32 = 1024;
/// Where the middle and far meshes start, relative to `full_density_distance`.
const MIDDLE: f32 = 0.75;
const FAR: f32 = 2.0;
const FAR_AFTER_MIDDLE: f32 = 2.5;

/// One layer of a terrain, as a child of its entity.
#[derive(Component, Clone)]
#[require(Transform, Visibility)]
pub(crate) struct PlantLayer {
    pub style: StyleUniform,
    pub uniform: LayerUniform,
    pub map: Handle<Image>,
    pub heights: Handle<Image>,
    pub cover: Handle<Image>,
    pub haze_end: f32,
    pub shared: Arc<LayerData>,
}

/// The part of a layer that never changes.
pub(crate) struct LayerData {
    pub size: Vec2,
    pub grid: Arc<PlantGrid>,
    /// False for the chunks outside of every patch of this plant.
    pub inhabited: Option<Vec<bool>>,
    /// Plants in a chunk next to the camera.
    pub count: u32,
    pub meshes: LayerMeshes,
    /// Room around the ground of a chunk for its plants: sideways, and upwards.
    pub margin: Vec2,
    pub max_distance: f32,
    pub full_density_distance: f32,
    pub min_density: f32,
}

/// Some plants of a chunk to consider. Mirrors `Job` in cull.wesl.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Job {
    pub chunk: u32,
    pub first: u32,
    pub count: u32,
    pub level: u32,
}

/// Plants handled by one job: the size of a workgroup in cull.wesl.
pub(crate) const JOB: u32 = 64;

impl LayerData {
    /// Lists the plants that may be seen from `eye`, nearest first, and the most that
    /// can be drawn with each mesh. Everything is in the local space of the terrain.
    pub(crate) fn plan(
        &self,
        eye: Vec3,
        planes: &[Vec4],
        range: f32,
        jobs: &mut Vec<Job>,
    ) -> [u32; LEVELS] {
        let grid = &self.grid;
        let side = self.size / grid.count.as_vec2();
        let cell = |p: Vec2| ((p + self.size * 0.5) / side).floor();
        let from = cell(eye.xz() - range).max(Vec2::ZERO);
        let to = cell(eye.xz() + range).min(grid.count.as_vec2() - 1.0);
        let mut capacity = [0; LEVELS];
        if from.cmpgt(to).any() {
            return capacity;
        }

        let mut chunks = Vec::new();
        let margin = Vec3::new(self.margin.x, 0.0, self.margin.x);
        for z in from.y as u32..=to.y as u32 {
            for x in from.x as u32..=to.x as u32 {
                let index = z * grid.count.x + x;
                if self.inhabited.as_ref().is_some_and(|i| !i[index as usize]) {
                    continue;
                }
                let (low, high) = grid.bounds(UVec2::new(x, z), self.size);
                let distance = distance_to_box(&[eye], low, high);
                let (low, high) = (low - margin, high + margin + Vec3::Y * self.margin.y);
                if distance <= range && planes.iter().all(|plane| reaches(*plane, low, high)) {
                    chunks.push((distance, index));
                }
            }
        }
        // Nearest first: they hide the others, which then cost no pixels.
        chunks.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (distance, chunk) in chunks {
            let level = self.meshes.level(distance / self.full_density_distance);
            let needed =
                needed_density(distance, self.full_density_distance, self.min_density);
            let count = ((self.count as f32 * needed).ceil() as u32).min(self.count);
            capacity[level] += count;
            for first in (0..count).step_by(JOB as usize) {
                let count = (count - first).min(JOB);
                jobs.push(Job { chunk, first, count, level: level as u32 });
            }
        }
        capacity
    }
}

/// Whether a box is at least partly on the positive side of a plane.
fn reaches(plane: Vec4, low: Vec3, high: Vec3) -> bool {
    let n = plane.truncate();
    n.dot(Vec3::select(n.cmpgt(Vec3::ZERO), high, low)) + plane.w >= 0.0
}

/// Part of the plants the compute shader still draws at a distance. Keep in sync with
/// cull.wesl.
fn needed_density(distance: f32, full_density_distance: f32, min_density: f32) -> f32 {
    let density = (full_density_distance / distance.max(0.01)).powf(1.5);
    (density.clamp(min_density, 1.0) * 1.1).min(1.0)
}

/// The grid of chunks, common to all layers.
#[derive(Clone, Debug)]
pub(crate) struct PlantGrid {
    pub count: UVec2,
    /// Lowest and highest ground of each chunk.
    pub heights: Vec<Vec2>,
}

impl PlantGrid {
    fn bounds(&self, chunk: UVec2, size: Vec2) -> (Vec3, Vec3) {
        let heights = self.heights[(chunk.y * self.count.x + chunk.x) as usize];
        let side = size / self.count.as_vec2();
        let low = chunk.as_vec2() * side - size * 0.5;
        (Vec3::new(low.x, heights.x, low.y), Vec3::new(low.x + side.x, heights.y, low.y + side.y))
    }
}

pub(crate) type Cameras<'w, 's> =
    Query<'w, 's, (&'static Camera, &'static GlobalTransform), With<Camera3d>>;

/// Active cameras, in the local space of `terrain`.
pub(crate) fn local_cameras(cameras: &Cameras, terrain: &GlobalTransform) -> Vec<Vec3> {
    let to_local = terrain.affine().inverse();
    let active = cameras.iter().filter(|(camera, _)| camera.is_active);
    active.map(|(_, at)| to_local.transform_point3(at.translation())).collect()
}

/// From the nearest of `points` to a box.
pub(crate) fn distance_to_box(points: &[Vec3], low: Vec3, high: Vec3) -> f32 {
    points.iter().map(|p| p.distance(p.clamp(low, high))).fold(f32::INFINITY, f32::min)
}

/// What is kept of a plant mesh.
pub(crate) struct PlantShape {
    /// Position, and UV.x: the petal mask.
    vertices: Vec<[f32; 4]>,
    indices: Vec<u32>,
    pub height: f32,
    pub radius: f32,
}

impl PlantShape {
    pub(crate) fn read(mesh: &Mesh) -> Result<Self, &'static str> {
        if mesh.primitive_topology() != PrimitiveTopology::TriangleList {
            return Err("the plant mesh must be a triangle list");
        }
        let Ok(VertexAttributeValues::Float32x3(positions)) =
            mesh.try_attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            return Err("the plant mesh has no readable positions (is it RENDER_WORLD only?)");
        };
        let petals: Vec<f32> = match mesh.try_attribute(Mesh::ATTRIBUTE_UV_0) {
            Ok(VertexAttributeValues::Float32x2(uvs)) => uvs.iter().map(|uv| uv[0]).collect(),
            _ => vec![0.0; positions.len()],
        };
        let indices: Vec<u32> = match mesh.indices() {
            Some(indices) => indices.iter().map(|i| i as u32).collect(),
            None => (0..positions.len() as u32).collect(),
        };

        // The shader needs no normals: merge the vertices that only differ by them.
        let mut merged = Self {
            height: positions.iter().map(|p| p[1]).fold(0.0, f32::max),
            radius: positions.iter().map(|p| p[0].hypot(p[2])).fold(0.0, f32::max),
            vertices: Vec::new(),
            indices: Vec::new(),
        };
        let mut known = HashMap::new();
        for i in indices {
            let [x, y, z] = positions[i as usize];
            let vertex = [x, y, z, petals[i as usize]];
            let index = *known.entry(vertex.map(f32::to_bits)).or_insert_with(|| {
                merged.vertices.push(vertex);
                merged.vertices.len() as u32 - 1
            });
            merged.indices.push(index);
        }
        Ok(merged)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct PlantVertex {
    /// Position, and UV.x: the petal mask.
    local: [f32; 4],
    /// Rank of the plant in its bunch, and level of the mesh.
    info: [u32; 2],
}

/// Where a mesh is in the buffers of its layer.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct MeshRange {
    pub first_index: u32,
    pub index_count: u32,
    pub base_vertex: u32,
    /// Number of plants in the mesh.
    pub bunch: u32,
}

/// All versions of a plant, one after the other.
pub(crate) struct LayerMeshes {
    pub vertices: Vec<PlantVertex>,
    pub indices: Vec<u32>,
    pub ranges: [Option<MeshRange>; LEVELS],
}

impl LayerMeshes {
    pub(crate) fn new(shapes: [Option<&PlantShape>; LEVELS]) -> Self {
        let mut all = Self { vertices: vec![], indices: vec![], ranges: [None; LEVELS] };
        for (level, (range, shape)) in all.ranges.iter_mut().zip(shapes).enumerate() {
            let Some(shape) = shape else { continue };
            // Graphics cards are slow at drawing many tiny instances: make bunches.
            let vertices = shape.vertices.len() as u32;
            let bunch = (BUNCH_VERTICES / vertices.max(1)).clamp(1, 64);
            *range = Some(MeshRange {
                first_index: all.indices.len() as u32,
                index_count: shape.indices.len() as u32 * bunch,
                base_vertex: all.vertices.len() as u32,
                bunch,
            });
            for rank in 0..bunch {
                let info = [rank, level as u32];
                all.vertices.extend(shape.vertices.iter().map(|&local| PlantVertex { local, info }));
                all.indices.extend(shape.indices.iter().map(|i| i + rank * vertices));
            }
        }
        all
    }

    /// The mesh for a distance, in units of `full_density_distance`.
    fn level(&self, distance: f32) -> usize {
        let [_, middle, far] = self.ranges;
        let far_from = if middle.is_some() { FAR_AFTER_MIDDLE } else { FAR };
        if far.is_some() && distance > far_from {
            2
        } else if middle.is_some() && distance > MIDDLE {
            1
        } else {
            0
        }
    }
}

impl ScatterLayer {
    pub(crate) fn meshes(&self) -> [Option<&PlantMesh>; LEVELS] {
        [Some(&self.mesh), self.middle_mesh.as_ref(), self.far_mesh.as_ref()]
    }
}

impl BuiltinPlants {
    pub(crate) fn resolve<'a>(&'a self, mesh: &'a PlantMesh) -> &'a Handle<Mesh> {
        match mesh {
            PlantMesh::Grass => &self.grass,
            PlantMesh::GrassFar => &self.grass_far,
            PlantMesh::Flower => &self.flower,
            PlantMesh::Poppy => &self.poppy,
            PlantMesh::PoppyMiddle => &self.poppy_middle,
            PlantMesh::PoppyFar => &self.poppy_far,
            PlantMesh::DeadTree => &self.dead_tree,
            PlantMesh::BarbedWire => &self.barbed_wire,
            PlantMesh::BarbedWireFar => &self.barbed_wire_far,
            PlantMesh::Custom(handle) => handle,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn triangle() -> PlantShape {
        PlantShape { vertices: vec![[0.0; 4]; 3], indices: vec![0, 1, 2], height: 1.0, radius: 1.0 }
    }

    /// 400 m by 400 m, flat, 100 plants per chunk of 10 m.
    fn layer() -> LayerData {
        let shape = triangle();
        LayerData {
            size: Vec2::splat(400.0),
            grid: Arc::new(PlantGrid {
                count: UVec2::splat(40),
                heights: vec![Vec2::ZERO; 1600],
            }),
            inhabited: None,
            count: 100,
            meshes: LayerMeshes::new([Some(&shape), Some(&shape), Some(&shape)]),
            margin: Vec2::ONE,
            max_distance: 300.0,
            full_density_distance: 20.0,
            min_density: 0.1,
        }
    }

    #[test]
    fn chunk_bounds_tile_the_terrain() {
        let grid = PlantGrid { count: UVec2::new(4, 2), heights: vec![Vec2::new(-1.0, 3.0); 8] };
        let size = Vec2::new(40.0, 10.0);
        assert_eq!(grid.bounds(UVec2::ZERO, size).0, Vec3::new(-20.0, -1.0, -5.0));
        assert_eq!(grid.bounds(UVec2::new(3, 1), size).1, Vec3::new(20.0, 3.0, 5.0));
    }

    #[test]
    fn meshes_share_one_buffer() {
        let shape = triangle();
        let meshes = LayerMeshes::new([Some(&shape), None, Some(&shape)]);
        assert_eq!(
            meshes.ranges[2],
            Some(MeshRange { first_index: 192, index_count: 192, base_vertex: 192, bunch: 64 })
        );
        assert_eq!([1.0, 1.9, 2.1].map(|d| meshes.level(d)), [0, 0, 2]);
        assert_eq!([0.5, 1.0, 2.1, 2.6].map(|d| layer().meshes.level(d)), [0, 1, 1, 2]);
    }

    #[test]
    fn plan_keeps_what_is_near_and_in_view() {
        let layer = layer();
        let eye = Vec3::new(5.0, 2.0, 5.0);
        let mut everything = Vec::new();
        let capacity = layer.plan(eye, &[], 100.0, &mut everything);
        let mut planned = [0; LEVELS];
        for job in &everything {
            assert!((1..=JOB).contains(&job.count) && job.first + job.count <= layer.count);
            planned[job.level as usize] += job.count;
        }
        assert_eq!(planned, capacity);
        // The chunk around the eye comes first, and in full.
        assert_eq!(everything[0].chunk, 20 * 40 + 20);
        assert_eq!(everything[1].count, layer.count - JOB);

        // Looking towards +X only.
        let mut ahead = Vec::new();
        layer.plan(eye, &[Vec4::new(1.0, 0.0, 0.0, -5.0)], 100.0, &mut ahead);
        assert!(ahead.len() < everything.len() * 2 / 3);
        assert!(ahead.iter().all(|job| job.chunk % 40 >= 19));

        // Away from the terrain.
        assert_eq!(layer.plan(Vec3::X * 900.0, &[], 100.0, &mut Vec::new()), [0; LEVELS]);
    }
}
