//! The material of the ground, and the uniforms it shares with the plants.

use bevy::{
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
};

use crate::{plants::PlantShape, AnimeTerrainStyle, Habitat, ScatterLayer, Shading, TerrainData};

const GROUND_SHADER: &str = "embedded://bevy_anime_terrain/shaders/ground.wesl";

/// Mirrors `Style` in common.wesl.
#[derive(ShaderType, Clone, Debug, Default)]
pub(crate) struct StyleUniform {
    grass_a: Vec4,
    grass_b: Vec4,
    grass_shadow: Vec4,
    grass_highlight: Vec4,
    dirt_a: Vec4,
    dirt_b: Vec4,
    dirt_shadow: Vec4,
    haze: Vec4,
    cel: Vec4,
    wind: Vec4,
    wind_detail: Vec4,
    extent: Vec4,
    water: Vec4,
    wet: Vec4,
    far_tint: Vec4,
    asphalt: Vec4,
    asphalt_shadow: Vec4,
    road_lines: Vec4,
    sidewalk: Vec4,
}

pub(crate) fn linear(color: Color) -> Vec4 {
    color.to_linear().to_vec4()
}

impl StyleUniform {
    pub(crate) fn new(s: &AnimeTerrainStyle, data: &TerrainData) -> Self {
        let wind = s.wind_direction.normalize_or(Vec2::X);
        Self {
            grass_a: linear(s.grass[0]),
            grass_b: linear(s.grass[1]),
            grass_shadow: linear(s.grass_shadow),
            grass_highlight: linear(s.grass_highlight),
            dirt_a: linear(s.dirt[0]),
            dirt_b: linear(s.dirt[1]),
            dirt_shadow: linear(s.dirt_shadow),
            haze: linear(s.haze),
            cel: Vec4::new(s.shadow_threshold, s.highlight_threshold, s.softness, s.brush),
            wind: Vec4::new(wind.x, wind.y, s.wind_strength, s.wind_speed),
            wind_detail: Vec4::new(
                s.wind_wavelength.max(0.01),
                s.wind_flutter,
                s.wind_shade,
                s.root_darkening,
            ),
            extent: Vec4::new(
                data.size.x,
                data.size.y,
                s.haze_range.x,
                s.haze_range.y.max(s.haze_range.x + 0.01),
            ),
            water: linear(s.water),
            wet: Vec4::new(s.wetness, data.water_level.unwrap_or(-1e9), data.far_distance, 0.0),
            far_tint: data.far_tint,
            asphalt: linear(s.asphalt),
            asphalt_shadow: linear(s.asphalt_shadow),
            road_lines: linear(s.road_lines),
            sidewalk: linear(s.sidewalk),
        }
    }
}

/// Mirrors `Layer` in plant_field.wesl.
#[derive(ShaderType, Clone, Debug, Default)]
pub(crate) struct LayerUniform {
    tints: [Vec4; 3],
    center: Vec4,
    shape: Vec4,
    misc: Vec4,
    habitat: Vec4,
    scatter: Vec4,
    grid: UVec4,
    clock: Vec4,
}

impl LayerUniform {
    pub(crate) fn new(
        layer: &ScatterLayer,
        plants_per_chunk: u32,
        chunks: UVec2,
        cells: UVec2,
        seed: u32,
        mesh: &PlantShape,
    ) -> Self {
        Self {
            tints: layer.tints.map(linear),
            center: linear(layer.center),
            shape: Vec4::new(
                layer.height,
                layer.width,
                layer.full_density_distance.max(0.01),
                layer.min_density.clamp(0.01, 1.0),
            ),
            misc: Vec4::new(
                plants_per_chunk as f32,
                layer.wind_response,
                f32::from(layer.shading == Shading::Relief),
                f32::from(layer.shading == Shading::Faceted),
            ),
            habitat: Vec4::new(
                f32::from(layer.habitat != Habitat::BareGround),
                f32::from(layer.habitat != Habitat::Grass),
                mesh.radius,
                mesh.height,
            ),
            scatter: Vec4::new(
                0.6 / layer.density.max(0.01).sqrt(),
                layer.size_variation.clamp(0.0, 0.95),
                layer.max_distance.max(0.01),
                chunks.y as f32,
            ),
            grid: UVec4::new(chunks.x, seed, cells.x, cells.y),
            clock: Vec4::ZERO,
        }
    }

    pub(crate) fn set_time(&mut self, seconds: f32) {
        self.clock.x = seconds;
    }
}

/// Material of the ground.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct GroundMaterial {
    #[uniform(0)]
    pub(crate) style: StyleUniform,
    #[texture(1)]
    #[sampler(2)]
    pub(crate) map: Handle<Image>,
}

impl Material for GroundMaterial {
    fn fragment_shader() -> ShaderRef {
        GROUND_SHADER.into()
    }

    // Opaque all the same, but drawn after the opaque meshes, hence after the plants:
    // what they hide, most of it, is then not shaded at all.
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Mask(0.5)
    }
}
