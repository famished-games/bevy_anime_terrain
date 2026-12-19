//! What the main world knows about the plants: their meshes, and the grid of chunks
//! they are spread over. See `cull.rs` for how they get drawn.

use std::sync::Arc;

use bevy::{
    ecs::system::SystemParam,
    gltf::{Gltf, GltfMaterial, GltfMesh, GltfNode},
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
    pub surfaces: Handle<Image>,
    pub heights: Handle<Image>,
    pub cover: Handle<Image>,
    pub haze_end: f32,
    pub grid: Arc<PlantGrid>,
    /// False for the chunks outside of every patch of this plant.
    pub inhabited: Option<Arc<Vec<bool>>>,
    pub shared: Arc<LayerData>,
}

/// The part of a layer that does not depend on the ground.
pub(crate) struct LayerData {
    pub size: Vec2,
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

impl PlantLayer {
    /// Lists the plants that may be seen from `eye`, nearest first, and the most that
    /// can be drawn with each mesh. Everything is in the local space of the terrain.
    pub(crate) fn plan(
        &self,
        eye: Vec3,
        planes: &[Vec4],
        range: f32,
        jobs: &mut Vec<Job>,
    ) -> [u32; LEVELS] {
        let (grid, data) = (&self.grid, &self.shared);
        let side = data.size / grid.count.as_vec2();
        let cell = |p: Vec2| ((p + data.size * 0.5) / side).floor();
        let from = cell(eye.xz() - range).max(Vec2::ZERO);
        let to = cell(eye.xz() + range).min(grid.count.as_vec2() - 1.0);
        let mut capacity = [0; LEVELS];
        if from.cmpgt(to).any() {
            return capacity;
        }

        let mut chunks = Vec::new();
        let margin = Vec3::new(data.margin.x, 0.0, data.margin.x);
        for z in from.y as u32..=to.y as u32 {
            for x in from.x as u32..=to.x as u32 {
                let index = z * grid.count.x + x;
                if self.inhabited.as_ref().is_some_and(|i| !i[index as usize]) {
                    continue;
                }
                let (low, high) = grid.bounds(UVec2::new(x, z), data.size);
                let distance = distance_to_box(&[eye], low, high);
                let (low, high) = (low - margin, high + margin + Vec3::Y * data.margin.y);
                if distance <= range && planes.iter().all(|plane| reaches(*plane, low, high)) {
                    chunks.push((distance, index));
                }
            }
        }
        // Nearest first: they hide the others, which then cost no pixels.
        chunks.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (distance, chunk) in chunks {
            let level = data.meshes.level(distance / data.full_density_distance);
            let needed = needed_density(distance, data.full_density_distance, data.min_density);
            let count = ((data.count as f32 * needed).ceil() as u32).min(data.count);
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

/// How the vertices of a mesh are coloured.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Coloring {
    /// By UV.x: see [`PlantMesh::Custom`].
    Uv,
    /// The same choice for the whole mesh.
    Mask(f32),
    /// A colour of its own, whatever the layer says.
    Own(Color),
}

impl PlantShape {
    pub(crate) fn read(mesh: &Mesh) -> Result<Self, String> {
        Self::join([(mesh, Mat4::IDENTITY, Coloring::Uv)])
    }

    fn join<'a>(
        parts: impl IntoIterator<Item = (&'a Mesh, Mat4, Coloring)>,
    ) -> Result<Self, String> {
        let mut all =
            Self { vertices: Vec::new(), indices: Vec::new(), height: 0.0, radius: 0.0 };
        // The shader needs no normals: merge the vertices that only differ by them.
        let mut known = HashMap::new();
        for (mesh, transform, coloring) in parts {
            if mesh.primitive_topology() != PrimitiveTopology::TriangleList {
                return Err("the plant mesh must be a triangle list".into());
            }
            let Ok(VertexAttributeValues::Float32x3(positions)) =
                mesh.try_attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                return Err(
                    "the plant mesh has no readable positions (is it RENDER_WORLD only?)".into()
                );
            };
            let uvs = match mesh.try_attribute(Mesh::ATTRIBUTE_UV_0) {
                Ok(VertexAttributeValues::Float32x2(uvs)) => Some(uvs),
                _ => None,
            };
            let petal = |i: usize| match coloring {
                Coloring::Uv => uvs.map_or(0.0, |uvs| uvs[i][0].max(0.0)),
                Coloring::Mask(mask) => mask,
                Coloring::Own(color) => packed(color),
            };
            let mut add = |i: usize| {
                let p = transform.transform_point3(Vec3::from_array(positions[i]));
                all.height = all.height.max(p.y);
                all.radius = all.radius.max(p.xz().length());
                let vertex = [p.x, p.y, p.z, petal(i)];
                let index = *known.entry(vertex.map(f32::to_bits)).or_insert_with(|| {
                    all.vertices.push(vertex);
                    all.vertices.len() as u32 - 1
                });
                all.indices.push(index);
            };
            match mesh.indices() {
                Some(indices) => indices.iter().for_each(&mut add),
                None => (0..positions.len()).for_each(&mut add),
            }
        }
        if all.indices.is_empty() {
            return Err("the plant mesh is empty".into());
        }
        Ok(all)
    }
}

/// An sRGB colour as a negative whole number, exact in a float. Unpacked in plant.wesl.
fn packed(color: Color) -> f32 {
    let [r, g, b, _] = color.to_srgba().to_u8_array();
    -(1.0 + (u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)) as f32)
}

/// Near, middle and far meshes of a layer.
pub(crate) type Shapes = [Option<Result<PlantShape, String>>; LEVELS];

/// The files asked for by [`PlantMesh::File`], kept loaded.
#[derive(Resource, Default)]
pub(crate) struct PlantFiles(HashMap<String, Handle<Gltf>>);

/// Finds the meshes of the layers.
#[derive(SystemParam)]
pub(crate) struct PlantLibrary<'w> {
    builtin: Res<'w, BuiltinPlants>,
    files: ResMut<'w, PlantFiles>,
    server: Res<'w, AssetServer>,
    meshes: Res<'w, Assets<Mesh>>,
    gltfs: Res<'w, Assets<Gltf>>,
    nodes: Res<'w, Assets<GltfNode>>,
    gltf_meshes: Res<'w, Assets<GltfMesh>>,
    materials: Res<'w, Assets<GltfMaterial>>,
}

