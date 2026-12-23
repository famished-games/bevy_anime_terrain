//! What the main world knows about the plants: their meshes, and the grid of chunks
//! they are spread over. See `cull.rs` for how they get drawn.

use std::sync::Arc;

use bevy::{
    ecs::system::SystemParam,
    gltf::{Gltf, GltfMaterial, GltfMesh, GltfNode},
    mesh::{MeshVertexAttribute, PrimitiveTopology, VertexAttributeValues, VertexFormat},
    platform::collections::HashMap,
    prelude::*,
};

use crate::{
    BuiltinPlants, PlantMesh, ScatterLayer, Shading, TerrainQuality, TreeDetail,
    material::{LayerUniform, StyleUniform},
};

/// Number of versions of a mesh: near, middle, far.
pub(crate) const LEVELS: usize = 3;
/// Rough number of vertices in an instance.
const BUNCH_VERTICES: u32 = 1024;
/// Where the middle and far meshes usually start, relative to `full_density_distance`.
const MIDDLE: f32 = 0.75;
const FAR: f32 = 2.0;
const FAR_AFTER_MIDDLE: f32 = 2.5;
/// Each plant changes mesh at its own distance, up to this share before or after the
/// usual one: no line where they all change at once.
pub(crate) const FADE: f32 = 0.2;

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
    /// Bunches of leaves for the trees, stones for the boulders.
    pub painting: Handle<Image>,
    /// If the far mesh is a card: what is on it.
    pub picture: Option<Handle<Image>>,
    pub haze_end: f32,
    /// Those of `shared`, at the present quality.
    pub distances: Distances,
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
    pub distances: Distances,
    /// Room around the ground of a chunk for its plants: sideways, and upwards.
    pub margin: Vec2,
}

/// Where the plants of a layer get fewer, then simpler, and vanish.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Distances {
    pub full_density: f32,
    pub min_density: f32,
    /// Where the middle and far meshes start.
    pub starts: [f32; 2],
    pub end: f32,
    /// The ground takes their colour from there on.
    fixed_end: bool,
}

impl Distances {
    pub(crate) fn new(layer: &ScatterLayer) -> Self {
        Self {
            full_density: layer.full_density_distance.max(0.01),
            min_density: layer.min_density.clamp(0.01, 1.0),
            starts: starts(layer),
            end: layer.max_distance.max(0.01),
            fixed_end: layer.shading == Shading::Relief,
        }
    }

    pub(crate) fn at(self, quality: &TerrainQuality) -> Self {
        let plants = quality.plants.clamp(0.05, 8.0);
        let end = quality.plant_distance.clamp(0.05, 8.0);
        Self {
            full_density: self.full_density * plants,
            starts: self.starts.map(|start| start * plants),
            end: if self.fixed_end {
                self.end
            } else {
                self.end * end
            },
            ..self
        }
    }

    /// Part of the plants the compute shader still draws at a distance. Keep in sync with
    /// cull.wesl.
    fn needed_density(&self, distance: f32) -> f32 {
        let density = (self.full_density / distance.max(0.01)).powf(1.5);
        (density.clamp(self.min_density, 1.0) * 1.1).min(1.0)
    }
}

