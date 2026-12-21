//! The recipe of a terrain: the component, its presets, its heights and its grass.

use std::{fmt, sync::Arc};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    AnimeTerrainStyle, EditGrid, Habitat, Landform, LandformKind, LightShaft, Prop, RoadNetwork,
    RoadPlan, ScatterLayer, SurfaceWeights, TreeDesign, site,
};

/// A function of a position on the terrain, in metres from its centre.
pub type TerrainFunction = Arc<dyn Fn(Vec2) -> f32 + Send + Sync>;

/// A terrain, generated as children of its entity.
///
/// It is built in layers, each one following what is below: `height`, `landforms`,
/// `cliffs`, `sculpt`, then the roads, what covers the ground, the plants and the props.
/// None of them overwrites another, so anything can still be moved or removed.
///
/// Changing this component updates the terrain in the background; the previous one stays
/// meanwhile. Moving a landform or a road, sculpting, painting or changing a layer only
/// builds again what changed. The rest rebuilds everything. [`AnimeTerrainStyle`] holds
/// what can change live, and [`TerrainData`] appears on the entity once it is built.
#[derive(Component, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[require(AnimeTerrainStyle, Transform, Visibility)]
pub struct AnimeTerrain {
    /// Extent along X and Z, in metres.
    pub size: Vec2,
    pub seed: u32,
    pub height: HeightSource,
    /// Shapes placed on it, applied in order.
    pub landforms: Vec<Landform>,
    /// Cuts what is above the water into steep steps of `cliff_height` metres: from 0, as
    /// it is, to 1.
    pub cliffs: f32,
    pub cliff_height: f32,
    /// Height added by hand, in metres.
    pub sculpt: EditGrid<f32>,
    /// Where grass grows, and where the ground is bare.
    pub grass: GrassSource,
    /// No grass on slopes steeper than this, in radians.
    pub max_grass_slope: f32,
    /// Where rock, snow and sand cover the ground.
    pub surfaces: SurfaceRules,
    /// What is painted by hand over these rules: see [`blend_surface`].
    pub paint: EditGrid<SurfaceWeights>,
    /// Floods everything below this height with still water, where nothing grows.
    /// [`TerrainData::height_at`] then returns the surface of the water.
    pub water_level: Option<f32>,
    /// Makes that water a sea: it has waves, and goes on beyond the terrain.
    pub sea: bool,
    /// What grows on the grass.
    pub layers: Vec<ScatterLayer>,
    /// Modern roads. The ground is cut and filled around them, and nothing grows there.
    pub roads: RoadNetwork,
    /// The same, for roads made of points that can be edited. Both can be used together.
    pub road_plan: RoadPlan,
    /// Objects placed one by one.
    pub props: Vec<Prop>,
    /// Shafts of sunlight placed one by one, which come down from wherever the sun is.
    pub light_shafts: Vec<LightShaft>,

    /// Size and height, in metres, of the lumps painted in the grass by the shading.
    /// They only exist in the normals: the ground itself stays smooth.
    pub relief_size: f32,
    pub relief_height: f32,
    /// How much of that relief also shows on bare ground, from 0 to 1.
    pub bare_relief: f32,
    /// Size of the patches of the two grass colours.
    pub color_patch_size: f32,

    /// Size of a ground quad.
    pub cell_size: f32,
    /// Size of a texel of the grass mask and of the shading, in metres. Enlarged if
    /// needed so that the texture stays within 4096 texels.
    pub map_texel: f32,
    /// Size of the tiles of plants, used for culling and level of detail.
    pub chunk_size: f32,
    pub ground_casts_shadows: bool,
}

impl Default for AnimeTerrain {
    fn default() -> Self {
        Self {
            size: Vec2::splat(100.0),
            seed: 1,
            height: HeightSource::Hills {
                amplitude: 7.0,
                wavelength: 45.0,
            },
            landforms: Vec::new(),
            cliffs: 0.0,
            cliff_height: 9.0,
            sculpt: EditGrid::new(1.0),
            grass: GrassSource::Paths {
                width: 2.6,
                spacing: 38.0,
            },
            max_grass_slope: 0.85,
            surfaces: SurfaceRules::default(),
            paint: EditGrid::new(0.5),
            water_level: None,
            sea: false,
            layers: vec![ScatterLayer::grass(), ScatterLayer::flowers()],
            roads: RoadNetwork::default(),
            road_plan: RoadPlan::default(),
            props: Vec::new(),
            light_shafts: Vec::new(),
            relief_size: 6.5,
            relief_height: 1.6,
            bare_relief: 0.0,
            color_patch_size: 13.0,
            cell_size: 0.5,
            map_texel: 0.2,
            chunk_size: 10.0,
            ground_casts_shadows: false,
        }
    }
}

impl AnimeTerrain {
    /// Height of the ground at a point before the roads cut and fill it. Nothing has to be
    /// built for that. Images count as flat.
    pub fn ground_height(&self, p: Vec2) -> f32 {
        site::Site::new(self, None, None).natural(p)
    }

