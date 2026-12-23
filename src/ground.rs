//! The ground: a grid of tiles, each drawn with fewer quads as it gets further.

use std::time::{Duration, Instant};

use bevy::{
    asset::RenderAssetUsages,
    math::URect,
    mesh::{
        Indices, PrimitiveTopology,
        morph::{MeshMorphWeights, MorphAttributes},
    },
    prelude::*,
};

use crate::{
    TerrainData,
    data::smoothstep,
    plants::{Cameras, distance_to_box, local_cameras},
};

/// Side of a tile, in cells of the height grid. Larger on large terrains, to keep
/// the number of tiles low.
fn tile_side(cells: UVec2) -> u32 {
    if cells.max_element() > 2048 { 128 } else { 64 }
}

/// Largest quads, in cells.
pub(crate) const COARSEST: u32 = 32;
const ROAD_COARSEST: u32 = 4;
/// Time spent per frame on tiles that changed level.
const BUDGET: Duration = Duration::from_millis(2);

#[derive(Component, Clone, Debug)]
pub(crate) struct GroundTile {
    cells: URect,
    low: Vec3,
    high: Vec3,
    /// Most cells per quad.
    coarsest: u32,
    /// Cells per quad of the current mesh.
    step: u32,
    /// The ground changed since the current mesh.
    stale: bool,
}

impl GroundTile {
    pub(crate) fn all(data: &TerrainData) -> Vec<Self> {
        let side = tile_side(data.cells);
        let count = data.cells.map(|c| c.div_ceil(side));
        let tiles = (0..count.y).flat_map(|z| (0..count.x).map(move |x| UVec2::new(x, z)));
        tiles
            .map(|tile| {
                let min = tile * side;
                let cells = URect {
                    min,
                    max: (min + side).min(data.cells),
                };
                let mut tile = Self {
                    cells,
                    low: Vec3::ZERO,
                    high: Vec3::ZERO,
                    coarsest: COARSEST,
                    step: COARSEST,
                    stale: false,
                };
                tile.measure(data);
                Self {
                    step: tile.coarsest,
                    stale: false,
                    ..tile
                }
            })
            .collect()
    }

    /// Whether some of its vertices are in a rectangle (`max` excluded).
    pub(crate) fn touches(&self, vertices: URect) -> bool {
        self.cells.min.cmplt(vertices.max).all() && self.cells.max.cmpge(vertices.min).all()
    }

    /// Whether some of it is within `reach` metres of a point.
    pub(crate) fn is_near(&self, p: Vec2, reach: f32) -> bool {
        p.distance(p.clamp(self.low.xz(), self.high.xz())) <= reach
    }

    /// Takes a change of the ground into account.
    pub(crate) fn measure(&mut self, data: &TerrainData) {
        let heights = data.height_range(self.cells);
        let (a, b) = (
            data.vertex_position(self.cells.min),
            data.vertex_position(self.cells.max),
        );
        (self.low, self.high) = (
            Vec3::new(a.x, heights.x, a.y),
            Vec3::new(b.x, heights.y, b.y),
        );
        // Larger quads would cut through the roads.
        let road = data.roads.as_ref().is_some_and(|roads| roads.touches(a, b));
        self.coarsest = if road { ROAD_COARSEST } else { COARSEST };
        self.stale = true;
    }

    /// The lowest a neighbour, up to four times as coarse, may be next to a vertex of the
    /// border. Nothing is lower than the border of the terrain itself, which shows.
    fn lowest_beside(&self, data: &TerrainData, x: u32, z: u32, step: u32) -> f32 {
        let URect { min, max } = self.cells;
        let around = |v: u32, low: u32, high: u32| {
            v.saturating_sub(step * 4).max(low)..=(v + step * 4).min(high)
        };
        let shared =
            |v: u32, low: u32, high: u32, end: u32| v == low && low > 0 || v == high && high < end;
        let mut lowest = data.vertex_height(x, z);
        if shared(z, min.y, max.y, data.cells.y) {
            let beside = around(x, min.x, max.x).map(|x| data.vertex_height(x, z));
            lowest = beside.fold(lowest, f32::min);
        }
        if shared(x, min.x, max.x, data.cells.x) {
            let beside = around(z, min.y, max.y).map(|z| data.vertex_height(x, z));
            lowest = beside.fold(lowest, f32::min);
        }
        lowest
    }

    pub(crate) fn coarse_mesh(&self, data: &TerrainData) -> Mesh {
        self.mesh(data, self.coarsest)
    }