/// Some plants of a chunk to consider. Mirrors `Job` in cull.wesl.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Job {
    pub chunk: u32,
    pub first: u32,
    pub count: u32,
    /// Nearest mesh its plants may use, then 256 times the farthest.
    pub levels: u32,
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
        shadow: bool,
        jobs: &mut Vec<Job>,
    ) -> [u32; LEVELS] {
        let (grid, data, distances) = (&self.grid, &self.shared, &self.distances);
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
                let farthest = ((eye - (low + high) * 0.5).abs() + (high - low) * 0.5).length();
                let (low, high) = (low - margin, high + margin + Vec3::Y * data.margin.y);
                if distance <= range && planes.iter().all(|plane| reaches(*plane, low, high)) {
                    chunks.push((distance, farthest, index));
                }
            }
        }
        // Nearest first: they hide the others, which then cost no pixels.
        chunks.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (distance, farthest, chunk) in chunks {
            let (nearest, last) = match data.meshes.ranges {
                // Nobody counts the leaves of a shadow.
                [_, Some(_), _] if shadow => (1, 1),
                _ if shadow => (0, 0),
                _ => data.meshes.levels(distance, farthest, distances.starts),
            };
            let needed = distances.needed_density(distance);
            let count = ((data.count as f32 * needed).ceil() as u32).min(data.count);
            // Room for all of them with each mesh they may use.
            for level in nearest..=last {
                if data.meshes.ranges[level].is_some() {
                    capacity[level] += count;
                }
            }
            for first in (0..count).step_by(JOB as usize) {
                let count = (count - first).min(JOB);
                jobs.push(Job {
                    chunk,
                    first,
                    count,
                    levels: (nearest + last * 256) as u32,
                });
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
        (
            Vec3::new(low.x, heights.x, low.y),
            Vec3::new(low.x + side.x, heights.y, low.y + side.y),
        )
    }
}

pub(crate) type Cameras<'w, 's> =
    Query<'w, 's, (&'static Camera, &'static GlobalTransform), With<Camera3d>>;

/// Active cameras, in the local space of `terrain`.
pub(crate) fn local_cameras(cameras: &Cameras, terrain: &GlobalTransform) -> Vec<Vec3> {
    let to_local = terrain.affine().inverse();
    let active = cameras.iter().filter(|(camera, _)| camera.is_active);
    active
        .map(|(_, at)| to_local.transform_point3(at.translation()))
        .collect()
}

/// From the nearest of `points` to a box.
pub(crate) fn distance_to_box(points: &[Vec3], low: Vec3, high: Vec3) -> f32 {
    points
        .iter()
        .map(|p| p.distance(p.clamp(low, high)))
        .fold(f32::INFINITY, f32::min)
}

/// What [`TreeDesign::mesh`](crate::TreeDesign::mesh) says about its leaves: one of the
/// constants below, then their tone, the half size of a card in metres, and its corner.
pub(crate) const LEAF: MeshVertexAttribute =
    MeshVertexAttribute::new("Plant_Leaf", 0x6C65_6166, VertexFormat::Float32x4);
/// One tone per face.
pub(crate) const FACETED: f32 = 0.0;
/// Lit along the normals of the mesh.
pub(crate) const SMOOTH: f32 = 1.0;
/// A bunch of leaves turned towards the camera. Its four corners are all at its middle.
pub(crate) const CARD: f32 = 2.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ShapeVertex {
    pub position: Vec3,
    /// UV.x: the petal mask, or a colour if negative: see `packed`.
    pub mask: f32,
    /// Only for what is not faceted.
    pub normal: Vec3,
    /// See [`LEAF`].
    pub leaf: [f32; 4],
}

impl ShapeVertex {
    /// Where the corner of a card goes, from -1 to 1. Same in plant_field.wesl.
    pub(crate) fn side(&self) -> Vec2 {
        let corner = self.leaf[3] as u32;
        Vec2::new((corner & 1) as f32, (corner >> 1 & 1) as f32) * 2.0 - 1.0
    }

    /// And where it is in the painting of the leaves.
    pub(crate) fn uv(&self) -> Vec2 {
        let corner = self.leaf[3] as u32;
        let cell = Vec2::new((corner >> 2 & 3) as f32, (corner >> 4) as f32);
        let side = self.side() * 0.49;
        (cell + Vec2::new(0.5 + side.x, 0.5 - side.y)) / Vec2::new(4.0, 2.0)
    }
}

/// What is kept of a plant mesh.
pub(crate) struct PlantShape {
    pub vertices: Vec<ShapeVertex>,
    indices: Vec<u32>,
    pub height: f32,
    pub radius: f32,
}

