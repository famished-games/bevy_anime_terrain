//! Snow packed into something: snowballs, snowmen.

use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};

use crate::{
    AnimeTerrainStyle, TerrainArt, TerrainData, TerrainView, material::StyleUniform, noise::random,
};

const SHADER: &str = "embedded://bevy_anime_terrain/shaders/packed_snow.wesl";

/// Snow painted as that of the ground, for what is made of it: see [`snowball_mesh`]. Make it
/// again when the style changes.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct PackedSnowMaterial {
    #[uniform(0)]
    style: StyleUniform,
    #[texture(1)]
    #[sampler(2)]
    paint: Handle<Image>,
}

impl PackedSnowMaterial {
    /// `style` and `data` are those of the terrain, `art` is a resource.
    pub fn new(style: &AnimeTerrainStyle, data: &TerrainData, art: &TerrainArt) -> Self {
        Self {
            style: StyleUniform::new(style, data, TerrainView::default()),
            paint: art.paint.clone(),
        }
    }
}

impl Material for PackedSnowMaterial {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
}

/// A ball of snow packed by hand, about 1 m in radius: flattened here and there, never twice
/// the same. Scale it to the size you need.
pub fn snowball_mesh(seed: u32) -> Mesh {
    // Each press of the hands flattens a side: which way, and how far from the middle.
    let presses: Vec<(Vec3, f32)> = (0..17)
        .map(|i| {
            let y = 1.0 - (i as f32 + 0.5) / 17.0 * 2.0;
            let turn = i as f32 * 2.4 + random(i, 0, seed) * 1.3;
            let ring = (1.0 - y * y).sqrt();
            let way = Vec3::new(turn.cos() * ring, y, turn.sin() * ring);
            let aside = Vec3::new(random(i, 1, seed), random(i, 2, seed), random(i, 3, seed)) - 0.5;
            (
                (way + aside * 0.5).normalize(),
                0.74 + 0.26 * random(i, 4, seed),
            )
        })
        .collect();
    // The nearest side, with worn edges.
    let surface = |way: Vec3| {
        const SHARPNESS: f32 = 22.0;
        let sum: f32 = presses
            .iter()
            .map(|(side, far)| (SHARPNESS * way.dot(*side) / far).exp())
            .sum();
        way * (SHARPNESS / sum.ln()).min(1.1)
    };
    // The faces of a cube, blown into a ball.
    const CUTS: u32 = 14;
    let (mut positions, mut normals, mut indices) = (Vec::new(), Vec::new(), Vec::new());
    for axis in [Vec3::X, Vec3::Y, Vec3::Z, -Vec3::X, -Vec3::Y, -Vec3::Z] {
        let (right, up) = axis.any_orthonormal_pair();
        let first = positions.len() as u32;
        for i in 0..(CUTS + 1) * (CUTS + 1) {
            let on_face = |k: u32| (k as f32 / CUTS as f32 * 2.0 - 1.0) * 0.785;
            let (x, y) = (on_face(i % (CUTS + 1)).tan(), on_face(i / (CUTS + 1)).tan());
            let way = (axis + right * x + up * y).normalize();
            let (a, b) = way.any_orthonormal_pair();
            let slope = |v: Vec3| {
                surface((way + v * 0.02).normalize()) - surface((way - v * 0.02).normalize())
            };
            let normal = slope(a).cross(slope(b)).normalize();
            positions.push(surface(way));
            normals.push(if normal.dot(way) < 0.0 {
                -normal
            } else {
                normal
            });
        }
        let outward = right.cross(up).dot(axis) > 0.0;
        for (x, y) in (0..CUTS).flat_map(|y| (0..CUTS).map(move |x| (x, y))) {
            let a = first + y * (CUTS + 1) + x;
            let (b, c, d) = (a + 1, a + CUTS + 2, a + CUTS + 1);
            indices.extend(if outward {
                [a, b, c, a, c, d]
            } else {
                [a, c, b, a, d, c]
            });
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_indices(Indices::U32(indices))
}

#[cfg(test)]
mod tests {
    use bevy::mesh::VertexAttributeValues;

    use super::*;

    #[test]
    fn snowballs_are_uneven_closed_and_face_outwards() {
        for seed in 0..20 {
            let mesh = snowball_mesh(seed);
            let Some(VertexAttributeValues::Float32x3(points)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!("no positions");
            };
            let radii = || points.iter().map(|p| Vec3::from(*p).length());
            let (low, high) = (radii().fold(9.0, f32::min), radii().fold(0.0, f32::max));
            assert!(
                low > 0.62 && high < 1.15 && high - low > 0.08,
                "{low} {high}"
            );
            let indices: Vec<_> = mesh.indices().unwrap().iter().collect();
            for triangle in indices.chunks(3) {
                let [a, b, c] = [0, 1, 2].map(|i| Vec3::from(points[triangle[i]]));
                assert!((b - a).cross(c - a).dot(a) > 0.0);
            }
        }
    }
}