    /// The mesh with `step` cells per quad. Its morph target is the mesh twice as coarse,
    /// cut into the same triangles: turned into it, changing to it shows nothing.
    fn mesh(&self, data: &TerrainData, step: u32) -> Mesh {
        let morphs = step * 2 <= self.coarsest;
        let axis = |from: u32, to: u32, step: u32| -> Vec<u32> {
            (from..to).step_by(step as usize).chain([to]).collect()
        };
        let xs = axis(self.cells.min.x, self.cells.max.x, step);
        let zs = axis(self.cells.min.y, self.cells.max.y, step);
        let coarse = [
            axis(self.cells.min.x, self.cells.max.x, step * 2),
            axis(self.cells.min.y, self.cells.max.y, step * 2),
        ];
        // Height and normal of the coarser mesh, cut into the same triangles.
        let coarse_at = |x: u32, z: u32| {
            let span = |axis: &Vec<u32>, v: u32| {
                let i = axis.partition_point(|a| *a <= v).clamp(1, axis.len() - 1);
                let (a, b) = (axis[i - 1], axis[i]);
                (a, b, (v - a) as f32 / (b - a).max(1) as f32)
            };
            let ((x0, x1, u), (z0, z1, v)) = (span(&coarse[0], x), span(&coarse[1], z));
            let at = |x, z| (data.vertex_height(x, z), data.vertex_normal(x, z));
            let ((a, na), (b, nb), (c, nc)) = if u + v <= 1.0 {
                (at(x0, z0), at(x1, z0), at(x0, z1))
            } else {
                (at(x1, z1), at(x0, z1), at(x1, z0))
            };
            let (u, v) = if u + v <= 1.0 {
                (u, v)
            } else {
                (1.0 - u, 1.0 - v)
            };
            (
                a + (b - a) * u + (c - a) * v,
                (na + (nb - na) * u + (nc - na) * v).normalize_or(Vec3::Y),
            )
        };
        let (columns, rows) = (xs.len() as u32, zs.len() as u32);

        let (mut positions, mut normals, mut uvs) = (vec![], vec![], vec![]);
        // Height of the bed, which the shader compares to the water level whatever
        // the transform of the terrain, then the level of detail.
        let (mut beds, mut targets) = (vec![], vec![]);
        let mut vertex = |x: u32, z: u32, drop: f32| {
            let p = data.vertex_position(UVec2::new(x, z));
            let height = data.vertex_height(x, z);
            let normal = data.vertex_normal(x, z);
            positions.push([p.x, height - drop, p.y]);
            normals.push(normal.to_array());
            let (coarse, coarse_normal) = if morphs {
                coarse_at(x, z)
            } else {
                (height, normal)
            };
            targets.push(MorphAttributes {
                position: Vec3::Y * (coarse - height),
                normal: coarse_normal - normal,
                ..default()
            });
            uvs.push((p / data.size() + 0.5).to_array());
            beds.push([height, (step as f32).log2()]);
        };
        for z in &zs {
            for x in &xs {
                vertex(*x, *z, 0.0);
            }
        }
        // A skirt hides the cracks between tiles of different levels, down to the lowest that
        // the next one may be there: far below on a cliff.
        let border: Vec<u32> = (0..columns)
            .chain((1..rows).map(|z| z * columns + columns - 1))
            .chain((0..columns - 1).rev().map(|x| (rows - 1) * columns + x))
            .chain((1..rows - 1).rev().map(|z| z * columns))
            .collect();
        let cell = data.size() / data.cells.as_vec2();
        let drop = cell.max_element() * step as f32;
        for i in &border {
            let (x, z) = (xs[(i % columns) as usize], zs[(i / columns) as usize]);
            vertex(
                x,
                z,
                drop + data.vertex_height(x, z) - self.lowest_beside(data, x, z, step),
            );
        }

        let mut indices = vec![];
        for z in 0..rows - 1 {
            for x in 0..columns - 1 {
                let i = z * columns + x;
                indices.extend([i, i + columns, i + 1, i + 1, i + columns, i + columns + 1]);
            }
        }
        let skirt = columns * rows;
        let length = border.len() as u32;
        for k in 0..length {
            let next = (k + 1) % length;
            let (a, b) = (border[k as usize], border[next as usize]);
            indices.extend([a, b, skirt + k, b, skirt + next, skirt + k]);
        }
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, beds)
        .with_inserted_indices(Indices::U32(indices))
        .with_morph_targets(targets)
    }
}

