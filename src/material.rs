//! The material of the ground, and the uniforms it shares with the plants.

use bevy::{
    mesh::MeshVertexBufferLayoutRef,
    pbr::{MaterialPipeline, MaterialPipelineKey},
    prelude::*,
    render::render_resource::{
        AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
    },
    shader::ShaderRef,
};

use crate::{
    AnimeTerrainStyle, Habitat, PlantMesh, ScatterLayer, Shading, TerrainData,
    horizon::Horizon,
    inspect::{TerrainView, TriangleKey},
    plants::{Distances, PlantShape},
    roads::{MOUTH, Portal, RoadMap},
};

const GROUND_SHADER: &str = "embedded://bevy_anime_terrain/shaders/ground.wesl";

/// An [`AnimeTerrainStyle`] as the shaders read it. A material of your own, given one, can
/// have the light and the colours of the terrain: in its shader, import `Style` and what you
/// need from `bevy_anime_terrain::shaders::common`. Make it again when the style changes.
///
/// Mirrors `Style` in common.wesl.
#[derive(ShaderType, Clone, Debug, Default)]
pub struct StyleUniform {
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
    shallow_water: Vec4,
    foam: Vec4,
    rock_a: Vec4,
    rock_b: Vec4,
    rock_shadow: Vec4,
    snow: Vec4,
    snow_shadow: Vec4,
    sand: Vec4,
    sand_shadow: Vec4,
    sky: Vec4,
    horizon: Vec4,
    light: Vec4,
    weather: Vec4,
    cover: Vec4,
    moon: Vec4,
}

pub(crate) fn linear(color: Color) -> Vec4 {
    color.to_linear().to_vec4()
}

impl StyleUniform {
    pub fn new(s: &AnimeTerrainStyle, data: &TerrainData, view: TerrainView) -> Self {
        let wind = s.wind_direction.normalize_or(Vec2::X);
        Self {
            grass_a: linear(s.grass[0]),
            grass_b: linear(s.grass[1]),
            grass_shadow: linear(s.grass_shadow),
            grass_highlight: linear(s.grass_highlight),
            dirt_a: linear(s.dirt[0]),
            dirt_b: linear(s.dirt[1]),
            dirt_shadow: linear(s.dirt_shadow),
            // Then whether there is a sky.
            haze: linear(s.haze).truncate().extend(s.sky.alpha()),
            cel: Vec4::new(
                s.shadow_threshold,
                s.highlight_threshold,
                s.softness,
                s.brush,
            ),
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
            wet: Vec4::new(
                s.wetness.max(s.rain.clamp(0.0, 1.0) * 0.85),
                data.water_level.unwrap_or(-1e9),
                data.far_distance,
                f32::from(data.sea),
            ),
            far_tint: data.far_tint,
            asphalt: linear(s.asphalt),
            asphalt_shadow: linear(s.asphalt_shadow),
            road_lines: linear(s.road_lines),
            sidewalk: linear(s.sidewalk),
            shallow_water: linear(s.shallow_water),
            foam: linear(s.foam),
            rock_a: linear(s.rock[0]),
            rock_b: linear(s.rock[1]),
            rock_shadow: linear(s.rock_shadow),
            snow: linear(s.snow),
            snow_shadow: linear(s.snow_shadow),
            sand: linear(s.sand),
            sand_shadow: linear(s.sand_shadow),
            sky: linear(s.sky)
                .truncate()
                .extend(s.clouds.clamp(0.0, 1.0).max(s.overcast())),
            horizon: Vec4::new(
                if s.horizon == Horizon::None {
                    0.0
                } else {
                    s.horizon_height.max(0.0)
                },
                f32::from(s.horizon == Horizon::Islands),
                f32::from(s.horizon == Horizon::SnowyMountains),
                view as u32 as f32,
            ),
            light: Vec4::new(
                s.lowness(),
                s.shade_light,
                s.backlight,
                s.warmth.clamp(0.0, 1.0),
            ),
            weather: Vec4::new(
                s.night(),
                s.rain.clamp(0.0, 1.0),
                s.snowfall.clamp(0.0, 1.0),
                s.storm.clamp(0.0, 1.0),
            ),
            cover: Vec4::new(
                s.snow_cover.clamp(0.0, 1.0),
                s.overcast(),
                s.gustiness(),
                0.0,
            ),
            moon: Vec4::new(f32::from(s.moon_up()), 1.0 - s.direct_light(), 0.0, 0.0),
        }
    }

    /// Whether the shaders must know the triangles.
    pub(crate) fn triangles(&self) -> bool {
        self.horizon.w == TerrainView::Wireframe as u32 as f32
            || self.horizon.w == TerrainView::Triangles as u32 as f32
    }
}

/// Most mouths of tunnels that open the ground.
pub(crate) const PORTALS: usize = 16;