impl PlantLibrary<'_> {
    /// `None` while some of them are loading.
    pub(crate) fn shapes(&mut self, layer: &ScatterLayer) -> Option<Shapes> {
        let meshes = [Some(&layer.mesh), layer.middle_mesh.as_ref(), layer.far_mesh.as_ref()];
        let shapes = meshes.map(|mesh| mesh.map(|mesh| self.shape(mesh)));
        let mut loaded = Shapes::default();
        for (to, shape) in loaded.iter_mut().zip(shapes) {
            if let Some(shape) = shape {
                *to = Some(shape?);
            }
        }
        Some(loaded)
    }

    fn shape(&mut self, mesh: &PlantMesh) -> Option<Result<PlantShape, String>> {
        let handle = match mesh {
            PlantMesh::File(path) => return self.file(path),
            PlantMesh::Custom(handle) => handle,
            builtin => self.builtin.0.get(builtin.builtin_name())?,
        };
        if let Some(mesh) = self.meshes.get(handle) {
            return Some(PlantShape::read(mesh));
        }
        let failed = self.server.get_load_state(handle).is_some_and(|state| state.is_failed());
        failed.then(|| Err("the plant mesh failed to load".into()))
    }

    fn file(&mut self, path: &str) -> Option<Result<PlantShape, String>> {
        if path.is_empty() {
            return Some(Err("no file was chosen for the plant".into()));
        }
        let handle = match self.files.0.get(path) {
            Some(handle) => handle.clone(),
            None => {
                let handle: Handle<Gltf> = self.server.load(path.to_owned());
                self.files.0.insert(path.to_owned(), handle.clone());
                handle
            }
        };
        if self.server.recursive_dependency_load_state(&handle).is_failed() {
            return Some(Err(format!("{path} failed to load")));
        }
        if !self.server.is_loaded_with_dependencies(&handle) {
            return None;
        }
        let gltf = self.gltfs.get(&handle)?;
        let children: Vec<_> = gltf
            .nodes
            .iter()
            .filter_map(|node| self.nodes.get(node))
            .flat_map(|node| node.children.iter().map(Handle::id))
            .collect();
        let roots = gltf.nodes.iter().filter(|node| !children.contains(&node.id()));
        let mut stack: Vec<_> = roots.map(|node| (node, Mat4::IDENTITY)).collect();
        let mut parts = Vec::new();
        while let Some((node, parent)) = stack.pop() {
            let node = self.nodes.get(node)?;
            let transform = parent * node.transform.to_matrix();
            stack.extend(node.children.iter().map(|child| (child, transform)));
            let Some(mesh) = &node.mesh else { continue };
            for primitive in &self.gltf_meshes.get(mesh)?.primitives {
                let coloring = primitive.material.as_ref().map_or(Coloring::Uv, |material| {
                    let names = &gltf.named_materials;
                    let name = names.iter().find(|(_, named)| *named == material);
                    let color = self.materials.get(material).map(|material| material.base_color);
                    coloring(name.map(|(name, _)| &**name), color)
                });
                parts.push((self.meshes.get(&primitive.mesh)?, transform, coloring));
            }
        }
        Some(PlantShape::join(parts).map_err(|reason| format!("{path}: {reason}")))
    }
}