    /// A sea of red poppies. Goes with [`AnimeTerrainStyle::poppies`].
    pub fn poppy_field() -> Self {
        Self {
            height: HeightSource::Hills {
                amplitude: 5.0,
                wavelength: 55.0,
            },
            grass: GrassSource::Paths {
                width: 1.7,
                spacing: 62.0,
            },
            layers: vec![
                ScatterLayer {
                    density: 12.0,
                    ..ScatterLayer::grass()
                },
                ScatterLayer::poppies(),
            ],
            relief_size: 8.0,
            ..Self::default()
        }
    }

    /// Cliffs, snowy peaks and pine forests. Goes with [`AnimeTerrainStyle::alpine`].
    pub fn mountains() -> Self {
        Self {
            size: Vec2::splat(600.0),
            height: HeightSource::Mountains {
                amplitude: 130.0,
                wavelength: 260.0,
            },
            // Whatever the seed, there are summits to look at.
            landforms: vec![
                Landform {
                    radius: 150.0,
                    height: 105.0,
                    ..Landform::new(LandformKind::Mountain, Vec2::new(-90.0, -150.0))
                },
                Landform {
                    height: 75.0,
                    seed: 5,
                    ..Landform::new(LandformKind::Mountain, Vec2::new(150.0, -60.0))
                },
            ],
            cliffs: 0.55,
            cliff_height: 14.0,
            grass: GrassSource::Paths {
                width: 2.4,
                spacing: 90.0,
            },
            max_grass_slope: 0.8,
            surfaces: SurfaceRules {
                rock_slope: Some(0.72),
                snow_line: Some(62.0),
                beach: 0.0,
            },
            layers: vec![
                ScatterLayer::grass(),
                ScatterLayer::flowers(),
                ScatterLayer {
                    habitat: Habitat::Grass,
                    ..ScatterLayer::spruces()
                },
                ScatterLayer {
                    habitat: Habitat::Snow,
                    density: 0.012,
                    ..ScatterLayer::snowy_pines()
                },
                ScatterLayer::rocks(),
            ],
            cell_size: 1.0,
            map_texel: 0.3,
            chunk_size: 12.0,
            ..Self::default()
        }
    }

    /// Islands with beaches and cliffs in the open sea. Goes with
    /// [`AnimeTerrainStyle::coast`].
    pub fn islands() -> Self {
        Self {
            size: Vec2::splat(500.0),
            height: HeightSource::Islands {
                amplitude: 34.0,
                wavelength: 190.0,
            },
            cliffs: 0.5,
            cliff_height: 8.0,
            grass: GrassSource::Paths {
                width: 2.2,
                spacing: 70.0,
            },
            surfaces: SurfaceRules {
                rock_slope: Some(0.75),
                snow_line: None,
                beach: 1.6,
            },
            water_level: Some(0.0),
            sea: true,
            layers: vec![
                ScatterLayer::grass(),
                ScatterLayer::flowers(),
                ScatterLayer {
                    habitat: Habitat::Grass,
                    ..ScatterLayer::tree(TreeDesign::default())
                },
                ScatterLayer {
                    density: 0.012,
                    ..ScatterLayer::rocks()
                },
            ],
            cell_size: 0.8,
            map_texel: 0.25,
            chunk_size: 12.0,
            ..Self::default()
        }
    }

    /// Hills under the snow. Goes with [`AnimeTerrainStyle::winter`].
    pub fn winter() -> Self {
        Self {
            size: Vec2::splat(200.0),
            height: HeightSource::Hills {
                amplitude: 10.0,
                wavelength: 70.0,
            },
            grass: GrassSource::Everywhere,
            surfaces: SurfaceRules {
                rock_slope: Some(0.7),
                snow_line: Some(-6.0),
                beach: 0.0,
            },
            layers: vec![
                ScatterLayer {
                    density: 12.0,
                    height: 0.34,
                    ..ScatterLayer::grass()
                },
                ScatterLayer {
                    coverage: 0.45,
                    patch_size: 30.0,
                    ..ScatterLayer::snowy_pines()
                },
                ScatterLayer::rocks(),
            ],
            bare_relief: 0.5,
            ..Self::default()
        }
    }

    /// Mud, flooded shell holes, trenches, torn trees and barbed wire. Goes with
    /// [`AnimeTerrainStyle::battlefield`].
    pub fn battlefield() -> Self {
        Self {
            height: HeightSource::Battlefield {
                amplitude: 1.6,
                wavelength: 40.0,
                crater_radius: 4.2,
                trench_depth: 1.9,
                trench_spacing: 60.0,
            },
            grass: GrassSource::Patches {
                coverage: 0.3,
                size: 9.0,
            },
            max_grass_slope: 0.45,
            water_level: Some(-1.0),
            layers: vec![
                ScatterLayer {
                    density: 16.0,
                    height: 0.34,
                    width: 0.5,
                    size_variation: 0.5,
                    ..ScatterLayer::grass()
                },
                ScatterLayer::dead_trees(),
                ScatterLayer::barbed_wire(),
                // The few that came back.
                ScatterLayer {
                    density: 0.5,
                    coverage: 0.22,
                    patch_size: 6.0,
                    height: 0.5,
                    width: 0.6,
                    ..ScatterLayer::poppies()
                },
            ],
            relief_size: 2.6,
            relief_height: 0.5,
            bare_relief: 0.8,
            cell_size: 0.35,
            map_texel: 0.13,
            ..Self::default()
        }
    }
}

