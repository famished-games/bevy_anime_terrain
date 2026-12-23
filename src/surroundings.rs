//! The country around the map: its border goes on as hills, down to the mist, so that a
//! terrain never ends on a straight cut.

use bevy::{
    asset::RenderAssetUsages,
    math::URect,
    mesh::{Indices, PrimitiveTopology, VertexAttributeValues},
    prelude::*,
};

use crate::{
    AnimeTerrainStyle, Horizon, TerrainData, data::smoothstep, ground::COARSEST, noise::fbm,
};

/// Rings of vertices around the map, closer to each other near its border.
const RINGS: usize = 15;
/// Most vertices in a ring, corners aside.
const AROUND: u32 = 2400;
/// Vertices that turn around a corner.
const CORNER: u32 = 10;
/// Seconds without a change before they are made again.
const REST: f32 = 0.3;

#[derive(Component, Default)]
pub(crate) struct Surroundings {
    /// When the border of the map last changed, since the mesh was made.
    changed: Option<f32>,
}

impl Surroundings {
    /// Takes a change of the ground into account.
    pub(crate) fn touch(&mut self, vertices: URect, data: &TerrainData, now: f32) {
        let border = vertices.min.cmpeq(UVec2::ZERO).any() || vertices.max.cmpgt(data.cells).any();
        if border {
            self.changed = Some(now);
        }
    }
}

/// Whether the style has room for them: a sea, or a sky of one's own, has not.
pub(crate) fn visibility(style: &AnimeTerrainStyle) -> Visibility {
    if style.surroundings && style.horizon != Horizon::None && style.sky.alpha() >= 0.5 {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    }
}

pub(crate) fn refresh(
    time: Res<Time>,
    terrains: Query<&TerrainData>,
    mut all: Query<(&mut Surroundings, &mut Mesh3d, &ChildOf)>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    for (mut surroundings, mut mesh, parent) in &mut all {
        let Some(changed) = surroundings.changed else {
            continue;
        };
        if time.elapsed_secs() - changed < REST {
            continue;
        }
        surroundings.changed = None;
        if let Ok(data) = terrains.get(parent.parent()) {
            mesh.0 = meshes.add(self::mesh(data));
        }
    }
}

/// A point of the border.
struct Edge {
    place: Vec2,
    out: Vec2,
    height: f32,
    /// How much the ground rises towards the outside.
    slope: f32,
    rock: f32,
    snow: f32,
}

/// Cells of the map from one vertex of the border to the next.
fn stride(cells: UVec2) -> u32 {
    (2 * (cells.x + cells.y)).div_ceil(AROUND).max(1)
}

/// All around the map, clockwise seen from above.
fn border(data: &TerrainData) -> Vec<Edge> {
    let cells = data.cells;
    let stride = stride(cells);
    let inner = 6.min(cells.min_element());
    let cell = data.size / cells.as_vec2();
    let edge = |vertex: UVec2, inwards: IVec2, out: Vec2| {
        let height = data.vertex_height(vertex.x, vertex.y);
        let back = (vertex.as_ivec2() + inwards * inner as i32).as_uvec2();
        let run = (inwards.as_vec2() * cell).length() * inner as f32;
        let texel = (vertex.as_vec2() / cells.as_vec2() * data.resolution.as_vec2()).as_uvec2();
        let [rock, snow, _] = data.surfaces.get(
            texel.x.min(data.resolution.x - 1),
            texel.y.min(data.resolution.y - 1),
        );
        Edge {
            place: data.vertex_position(vertex),
            out,
            height,
            slope: ((height - data.vertex_height(back.x, back.y)) / run).clamp(-1.2, 0.8),
            rock: rock as f32 / 255.0,
            snow: snow as f32 / 255.0,
        }
    };
    // Where each side starts, which way it goes, and how long it is.
    let sides = [
        (UVec2::ZERO, IVec2::X, cells.x),
        (UVec2::new(cells.x, 0), IVec2::Y, cells.y),
        (cells, IVec2::NEG_X, cells.x),
        (UVec2::new(0, cells.y), IVec2::NEG_Y, cells.y),
    ];
    let mut all = Vec::new();
    for (start, along, length) in sides {
        let inwards = IVec2::new(-along.y, along.x);
        let out = -inwards.as_vec2();
        for i in (0..length).step_by(stride as usize).chain([length]) {
            let vertex = (start.as_ivec2() + along * i as i32).as_uvec2();
            all.push(edge(vertex, inwards, out));
        }
        let corner = (start.as_ivec2() + along * length as i32).as_uvec2();
        for i in 1..CORNER {
            let turn = Vec2::from_angle(i as f32 / CORNER as f32 * std::f32::consts::FRAC_PI_2);
            all.push(edge(corner, inwards, turn.rotate(out)));
        }
    }
    all
}