/// What a tile shows of the coarser mesh, at first.
pub(crate) fn unmorphed() -> MeshMorphWeights {
    MeshMorphWeights::Value { weights: vec![0.0] }
}

/// How far a tile with `step` at a distance has turned into the next coarser mesh: it
/// has, just as it changes to it, whether the camera comes or goes.
fn morph_at(distance: f32, width: f32, step: u32, coarsest: u32) -> f32 {
    if step * 2 > coarsest {
        return 0.0;
    }
    let level = (distance / width.max(0.01)).max(1.0).log2() - step.ilog2() as f32;
    smoothstep(0.4, 1.0, level)
}

/// Cells per quad at a distance, for a tile `width` metres wide.
fn step_at(distance: f32, width: f32) -> u32 {
    let doublings = (distance / width.max(0.01)).max(1.0).log2() as u32;
    (1 << doublings.min(16)).min(COARSEST)
}

/// Rebuilds the tiles whose distance changed, nearest first, a few per frame.
pub(crate) fn refine_ground(
    cameras: Cameras,
    terrains: Query<(&TerrainData, &GlobalTransform, &Children)>,
    mut tiles: Query<(&mut GroundTile, &mut Mesh3d, &mut MeshMorphWeights)>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let start = Instant::now();
    for (data, transform, children) in &terrains {
        let eyes = local_cameras(&cameras, transform);
        if eyes.is_empty() {
            continue;
        }
        let width =
            tile_side(data.cells) as f32 * (data.size() / data.cells.as_vec2()).max_element();
        let mut late: Vec<_> = children
            .iter()
            .filter_map(|child| {
                let (tile, _, mut weights) = tiles.get_mut(child).ok()?;
                let distance = distance_to_box(&eyes, tile.low, tile.high);
                let step_at = |distance| step_at(distance, width).min(tile.coarsest);
                let step = step_at(distance);
                // Smoothly, every frame, towards the coarser mesh.
                let morph = morph_at(distance, width, tile.step, tile.coarsest);
                if let MeshMorphWeights::Value { weights } = &mut *weights
                    && weights.first().is_none_or(|w| (w - morph).abs() > 1e-3)
                {
                    *weights = vec![morph];
                }
                // Only coarsen once well inside the next level, to avoid flickering.
                let stale = tile.stale || step < tile.step || step_at(distance * 0.85) > tile.step;
                stale.then_some((distance, child, step))
            })
            .collect();
        late.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, child, step) in late {
            if start.elapsed() > BUDGET {
                return;
            }
            let Ok((mut tile, mut mesh, mut weights)) = tiles.get_mut(child) else {
                continue;
            };
            (tile.step, tile.stale) = (step, false);
            mesh.0 = meshes.add(tile.mesh(data, step));
            let distance = distance_to_box(&eyes, tile.low, tile.high);
            *weights = MeshMorphWeights::Value {
                weights: vec![morph_at(distance, width, step, tile.coarsest)],
            };
        }
    }
}

/// How far the sea goes beyond the terrain.
const SEA: f32 = 4000.0;

/// One flat sheet, which the ground cuts along the shores.
pub(crate) fn water_mesh(data: &TerrainData, level: f32) -> Mesh {
    let half = data.size() * 0.5;
    let beyond = if data.sea {
        SEA / data.size()
    } else {
        Vec2::ZERO
    };
    let (a, b) = (-beyond, 1.0 + beyond);
    let corners = [[a.x, a.y], [a.x, b.y], [b.x, a.y], [b.x, b.y]];
    let position = |uv: [f32; 2]| {
        [
            (uv[0] * 2.0 - 1.0) * half.x,
            level,
            (uv[1] * 2.0 - 1.0) * half.y,
        ]
    };
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, corners.map(position).to_vec())
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; 4])
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, corners.to_vec())
    // Deep enough for the ground shader to see nothing but water.
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, vec![[level - 1.0, 0.0]; 4])
    .with_inserted_indices(Indices::U32(vec![0, 1, 2, 2, 1, 3]))
}

#[cfg(test)]
mod tests {
    use bevy::mesh::VertexAttributeValues;

    use super::*;