/// Rules that cover the ground from its shape. See [`Surface`] to paint over them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SurfaceRules {
    /// Bare rock on the slopes steeper than this, in radians.
    pub rock_slope: Option<f32>,
    /// Snow above this height, in metres, except on the steepest slopes.
    pub snow_line: Option<f32>,
    /// Height of the beaches above the water, in metres.
    pub beach: f32,
}

impl SurfaceRules {
    pub(crate) fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub enum HeightSource {
    Flat,
    Hills {
        amplitude: f32,
        wavelength: f32,
    },
    /// Ranges of sharp ridges, up to about `amplitude`, and their valleys.
    Mountains {
        amplitude: f32,
        wavelength: f32,
    },
    /// Land that rises from [`AnimeTerrain::water_level`], always under it at the border.
    Islands {
        amplitude: f32,
        wavelength: f32,
    },
    /// Low hills torn by shell holes of all sizes, up to `crater_radius`, and crossed
    /// by winding trenches (none if `trench_depth` is 0). All in metres.
    Battlefield {
        amplitude: f32,
        wavelength: f32,
        crater_radius: f32,
        trench_depth: f32,
        trench_spacing: f32,
    },
    /// Red channel of an image stretched over the terrain, 0 to 1, times `amplitude`.
    /// Use a 16-bit or float image: 8 bits make visible steps. Cannot be saved.
    #[serde(skip)]
    Image {
        image: Handle<Image>,
        amplitude: f32,
    },
    /// Any function returning a height in metres. Cannot be saved.
    #[serde(skip)]
    Function(TerrainFunction),
}

#[derive(Clone, Serialize, Deserialize)]
pub enum GrassSource {
    Nowhere,
    Everywhere,
    /// Grass crossed by winding paths. Both values are in metres.
    Paths {
        width: f32,
        spacing: f32,
    },
    /// Bare ground with patches of grass of about `size` metres.
    Patches {
        coverage: f32,
        size: f32,
    },
    /// Red channel of an image stretched over the terrain: white is grass. Cannot be saved.
    #[serde(skip)]
    Image(Handle<Image>),
    /// Any function returning 0 (bare) to 1 (grass). Cannot be saved.
    #[serde(skip)]
    Function(TerrainFunction),
}

impl PartialEq for HeightSource {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Flat, Self::Flat) => true,
            (
                Self::Hills {
                    amplitude: a,
                    wavelength: b,
                },
                Self::Hills {
                    amplitude: c,
                    wavelength: d,
                },
            )
            | (
                Self::Mountains {
                    amplitude: a,
                    wavelength: b,
                },
                Self::Mountains {
                    amplitude: c,
                    wavelength: d,
                },
            )
            | (
                Self::Islands {
                    amplitude: a,
                    wavelength: b,
                },
                Self::Islands {
                    amplitude: c,
                    wavelength: d,
                },
            ) => (a, b) == (c, d),
            (
                Self::Battlefield {
                    amplitude: a,
                    wavelength: b,
                    crater_radius: c,
                    trench_depth: d,
                    trench_spacing: e,
                },
                Self::Battlefield {
                    amplitude,
                    wavelength,
                    crater_radius,
                    trench_depth,
                    trench_spacing,
                },
            ) => {
                (a, b, c, d, e)
                    == (
                        amplitude,
                        wavelength,
                        crater_radius,
                        trench_depth,
                        trench_spacing,
                    )
            }
            (
                Self::Image {
                    image: a,
                    amplitude: b,
                },
                Self::Image {
                    image: c,
                    amplitude: d,
                },
            ) => (a, b) == (c, d),
            (Self::Function(a), Self::Function(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl PartialEq for GrassSource {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Nowhere, Self::Nowhere) | (Self::Everywhere, Self::Everywhere) => true,
            (
                Self::Paths {
                    width: a,
                    spacing: b,
                },
                Self::Paths {
                    width: c,
                    spacing: d,
                },
            )
            | (
                Self::Patches {
                    coverage: a,
                    size: b,
                },
                Self::Patches {
                    coverage: c,
                    size: d,
                },
            ) => (a, b) == (c, d),
            (Self::Image(a), Self::Image(b)) => a == b,
            (Self::Function(a), Self::Function(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl fmt::Debug for HeightSource {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::Flat => "Flat",
            Self::Hills { .. } => "Hills",
            Self::Mountains { .. } => "Mountains",
            Self::Islands { .. } => "Islands",
            Self::Battlefield { .. } => "Battlefield",
            Self::Image { .. } => "Image",
            Self::Function(_) => "Function",
        })
    }
}

impl fmt::Debug for GrassSource {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::Nowhere => "Nowhere",
            Self::Everywhere => "Everywhere",
            Self::Paths { .. } => "Paths",
            Self::Patches { .. } => "Patches",
            Self::Image(_) => "Image",
            Self::Function(_) => "Function",
        })
    }
}
