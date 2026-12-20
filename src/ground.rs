//! The ground: a grid of tiles, each drawn with fewer quads as it gets further.

use std::time::{Duration, Instant};

use bevy::{
    asset::RenderAssetUsages,
    math::URect,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

use crate::{
    TerrainData,
    plants::{Cameras, distance_to_box, local_cameras},
};

/// Side of a tile, in cells of the height grid. Larger on large terrains, to keep
/// the number of tiles low.
fn tile_side(cells: UVec2) -> u32 {
    if cells.max_element() > 2048 { 128 } else { 64 }
}

/// Largest quads, in cells.
const COARSEST: u32 = 32;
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

    pub(crate) fn coarse_mesh(&self, data: &TerrainData) -> Mesh {
        self.mesh(data, self.coarsest)
    }

    fn mesh(&self, data: &TerrainData, step: u32) -> Mesh {
        let axis = |from: u32, to: u32| -> Vec<u32> {
            (from..to).step_by(step as usize).chain([to]).collect()
        };
        let xs = axis(self.cells.min.x, self.cells.max.x);
        let zs = axis(self.cells.min.y, self.cells.max.y);
        let (columns, rows) = (xs.len() as u32, zs.len() as u32);

        let (mut positions, mut normals, mut uvs) = (vec![], vec![], vec![]);
        // Height of the bed, which the shader compares to the water level whatever
        // the transform of the terrain, then the level of detail.
        let mut beds = vec![];
        let mut vertex = |x: u32, z: u32, drop: f32| {
            let p = data.vertex_position(UVec2::new(x, z));
            let height = data.vertex_height(x, z);
            positions.push([p.x, height - drop, p.y]);
            normals.push(data.vertex_normal(x, z).to_array());
            uvs.push((p / data.size() + 0.5).to_array());
            beds.push([height, (step as f32).log2()]);
        };
        for z in &zs {
            for x in &xs {
                vertex(*x, *z, 0.0);
            }
        }
        // A skirt hides the cracks between tiles of different levels.
        let border: Vec<u32> = (0..columns)
            .chain((1..rows).map(|z| z * columns + columns - 1))
            .chain((0..columns - 1).rev().map(|x| (rows - 1) * columns + x))
            .chain((1..rows - 1).rev().map(|z| z * columns))
            .collect();
        let cell = data.size() / data.cells.as_vec2();
        let drop = cell.max_element() * step as f32;
        for i in &border {
            vertex(xs[(i % columns) as usize], zs[(i / columns) as usize], drop);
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
    }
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
    mut tiles: Query<(&mut GroundTile, &mut Mesh3d)>,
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
                let tile = tiles.get(child).ok()?.0;
                let distance = distance_to_box(&eyes, tile.low, tile.high);
                let step_at = |distance| step_at(distance, width).min(tile.coarsest);
                let step = step_at(distance);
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
            let Ok((mut tile, mut mesh)) = tiles.get_mut(child) else {
                continue;
            };
            (tile.step, tile.stale) = (step, false);
            mesh.0 = meshes.add(tile.mesh(data, step));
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
    use super::*;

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