/// The mean of `values` around each one, `reach` on both sides. They go around.
fn blurred(values: &[f32], reach: usize) -> Vec<f32> {
    let count = values.len();
    let reach = reach.min((count - 1) / 2);
    let width = 2 * reach + 1;
    let mut sum: f64 = (0..width)
        .map(|i| values[(i + count - reach) % count] as f64)
        .sum();
    (0..count)
        .map(|i| {
            let mean = sum / width as f64;
            sum += values[(i + reach + 1) % count] as f64;
            sum -= values[(i + count - reach) % count] as f64;
            mean as f32
        })
        .collect()
}

/// Its texture coordinates go on beyond 0 and 1: that is how ground.wesl knows it. The
/// second ones are how much rock and snow there is.
pub(crate) fn mesh(data: &TerrainData) -> Mesh {
    let edges = border(data);
    let count = edges.len();
    let side = data.size.max_element();
    let reach = (side * 0.8).clamp(120.0, 2600.0);
    let spacing = 2.0 * (data.size.x + data.size.y) / count as f32;

    let mut sorted: Vec<f32> = edges.iter().map(|e| e.height).collect();
    sorted.sort_by(f32::total_cmp);
    let range = sorted[count - 1] - sorted[0];
    let bottom = sorted[count / 5] - range * 0.1;
    let swell = (range * 0.22).clamp(reach * 0.01, reach * 0.07);
    let snowy = edges.iter().map(|e| e.snow).sum::<f32>() / count as f32;
    // Never under the water, which stops at the border.
    let lowest = data.water_level.map_or(f32::NEG_INFINITY, |l| l + 0.15);

    let pick = |of: fn(&Edge) -> f32| edges.iter().map(of).collect::<Vec<f32>>();
    let (heights, slopes) = (pick(|e| e.height), pick(|e| e.slope));
    let (rocks, snows) = (pick(|e| e.rock), pick(|e| e.snow));

    let (mut positions, mut uvs, mut covers) = (vec![], vec![], vec![]);
    for ring in 0..RINGS {
        let away = reach * (ring as f32 / (RINGS - 1) as f32).powf(2.4);
        let part = away / reach;
        // What is far from the border only follows its general shape.
        let wide = (away * 0.6 / spacing) as usize;
        let [height, slope, rock, snow] =
            [&heights, &slopes, &rocks, &snows].map(|values| blurred(values, wide));
        let run = reach * 0.05;
        let momentum = run * (1.0 - (-away / run).exp());
        let sink = smoothstep(0.08, 0.95, part);
        for (i, edge) in edges.iter().enumerate() {
            let p = edge.place + edge.out * away;
            let hills = fbm(p / (reach * 0.22), 4, data.seed ^ 0x5A11) * swell;
            let h = (height[i] + slope[i] * momentum).lerp(bottom, sink)
                + hills * smoothstep(0.0, 0.2, part);
            positions.push([p.x, h.max(lowest), p.y]);
            uvs.push((p / data.size + 0.5).to_array());
            covers.push([rock[i], snow[i] * 1.0.lerp(snowy, sink)]);
        }
    }

    let mut indices = Vec::with_capacity((RINGS - 1) * count * 6);
    for ring in 0..RINGS - 1 {
        for i in 0..count {
            let [a, b] = [i, (i + 1) % count].map(|i| (ring * count + i) as u32);
            let (c, d) = (a + count as u32, b + count as u32);
            indices.extend([a, b, c, b, d, c]);
        }
    }
    // Seen from afar, the map is coarser than the first ring, and lower in places: a skirt
    // hangs from the ring, down to the lowest it may be.
    let coarsest = ((COARSEST / stride(data.cells)) as usize + 1).min(count / 2);
    for depth in 0..2 {
        for (i, edge) in edges.iter().enumerate() {
            let beside = (0..=2 * coarsest).map(|k| heights[(i + count - coarsest + k) % count]);
            let low = beside.fold(f32::INFINITY, f32::min) - 0.1;
            let [x, top, z] = positions[i];
            positions.push([x, if depth == 0 { top } else { top.min(low) }, z]);
            // Barely outside, to be painted as what is.
            uvs.push((edge.place / data.size + 0.5 + edge.out * 1e-4).to_array());
            covers.push(covers[i]);
        }
    }
    let skirt = RINGS * count;
    for i in 0..count {
        let [a, b] = [i, (i + 1) % count].map(|i| (skirt + i) as u32);
        let (c, d) = (a + count as u32, b + count as u32);
        indices.extend([a, c, b, b, c, d]);
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(indices))
    .with_computed_smooth_normals();
    if let Some(VertexAttributeValues::Float32x3(normals)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_NORMAL)
    {
        // Steep sides are bare, as on the map.
        for (i, (cover, normal)) in covers.iter_mut().zip(&*normals).take(skirt).enumerate() {
            let part = ((i / count) as f32 / (RINGS - 1) as f32).powf(2.4);
            let steep = smoothstep(0.84, 0.7, normal[1]);
            cover[0] = cover[0].lerp(steep, smoothstep(0.0, 0.08, part));
        }
        // The skirt gets the light of the ground it hangs from.
        for i in skirt..normals.len() {
            normals[i] = normals[i % count];
        }
    }
    mesh.with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, covers)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corners(mesh: &Mesh) -> (Vec<Vec3>, Vec<usize>) {
        let positions = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap();
        (
            positions
                .as_float3()
                .unwrap()
                .iter()
                .map(|p| Vec3::from(*p))
                .collect(),
            mesh.indices().unwrap().iter().collect(),
        )
    }

    #[test]
    fn it_starts_at_the_border_and_faces_the_sky() {
        let data = crate::data::tests::flat(UVec2::new(100, 70));
        let mesh = mesh(&data);
        let (positions, indices) = corners(&mesh);
        // The skirt adds two.
        let count = positions.len() / (RINGS + 2);
        for p in &positions[..count] {
            let gap = data.size * 0.5 - p.xz().abs();
            assert!(gap.min_element().abs() < 1e-3, "{p}");
            assert!((p.y - data.bed_at(p.xz()).max(p.y)).abs() < 1e-3);
        }
        for p in &positions[count..RINGS * count] {
            assert!(!data.contains(p.xz()) && p.is_finite(), "{p}");
        }
        for t in indices.chunks(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| positions[i]);
            assert!((b - a).cross(c - a).y >= -1e-3, "{a} {b} {c}");
        }
    }

    #[test]
    fn its_skirt_hides_a_coarser_map() {
        let mut data = crate::data::tests::flat(UVec2::new(100, 70));
        for (i, h) in data.heights.values.iter_mut().enumerate() {
            *h = ((i * 7919) % 13) as f32;
        }
        let (positions, _) = corners(&mesh(&data));
        let count = positions.len() / (RINGS + 2);
        for i in 0..count {
            let (top, foot) = (
                positions[RINGS * count + i],
                positions[(RINGS + 1) * count + i],
            );
            assert_eq!(top, positions[i]);
            // The lowest there is around, in such an uneven country.
            assert!(foot.xz() == top.xz() && foot.y < 0.0, "{foot}");
        }
    }

    #[test]
    fn blurring_goes_around() {
        assert_eq!(
            blurred(&[3.0, 0.0, 0.0, 0.0, 0.0], 1),
            [1.0, 1.0, 0.0, 0.0, 1.0]
        );
        assert_eq!(blurred(&[1.0, 2.0, 3.0], 0), [1.0, 2.0, 3.0]);
    }
}