/// Distances where the middle and far meshes of a layer start.
pub(crate) fn starts(layer: &ScatterLayer) -> [f32; 2] {
    let full = layer.full_density_distance.max(0.01);
    let has_middle = layer.middle_mesh.is_some() || matches!(layer.mesh, PlantMesh::Design(_));
    let usual = full * if has_middle { FAR_AFTER_MIDDLE } else { FAR };
    [
        layer.middle_from.unwrap_or(full * MIDDLE),
        layer.far_from.unwrap_or(usual),
    ]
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

    /// A square for a picture, placed by plant.wesl.
    fn card() -> Self {
        let corners = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
        Self {
            vertices: corners
                .map(|[x, y]| ShapeVertex {
                    position: Vec3::new(x, y, 0.0),
                    mask: 1.0,
                    ..default()
                })
                .to_vec(),
            indices: vec![0, 1, 2, 0, 2, 3],
            height: 1.0,
            radius: 1.0,
        }
    }

    /// Radius of a ball around the plant, centred at half its height. Same in plant.wesl.
    pub(crate) fn reach(&self) -> f32 {
        self.radius.hypot(self.height * 0.5).max(1e-3)
    }

    /// Whether it has the leaves of a tree of ours.
    pub(crate) fn painted(&self) -> bool {
        self.vertices.iter().any(|v| v.leaf[0] != FACETED)
    }

    pub(crate) fn triangles(&self) -> impl Iterator<Item = [usize; 3]> {
        self.indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| t.map(|i| i as usize))
    }

    fn join<'a>(
        parts: impl IntoIterator<Item = (&'a Mesh, Mat4, Coloring)>,
    ) -> Result<Self, String> {
        let mut all = Self {
            vertices: Vec::new(),
            indices: Vec::new(),
            height: 0.0,
            radius: 0.0,
        };
        // Faceted ones need no normals: merge the vertices that only differ by them.
        let mut known = HashMap::new();
        for (mesh, transform, coloring) in parts {
            if mesh.primitive_topology() != PrimitiveTopology::TriangleList {
                return Err("the plant mesh must be a triangle list".into());
            }
            let Ok(VertexAttributeValues::Float32x3(positions)) =
                mesh.try_attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                return Err(
                    "the plant mesh has no readable positions (is it RENDER_WORLD only?)".into(),
                );
            };
            let uvs = match mesh.try_attribute(Mesh::ATTRIBUTE_UV_0) {
                Ok(VertexAttributeValues::Float32x2(uvs)) => Some(uvs),
                _ => None,
            };
            let leaves = match mesh.try_attribute(LEAF) {
                Ok(VertexAttributeValues::Float32x4(leaves)) => Some(leaves),
                _ => None,
            };
            let normals = mesh
                .attribute(Mesh::ATTRIBUTE_NORMAL)
                .and_then(|n| n.as_float3());
            let petal = |i: usize| match coloring {
                Coloring::Uv => uvs.map_or(0.0, |uvs| uvs[i][0].max(0.0)),
                Coloring::Mask(mask) => mask,
                Coloring::Own(color) => packed(color),
            };
            let mut add = |i: usize| {
                let p = transform.transform_point3(Vec3::from_array(positions[i]));
                let leaf = leaves.map_or([0.0; 4], |leaves| leaves[i]);
                let room = if leaf[0] == CARD { leaf[2] * 0.8 } else { 0.0 };
                all.height = all.height.max(p.y + room);
                all.radius = all.radius.max(p.xz().length() + room);
                let normal = match normals {
                    Some(normals) if leaf[0] != FACETED => transform
                        .transform_vector3(Vec3::from(normals[i]))
                        .normalize_or(Vec3::Y),
                    _ => Vec3::ZERO,
                };
                let vertex = ShapeVertex {
                    position: p,
                    mask: petal(i),
                    normal,
                    leaf,
                };
                let key = [p.to_array(), normal.to_array()].map(|v| v.map(f32::to_bits));
                let key = (key, vertex.mask.to_bits(), leaf.map(f32::to_bits));
                let index = *known.entry(key).or_insert_with(|| {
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
        let meshes = [
            Some(&layer.mesh),
            layer.middle_mesh.as_ref(),
            layer.far_mesh.as_ref(),
        ];
        let mut shapes = meshes.map(|mesh| mesh.map(|mesh| self.shape(mesh)));
        if let (PlantMesh::Design(design), None) = (&layer.mesh, &layer.middle_mesh) {
            shapes[1] = Some(Some(PlantShape::read(&design.mesh(TreeDetail::Middle))));
        }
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
            PlantMesh::Design(design) => {
                return Some(PlantShape::read(&design.mesh(TreeDetail::Near)));
            }
            PlantMesh::Picture => return Some(Ok(PlantShape::card())),
            PlantMesh::Custom(handle) => handle,
            builtin => self.builtin.0.get(builtin.builtin_name())?,
        };
        if let Some(mesh) = self.meshes.get(handle) {
            return Some(PlantShape::read(mesh));
        }
        let failed = self
            .server
            .get_load_state(handle)
            .is_some_and(|state| state.is_failed());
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
        if self
            .server
            .recursive_dependency_load_state(&handle)
            .is_failed()
        {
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
        let roots = gltf
            .nodes
            .iter()
            .filter(|node| !children.contains(&node.id()));
        let mut stack: Vec<_> = roots.map(|node| (node, Mat4::IDENTITY)).collect();
        let mut parts = Vec::new();
        while let Some((node, parent)) = stack.pop() {
            let node = self.nodes.get(node)?;
            let transform = parent * node.transform.to_matrix();
            stack.extend(node.children.iter().map(|child| (child, transform)));
            let Some(mesh) = &node.mesh else { continue };
            for primitive in &self.gltf_meshes.get(mesh)?.primitives {
                let coloring = primitive
                    .material
                    .as_ref()
                    .map_or(Coloring::Uv, |material| {
                        let names = &gltf.named_materials;
                        let name = names.iter().find(|(_, named)| *named == material);
                        let color = self
                            .materials
                            .get(material)
                            .map(|material| material.base_color);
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
    match name
        .map(|name| name.split('.').next().unwrap_or(name).to_lowercase())
        .as_deref()
    {
        Some("grass") => Coloring::Mask(0.0),
        Some("center") => Coloring::Mask(0.5),
        Some("tint" | "tints") => Coloring::Mask(1.0),
        _ => color.map_or(Coloring::Uv, Coloring::Own),
    }
}

/// 16 bytes, for the graphics card to read as little as possible.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct PlantVertex {
    /// Relative to the scale of the mesh.
    position: [i16; 3],
    /// Of the plant in its bunch.
    rank: u16,
    /// A colour, or the corner, tone and size of a card. Then what it is: see the end of
    /// plant_field.wesl.
    look: [u8; 4],
    normal: [i8; 3],
    level: u8,
}

impl PlantVertex {
    fn new(v: &ShapeVertex, scale: f32, rank: u32, level: usize) -> Self {
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let [kind, tone, size, corner] = v.leaf;
        let look = if kind == CARD {
            [corner as u8, byte(tone), byte(size / scale * 2.0), 230]
        } else if kind == SMOOTH {
            [0, byte(tone), 0, if v.mask > 0.75 { 210 } else { 220 }]
        } else if v.mask < 0.0 {
            let code = (-v.mask) as u32 - 1;
            [(code >> 16) as u8, (code >> 8) as u8, code as u8, 255]
        } else {
            [0, 0, 0, (v.mask.min(1.0) * 200.0).round() as u8]
        };
        Self {
            position: (v.position / scale)
                .to_array()
                .map(|v| (v * 32767.0).round() as i16),
            rank: rank as u16,
            look,
            normal: v.normal.to_array().map(|v| (v * 127.0).round() as i8),
            level: level as u8,
        }
    }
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
    /// Largest coordinate of each mesh.
    pub scales: [f32; LEVELS],
    /// Whether some leaves are on cards, which have holes.
    pub cards: bool,
    /// Whether the nearest is a tree of ours, with its own way to be lit.
    pub painted: bool,
}

impl LayerMeshes {
    pub(crate) fn new(shapes: [Option<&PlantShape>; LEVELS]) -> Self {
        let mut all = Self {
            vertices: vec![],
            indices: vec![],
            ranges: [None; LEVELS],
            scales: [1.0; LEVELS],
            cards: false,
            painted: shapes[0].is_some_and(PlantShape::painted),
        };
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
            let scale = shape
                .vertices
                .iter()
                .map(|v| v.position.abs().max_element());
            let scale = scale.fold(1e-3, f32::max);
            all.scales[level] = scale;
            all.cards |= shape.vertices.iter().any(|v| v.leaf[0] == CARD);
            for rank in 0..bunch {
                let packed = shape
                    .vertices
                    .iter()
                    .map(|v| PlantVertex::new(v, scale, rank, level));
                all.vertices.extend(packed);
                all.indices
                    .extend(shape.indices.iter().map(|i| i + rank * vertices));
            }
        }
        all
    }

    /// Meshes that plants between two distances may use, as each changes at its own.
    fn levels(&self, nearest: f32, farthest: f32, starts: [f32; 2]) -> (usize, usize) {
        (
            self.level(nearest, starts.map(|s| s * (1.0 + FADE))),
            self.level(farthest, starts.map(|s| s * (1.0 - FADE))),
        )
    }

    /// Where each mesh starts, for the shader: never for those that are missing.
    pub(crate) fn fades(&self, [middle_from, far_from]: [f32; 2]) -> Vec4 {
        let [_, middle, far] = self.ranges;
        let never = f32::MAX;
        Vec4::new(
            if middle.is_some() { middle_from } else { never },
            if far.is_some() { far_from } else { never },
            FADE,
            0.0,
        )
    }

    fn level(&self, distance: f32, [middle_from, far_from]: [f32; 2]) -> usize {
        let [_, middle, far] = self.ranges;
        if far.is_some() && distance > far_from {
            2
        } else if middle.is_some() && distance > middle_from {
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
        PlantShape {
            vertices: vec![default(); 3],
            indices: vec![0, 1, 2],
            height: 1.0,
            radius: 1.0,
        }
    }

    /// 400 m by 400 m, flat, 100 plants per chunk of 10 m.
    fn layer() -> PlantLayer {
        let shape = triangle();
        let distances = Distances {
            full_density: 20.0,
            min_density: 0.1,
            starts: [15.0, 50.0],
            end: 300.0,
            fixed_end: false,
        };
        let shared = LayerData {
            size: Vec2::splat(400.0),
            count: 100,
            meshes: LayerMeshes::new([Some(&shape), Some(&shape), Some(&shape)]),
            distances,
            margin: Vec2::ONE,
        };
        PlantLayer {
            style: default(),
            uniform: default(),
            map: default(),
            surfaces: default(),
            heights: default(),
            cover: default(),
            painting: default(),
            picture: None,
            haze_end: 1000.0,
            distances,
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
        let parts = [
            (&mesh, Mat4::IDENTITY, Coloring::Mask(1.0)),
            (&mesh, up, Coloring::Uv),
        ];
        let shape = PlantShape::join(parts).unwrap();
        assert_eq!((shape.height, shape.indices.len()), (2.5, 72));
        assert!(PlantShape::join([]).is_err());
    }

    #[test]
    fn chunk_bounds_tile_the_terrain() {
        let grid = PlantGrid {
            count: UVec2::new(4, 2),
            heights: vec![Vec2::new(-1.0, 3.0); 8],
        };
        let size = Vec2::new(40.0, 10.0);
        assert_eq!(
            grid.bounds(UVec2::ZERO, size).0,
            Vec3::new(-20.0, -1.0, -5.0)
        );
        assert_eq!(
            grid.bounds(UVec2::new(3, 1), size).1,
            Vec3::new(20.0, 3.0, 5.0)
        );
    }

    #[test]
    fn vertices_are_small_and_exact_enough() {
        assert_eq!(size_of::<PlantVertex>(), 16);
        let vertex = ShapeVertex {
            position: Vec3::new(-3.0, 12.0, 0.5),
            mask: packed(Color::srgb_u8(1, 2, 3)),
            ..default()
        };
        let small = PlantVertex::new(&vertex, 12.0, 63, 2);
        let back = small.position.map(|v| v as f32 / 32767.0 * 12.0);
        assert!(Vec3::from(back).distance(vertex.position) < 0.001);
        assert_eq!(
            (small.look, small.rank, small.level),
            ([1, 2, 3, 255], 63, 2)
        );
    }

    #[test]
    fn meshes_share_one_buffer() {
        let shape = triangle();
        let meshes = LayerMeshes::new([Some(&shape), None, Some(&shape)]);
        assert_eq!(
            meshes.ranges[2],
            Some(MeshRange {
                first_index: 192,
                index_count: 192,
                base_vertex: 192,
                bunch: 64
            })
        );
        assert_eq!(
            [20.0, 38.0, 42.0].map(|d| meshes.level(d, [15.0, 40.0])),
            [0, 0, 2]
        );
        let data = layer().shared.clone();
        let level = |d| data.meshes.level(d, data.distances.starts);
        assert_eq!([10.0, 20.0, 42.0, 52.0].map(level), [0, 1, 1, 2]);
        // As before these distances could be chosen.
        assert_eq!(starts(&ScatterLayer::grass()), [16.5, 44.0]);
        let poppies = ScatterLayer {
            full_density_distance: 20.0,
            ..ScatterLayer::poppies()
        };
        assert_eq!(starts(&poppies), [15.0, 50.0]);
    }

    #[test]
    fn a_lower_quality_draws_fewer_plants() {
        let mut layer = layer();
        let count = |layer: &PlantLayer| {
            let end = layer.distances.end;
            let drawn = layer.plan(Vec3::Y * 2.0, &[], end, false, &mut Vec::new());
            (drawn.iter().sum::<u32>(), drawn[0])
        };
        let high = count(&layer);
        layer.distances = layer.shared.distances.at(&TerrainQuality::HIGH);
        assert_eq!(count(&layer), high);
        layer.distances = layer.shared.distances.at(&TerrainQuality::LOW);
        let low = count(&layer);
        assert!(
            low.0 * 4 < high.0 * 3 && low.1 * 2 < high.1,
            "{low:?} {high:?}"
        );

        // The ground takes the colour of these where they end: it would not move.
        let poppies = Distances::new(&ScatterLayer::poppies());
        assert_eq!(poppies.at(&TerrainQuality::LOW).end, poppies.end);
    }

    #[test]
    fn plan_keeps_what_is_near_and_in_view() {
        let layer = layer();
        let eye = Vec3::new(5.0, 2.0, 5.0);
        let mut everything = Vec::new();
        let capacity = layer.plan(eye, &[], 100.0, false, &mut everything);
        let mut planned = [0; LEVELS];
        for job in &everything {
            assert!((1..=JOB).contains(&job.count) && job.first + job.count <= layer.shared.count);
            let (nearest, last) = (job.levels % 256, job.levels / 256);
            assert!(nearest <= last);
            for level in nearest..=last {
                planned[level as usize] += job.count;
            }
        }
        assert_eq!(planned, capacity);
        // Near the eye, only the nearest mesh; around where the middle one starts, both.
        assert_eq!(everything[0].levels, 0);
        assert!(everything.iter().any(|job| job.levels == 256));
        // The chunk around the eye comes first, and in full.
        assert_eq!(everything[0].chunk, 20 * 40 + 20);
        assert_eq!(everything[1].count, layer.shared.count - JOB);

        // Looking towards +X only.
        let mut ahead = Vec::new();
        layer.plan(
            eye,
            &[Vec4::new(1.0, 0.0, 0.0, -5.0)],
            100.0,
            false,
            &mut ahead,
        );
        assert!(ahead.len() < everything.len() * 2 / 3);
        assert!(ahead.iter().all(|job| job.chunk % 40 >= 19));

        // Shadows are all drawn with the middle mesh.
        let mut shadows = Vec::new();
        let capacity = layer.plan(eye, &[], 100.0, true, &mut shadows);
        assert!(capacity[1] > 0 && capacity[0] + capacity[2] == 0);

        // Away from the terrain.
        assert_eq!(
            layer.plan(Vec3::X * 900.0, &[], 100.0, false, &mut Vec::new()),
            [0; LEVELS]
        );
    }
}
