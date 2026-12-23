//! The sky: a gradient, and painted clouds lit by the sun of the game.

use bevy::{
    asset::RenderAssetUsages, mesh::PrimitiveTopology, prelude::*,
    render::render_resource::AsBindGroup, shader::ShaderRef,
};

use crate::{AnimeTerrainStyle, material::StyleUniform};

const SKY_SHADER: &str = "embedded://bevy_anime_terrain/shaders/sky.wesl";

/// On the sky of a terrain.
#[derive(Component)]
pub(crate) struct Sky;

/// A transparent sky is none at all.
pub(crate) fn visibility(style: &AnimeTerrainStyle) -> Visibility {
    if style.sky.alpha() >= 0.5 {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    }
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub(crate) struct SkyMaterial {
    #[uniform(0)]
    pub style: StyleUniform,
    #[texture(1)]
    #[sampler(2)]
    pub clouds: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    pub paint: Handle<Image>,
    #[texture(5)]
    #[sampler(6)]
    pub horizon: Handle<Image>,
}

impl Material for SkyMaterial {
    fn vertex_shader() -> ShaderRef {
        SKY_SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SKY_SHADER.into()
    }

    // After the opaque meshes, as the ground: only where nothing hides it.
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Mask(0.5)
    }

    // Its triangle is in clip space: drawn as a mesh, it would stand near the origin and
    // hide the ground from the depth prepass.
    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }
}

/// A triangle larger than the screen, already in clip space.
pub(crate) fn mesh() -> Mesh {
    let corners = vec![[-1.0, -1.0, 0.0], [3.0, -1.0, 0.0], [-1.0, 3.0, 0.0]];
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, corners)
}