/// Materials called `grass`, `center` or `tint` take the colours of the layer. Blender
/// may add a number to these names.
fn coloring(name: Option<&str>, color: Option<Color>) -> Coloring {
    match name.map(|name| name.split('.').next().unwrap_or(name).to_lowercase()).as_deref() {
        Some("grass") => Coloring::Mask(0.0),
        Some("center") => Coloring::Mask(0.5),
        Some("tint" | "tints") => Coloring::Mask(1.0),
        _ => color.map_or(Coloring::Uv, Coloring::Own),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn triangle() -> PlantShape {
        PlantShape { vertices: vec![[0.0; 4]; 3], indices: vec![0, 1, 2], height: 1.0, radius: 1.0 }
    }

    /// 400 m by 400 m, flat, 100 plants per chunk of 10 m.
    fn layer() -> PlantLayer {
        let shape = triangle();
        let shared = LayerData {
            size: Vec2::splat(400.0),
            count: 100,
            meshes: LayerMeshes::new([Some(&shape), Some(&shape), Some(&shape)]),
            margin: Vec2::ONE,
            max_distance: 300.0,
            full_density_distance: 20.0,
            min_density: 0.1,
        };
        PlantLayer {
            style: default(),
            uniform: default(),
            map: default(),
            surfaces: default(),
            heights: default(),
            cover: default(),
            haze_end: 1000.0,
            grid: Arc::new(PlantGrid {
                count: UVec2::splat(40),
                heights: vec![Vec2::ZERO; 1600],
            }),
            inhabited: None,
            shared: Arc::new(shared),
        }
    }

    #[test]
    fn colors_come_from_the_materials() {
        let white = Some(Color::WHITE);
        assert_eq!(coloring(Some("Tint.001"), white), Coloring::Mask(1.0));
        assert_eq!(coloring(Some("Bark"), white), Coloring::Own(Color::WHITE));
        assert_eq!(coloring(None, None), Coloring::Uv);
        assert_eq!(packed(Color::WHITE), -16_777_216.0);
        assert_eq!(packed(Color::BLACK), -1.0);
    }

    #[test]
    fn parts_are_joined_and_moved() {
        let mesh = Mesh::from(Cuboid::from_length(1.0));
        let up = Mat4::from_translation(Vec3::Y * 2.0);
        let parts = [(&mesh, Mat4::IDENTITY, Coloring::Mask(1.0)), (&mesh, up, Coloring::Uv)];
        let shape = PlantShape::join(parts).unwrap();
        assert_eq!((shape.height, shape.indices.len()), (2.5, 72));
        assert!(PlantShape::join([]).is_err());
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
        assert_eq!([0.5, 1.0, 2.1, 2.6].map(|d| layer().shared.meshes.level(d)), [0, 1, 1, 2]);
    }

    #[test]
    fn plan_keeps_what_is_near_and_in_view() {
        let layer = layer();
        let eye = Vec3::new(5.0, 2.0, 5.0);
        let mut everything = Vec::new();
        let capacity = layer.plan(eye, &[], 100.0, &mut everything);
        let mut planned = [0; LEVELS];
        for job in &everything {
            assert!((1..=JOB).contains(&job.count) && job.first + job.count <= layer.shared.count);
            planned[job.level as usize] += job.count;
        }
        assert_eq!(planned, capacity);
        // The chunk around the eye comes first, and in full.
        assert_eq!(everything[0].chunk, 20 * 40 + 20);
        assert_eq!(everything[1].count, layer.shared.count - JOB);

        // Looking towards +X only.
        let mut ahead = Vec::new();
        layer.plan(eye, &[Vec4::new(1.0, 0.0, 0.0, -5.0)], 100.0, &mut ahead);
        assert!(ahead.len() < everything.len() * 2 / 3);
        assert!(ahead.iter().all(|job| job.chunk % 40 >= 19));

        // Away from the terrain.
        assert_eq!(layer.plan(Vec3::X * 900.0, &[], 100.0, &mut Vec::new()), [0; LEVELS]);
    }
}
