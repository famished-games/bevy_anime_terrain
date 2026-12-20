//! Rain and snow falling around each camera: thousands of streaks and flakes in a box
//! which follows it, hidden by the ground and the trees as anything else.

use bevy::{
    asset::RenderAssetUsages,
    mesh::{MeshVertexBufferLayoutRef, PrimitiveTopology},
    pbr::{MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::render_resource::{
        AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
    },
    shader::ShaderRef,
};

use crate::{AnimeTerrainStyle, material::StyleUniform};

const FALL_SHADER: &str = "embedded://bevy_anime_terrain/shaders/fall.wesl";

/// Streaks of rain, or flakes of snow, in the box.
const DROPS: u32 = 12_000;

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fall {
    Rain,
    Snow,
}

impl Fall {
    pub(crate) const ALL: [Self; 2] = [Self::Rain, Self::Snow];

    fn amount(self, style: &AnimeTerrainStyle) -> f32 {
        match self {
            Self::Rain => style.rain,
            Self::Snow => style.snowfall,
        }
        .clamp(0.0, 1.0)
    }

    /// Mirrors `Fall` in fall.wesl: which, how much, width then height of the box.
    pub(crate) fn uniform(self, style: &AnimeTerrainStyle) -> Vec4 {
        match self {
            Self::Rain => Vec4::new(0.0, self.amount(style), 34.0, 22.0),
            Self::Snow => Vec4::new(1.0, self.amount(style), 30.0, 16.0),
        }
    }

    pub(crate) fn visibility(self, style: &AnimeTerrainStyle) -> Visibility {
        if self.amount(style) > 0.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        }
    }
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub(crate) struct FallMaterial {
    #[uniform(0)]
    pub style: StyleUniform,
    #[uniform(1)]
    pub fall: Vec4,
}

impl Material for FallMaterial {
    fn vertex_shader() -> ShaderRef {
        FALL_SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        FALL_SHADER.into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    // Flakes and streaks are turned toward the camera, whichever way their corners go.
    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

/// A quad for each drop, all at the origin: the vertex shader places them. Each corner
/// holds its side, then the number of its drop.
pub(crate) fn mesh() -> Mesh {
    let mut positions = Vec::with_capacity(DROPS as usize * 6);
    for drop in 0..DROPS {
        let n = drop as f32;
        for [x, y] in [
            [-1.0, -1.0],
            [1.0, -1.0],
            [1.0, 1.0],
            [-1.0, -1.0],
            [1.0, 1.0],
            [-1.0, 1.0],
        ] {
            positions.push([x, y, n]);
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_falls_in_fine_weather() {
        let style = AnimeTerrainStyle::default();
        for fall in Fall::ALL {
            assert_eq!(fall.visibility(&style), Visibility::Hidden);
        }
        let rain = AnimeTerrainStyle {
            rain: 0.5,
            ..default()
        };
        assert_eq!(Fall::Rain.visibility(&rain), Visibility::Inherited);
        assert_eq!(Fall::Snow.visibility(&rain), Visibility::Hidden);
        // Drop numbers stay exact in a float.
        assert!((DROPS as f32) < 16_777_216.0);
    }
}