    #[test]
    fn a_tile_has_turned_into_the_coarser_mesh_when_it_changes() {
        let width = 32.0;
        // Coarsening when 0.85 of the distance asks for it, refining when it does.
        let coarser = 2.0 * width / 0.85;
        assert_eq!(step_at(coarser * 0.85 + 0.01, width), 2);
        assert_eq!(morph_at(coarser, width, 1, COARSEST), 1.0);
        assert_eq!(morph_at(coarser, width, 2, COARSEST), 0.0);
        assert_eq!(morph_at(2.0 * width, width, 1, COARSEST), 1.0);
        assert_eq!(morph_at(2.0 * width, width, 2, COARSEST), 0.0);
        // The coarsest has nothing to turn into.
        assert_eq!(morph_at(1e6, width, COARSEST, COARSEST), 0.0);
        assert_eq!(morph_at(1e6, width, 2, 4), 1.0);
    }

    #[test]
    fn a_whole_turned_mesh_is_the_coarser_one() {
        let mut data = crate::data::tests::flat(UVec2::new(100, 70));
        for (i, h) in data.heights.values.iter_mut().enumerate() {
            *h = ((i * 7919) % 13) as f32;
        }
        let tile = &GroundTile::all(&data)[0];
        let mesh = tile.mesh(&data, 2);
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("no positions")
        };
        // Wholly turned into its target.
        let positions: Vec<[f32; 3]> = positions
            .iter()
            .zip(mesh.morph_targets().unwrap())
            .map(|(p, target)| (Vec3::from(*p) + target.position).to_array())
            .collect();
        // Flat cells of 1 m from the corner: a vertex at (x, z) is the cell (x, z).
        let at = |x: u32, z: u32| {
            let p = data.vertex_position(UVec2::new(x, z));
            positions
                .iter()
                .find(|q| (q[0] - p.x).abs() < 1e-4 && (q[2] - p.y).abs() < 1e-4)
                .unwrap()[1]
        };
        let h = |x, z| data.vertex_height(x, z);
        // On the corners of the coarse quads, as they are; between, on their edges.
        assert_eq!(at(4, 8), h(4, 8));
        assert_eq!(at(6, 8), (h(4, 8) + h(8, 8)) / 2.0);
        assert_eq!(at(4, 10), (h(4, 8) + h(4, 12)) / 2.0);
        // In a quad, on its diagonal from (8, 4) to (4, 8).
        assert_eq!(at(6, 6), (h(8, 4) + h(4, 8)) / 2.0);
    }

    #[test]
    fn skirts_reach_the_next_tile_on_a_cliff() {
        let mut data = crate::data::tests::flat(UVec2::new(128, 64));
        // A cliff of 40 metres, across the border of the two tiles.
        for (i, h) in data.heights.values.iter_mut().enumerate() {
            *h = if (i / 129) < 30 { 40.0 } else { 0.0 };
        }
        let tile = &GroundTile::all(&data)[0];
        let mesh = tile.mesh(&data, 4);
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("no positions")
        };
        let lowest = |x: u32, z: u32| {
            let p = data.vertex_position(UVec2::new(x, z));
            let there = positions.iter().filter(|q| q[0] == p.x && q[2] == p.y);
            there.map(|q| q[1]).fold(f32::INFINITY, f32::min)
        };
        // On top of the cliff, next to its edge, down to its foot; elsewhere, just below.
        assert!(lowest(64, 28) <= 0.0);
        assert!(lowest(64, 4) > 30.0);
        // Not on the border of the terrain, where it would show.
        assert!(lowest(0, 28) > 30.0);
    }

    #[test]
    fn steps_double_with_distance() {
        let steps = [0.0, 31.0, 33.0, 65.0, 130.0, 1e6].map(|d| step_at(d, 32.0));
        assert_eq!(steps, [1, 1, 1, 2, 4, COARSEST]);
    }

    #[test]
    fn tiles_cover_uneven_terrains_at_every_level() {
        let data = crate::data::tests::flat(UVec2::new(100, 70));
        let tiles = GroundTile::all(&data);
        assert_eq!(tiles.len(), 4);
        assert_eq!(tiles[3].cells, URect::new(64, 64, 100, 70));
        for tile in &tiles {
            for step in [1, 2, 4, 8, 16, COARSEST] {
                let mesh = tile.mesh(&data, step);
                assert_eq!(mesh.morph_targets().unwrap().len(), mesh.count_vertices());
                let vertices = mesh.count_vertices() as u32;
                assert!(
                    mesh.indices()
                        .unwrap()
                        .iter()
                        .all(|i| (i as u32) < vertices)
                );
            }
        }
    }
}