/// Mirrors `Portals` in ground.wesl: where the ground opens into the mouth of a tunnel.
#[derive(ShaderType, Clone, Debug, Default)]
pub(crate) struct PortalUniform {
    count: UVec4,
    /// Two for each: centre of the road at the mouth, half width; direction into the
    /// tunnel (xy), height above the road, depth.
    boxes: [Vec4; 32],
}

impl PortalUniform {
    /// Where the ground opens, at most: around which point, and how far.
    pub(crate) fn reach(portal: &Portal) -> (Vec2, f32) {
        let depth = MOUTH + 2.5;
        (portal.center.xz(), depth.hypot(portal.half_width + 0.1))
    }

    pub(crate) fn new(roads: Option<&RoadMap>) -> Self {
        let mut uniform = Self::default();
        let portals = roads.into_iter().flat_map(|roads| &roads.portals);
        for (i, portal) in portals.take(PORTALS).enumerate() {
            uniform.boxes[2 * i] = portal.center.extend(portal.half_width + 0.1);
            uniform.boxes[2 * i + 1] = Vec4::new(
                portal.inward.x,
                portal.inward.y,
                portal.wall + portal.rise + 0.3,
                MOUTH + 2.5,
            );
            uniform.count.x = i as u32 + 1;
        }
        uniform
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
    surfaces: Vec4,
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
        let on = |habitats: [Habitat; 2]| {
            f32::from(layer.habitat == Habitat::Anywhere || habitats.contains(&layer.habitat))
        };
        Self {
            tints: layer.tints.map(linear),
            center: linear(layer.center),
            shape: Vec4::new(layer.height, layer.width, 0.0, 0.0),
            misc: Vec4::new(
                plants_per_chunk as f32,
                layer.wind_response,
                f32::from(layer.shading == Shading::Relief),
                match (layer.shading, &layer.mesh) {
                    (Shading::Faceted, PlantMesh::Rock) => 2.0,
                    (Shading::Faceted, _) => 1.0,
                    _ => 0.0,
                },
            ),
            habitat: Vec4::new(
                on([Habitat::Grass, Habitat::Soil]),
                on([Habitat::BareGround, Habitat::Soil]),
                mesh.radius,
                mesh.height,
            ),
            surfaces: Vec4::new(
                on([Habitat::Rock, Habitat::Rock]),
                on([Habitat::Snow, Habitat::Soil]),
                on([Habitat::Sand, Habitat::BareGround]),
                f32::from(layer.casts_shadows()),
            ),
            scatter: Vec4::new(
                0.6 / layer.density.max(0.01).sqrt(),
                layer.size_variation.clamp(0.0, 0.95),
                0.0,
                chunks.y as f32,
            ),
            grid: UVec4::new(chunks.x, seed, cells.x, cells.y),
            clock: Vec4::ZERO,
        }
    }

    pub(crate) fn casts_shadows(&self) -> bool {
        self.surfaces.w > 0.5
    }

    /// What changes from one frame to the next, or with the quality.
    pub(crate) fn set(&mut self, seconds: f32, distances: &Distances) {
        self.clock.x = seconds;
        (self.shape.z, self.shape.w) = (distances.full_density, distances.min_density);
        self.scatter.z = distances.end;
    }
}

/// What the shader of a ground must do besides painting it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, bytemuck::Pod, bytemuck::Zeroable)]
pub struct GroundKey {
    triangles: TriangleKey,
    /// 1 where tunnels open it.
    mouths: u32,
}

/// Material of the ground.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
#[bind_group_data(GroundKey)]
pub struct GroundMaterial {
    #[uniform(0)]
    pub(crate) style: StyleUniform,
    #[texture(1)]
    #[sampler(2)]
    pub(crate) map: Handle<Image>,
    #[texture(3)]
    pub(crate) surfaces: Handle<Image>,
    /// See [`TerrainArt`](crate::TerrainArt).
    #[texture(4)]
    #[sampler(5)]
    pub(crate) paint: Handle<Image>,
    #[texture(6)]
    #[sampler(7)]
    pub(crate) rock: Handle<Image>,
    #[uniform(8)]
    pub(crate) portals: PortalUniform,
    /// See broad.rs.
    #[texture(9)]
    pub(crate) broad: Handle<Image>,
    /// See `SnowTracks::window` in snow.rs.
    #[uniform(10)]
    pub(crate) window: Vec4,
    /// How deep the snow is pressed, and how much of it is thrown up.
    #[texture(11)]
    #[sampler(12)]
    pub(crate) tracks: Option<Handle<Image>>,
}

impl From<&GroundMaterial> for GroundKey {
    fn from(material: &GroundMaterial) -> Self {
        Self {
            triangles: TriangleKey::new(material.style.triangles()),
            mouths: u32::from(material.portals.count.x > 0),
        }
    }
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

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        let GroundKey { triangles, mouths } = key.bind_group_data;
        triangles.specialize(descriptor);
        if mouths == 1
            && let Some(fragment) = &mut descriptor.fragment
        {
            fragment.shader_defs.push("MOUTHS".into());
        }
        Ok(())
    }
}
