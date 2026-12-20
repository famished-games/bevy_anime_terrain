//! Everything that can change while the game runs without rebuilding the terrain.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::Horizon;

/// Colours, cel shading, wind and haze of an [`AnimeTerrain`](crate::AnimeTerrain).
#[derive(Component, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AnimeTerrainStyle {
    /// The two base greens, mixed by a large-scale noise.
    pub grass: [Color; 2],
    pub grass_shadow: Color,
    pub grass_highlight: Color,
    /// The two base colours of the bare ground.
    pub dirt: [Color; 2],
    pub dirt_shadow: Color,
    /// Glints of the sky on bare ground: 0 for dry sand, 1 for soaked mud.
    pub wetness: f32,
    /// Colour of the water, where [`AnimeTerrain::water_level`](crate::AnimeTerrain)
    /// is set. It reflects the haze.
    pub water: Color,
    /// Colour of the sea over a shallow bed, and of its waves.
    pub shallow_water: Color,
    pub foam: Color,

    /// The two tones of the cliffs.
    pub rock: [Color; 2],
    pub rock_shadow: Color,
    pub snow: Color,
    pub snow_shadow: Color,
    pub sand: Color,
    pub sand_shadow: Color,

    pub asphalt: Color,
    pub asphalt_shadow: Color,
    /// Paint of the roads.
    pub road_lines: Color,
    pub sidewalk: Color,

    /// Where light turns into shadow. Flat ground is always at 0.5, whatever the
    /// height of the sun, so shadows stay balanced.
    pub shadow_threshold: f32,
    /// Where light turns into highlight.
    pub highlight_threshold: f32,
    /// Width of both transitions: 0 is a hard cel edge.
    pub softness: f32,
    /// Random offset of each tuft, which makes shadow edges look like brush strokes.
    pub brush: f32,
    /// How much darker the root of a blade is than its tip.
    pub root_darkening: f32,

    /// Where the sun is, in degrees: around, then above the horizon. For a
    /// [`StyledSun`](crate::StyledSun). Below 0, night falls, and the moon rises opposite.
    pub sun: Vec2,
    /// How golden the light gets as the sun goes down: 0 for a sun that stays white.
    pub warmth: f32,
    /// How much light of the sky gets into the shadows: 0 for plain dark tones.
    pub shade_light: f32,
    /// How much the grass and the leaves let the sun through, seen against it.
    pub backlight: f32,
    /// Halo around what is bright, for a [`StyledView`](crate::StyledView).
    pub glow: f32,
    /// Rays of the sun between what hides it, for a [`StyledView`](crate::StyledView).
    pub rays: f32,

    /// Direction the wind blows to, on the XZ plane.
    pub wind_direction: Vec2,
    /// Sideways bend of a tip, as a fraction of the blade height.
    pub wind_strength: f32,
    /// Speed of the wind waves, in metres per second.
    pub wind_speed: f32,
    /// Length of a wind wave, in metres.
    pub wind_wavelength: f32,
    /// Small, fast trembling of each tuft.
    pub wind_flutter: f32,
    /// How much a passing wave darkens the grass.
    pub wind_shade: f32,
    /// Gusts sweeping across the fields and laying the grass down, from 0 to 1. A storm
    /// brings them too.
    pub gusts: f32,

    /// Colour the terrain fades to in the distance; match it to your sky.
    pub haze: Color,
    /// Distances at which the haze starts and is complete.
    pub haze_range: Vec2,
    /// Colour of the sky overhead; it fades to `haze` at the horizon. Transparent for no
    /// sky at all: the `ClearColor`, or a sky of your own, then shows.
    pub sky: Color,
    /// How many clouds there are, from 0 to 1. Their shadows drift over the ground.
    pub clouds: f32,
    /// What is seen beyond the edges of the map, in the haze.
    pub horizon: Horizon,
    /// How high it stands: 1 as painted.
    pub horizon_height: f32,
    /// Whether the ground goes on beyond the map, down to the mist. Only to be looked at,
    /// and only if there is a horizon and no sea.
    pub surroundings: bool,

    /// How hard it rains, from 0 to 1. The sky clouds over and the ground gets wet.
    pub rain: f32,
    /// How much snow falls, from 0 to 1.
    pub snowfall: f32,
    /// Snow lying on the ground and on the plants, from 0 to 1.
    pub snow_cover: f32,
    /// Lightning, from 0 to 1. Brings gusts, and slants the rain.
    pub storm: f32,
}

impl Default for AnimeTerrainStyle {
    fn default() -> Self {
        Self::meadow()
    }
}

impl AnimeTerrainStyle {
    /// Saturated greens and a sand path.
    pub fn meadow() -> Self {
        Self {
            grass: [
                Color::srgb_u8(0x3F, 0x9A, 0x3C),
                Color::srgb_u8(0x78, 0xBE, 0x26),
            ],
            grass_shadow: Color::srgb_u8(0x14, 0x63, 0x3A),
            grass_highlight: Color::srgb_u8(0x9F, 0xD8, 0x32),
            dirt: [
                Color::srgb_u8(0xCF, 0xC5, 0x92),
                Color::srgb_u8(0xBF, 0xAE, 0x78),
            ],
            dirt_shadow: Color::srgb_u8(0x8C, 0x84, 0x60),
            wetness: 0.0,
            water: Color::srgb_u8(0x3E, 0x8F, 0xB0),
            shallow_water: Color::srgb_u8(0x7A, 0xD6, 0xCC),
            foam: Color::srgb_u8(0xF6, 0xFC, 0xFA),
            rock: [
                Color::srgb_u8(0xA3, 0x9C, 0x93),
                Color::srgb_u8(0xBE, 0xB5, 0xA6),
            ],
            rock_shadow: Color::srgb_u8(0x5C, 0x5E, 0x72),
            snow: Color::srgb_u8(0xF3, 0xF7, 0xFB),
            snow_shadow: Color::srgb_u8(0x9D, 0xB6, 0xDB),
            sand: Color::srgb_u8(0xF1, 0xDF, 0xAE),
            sand_shadow: Color::srgb_u8(0xB8, 0x9C, 0x80),
            asphalt: Color::srgb_u8(0x6E, 0x72, 0x7E),
            asphalt_shadow: Color::srgb_u8(0x40, 0x45, 0x5E),
            road_lines: Color::srgb_u8(0xF4, 0xF1, 0xE6),
            sidewalk: Color::srgb_u8(0xC6, 0xC0, 0xB2),
            shadow_threshold: 0.42,
            highlight_threshold: 0.68,
            softness: 0.07,
            brush: 0.16,
            root_darkening: 0.22,
            sun: Vec2::new(-60.0, 42.0),
            warmth: 1.0,
            shade_light: 0.5,
            backlight: 0.6,
            glow: 0.4,
            rays: 0.6,
            wind_direction: Vec2::new(1.0, 0.35),
            wind_strength: 0.45,
            wind_speed: 5.0,
            wind_wavelength: 11.0,
            wind_flutter: 0.07,
            wind_shade: 0.22,
            haze: Color::srgb_u8(0xA9, 0xD6, 0xEA),
            haze_range: Vec2::new(60.0, 260.0),
            sky: Color::srgb_u8(0x2F, 0x86, 0xD6),
            clouds: 0.5,
            horizon: Horizon::Hills,
            horizon_height: 1.0,
            surroundings: true,
            rain: 0.0,
            snowfall: 0.0,
            snow_cover: 0.0,
            storm: 0.0,
            gusts: 0.0,
        }
    }

    /// Yellow-green grass under a bright sun.
    pub fn sunny() -> Self {
        Self {
            grass: [
                Color::srgb_u8(0xA9, 0xB5, 0x3C),
                Color::srgb_u8(0xCC, 0xD5, 0x30),
            ],
            grass_shadow: Color::srgb_u8(0x49, 0x67, 0x4F),
            grass_highlight: Color::srgb_u8(0xE2, 0xE2, 0x4E),
            dirt: [
                Color::srgb_u8(0xD9, 0xC0, 0x8A),
                Color::srgb_u8(0xC6, 0xA6, 0x6C),
            ],
            dirt_shadow: Color::srgb_u8(0x8A, 0x78, 0x5C),
            ..Self::meadow()
        }
    }

    /// Muted greens which let the red of poppies stand out.
    pub fn poppies() -> Self {
        Self {
            grass: [
                Color::srgb_u8(0x4C, 0x86, 0x3A),
                Color::srgb_u8(0x86, 0xA8, 0x3C),
            ],
            grass_shadow: Color::srgb_u8(0x24, 0x52, 0x3A),
            grass_highlight: Color::srgb_u8(0xB4, 0xC8, 0x50),
            wind_shade: 0.16,
            ..Self::meadow()
        }
    }

    /// Soaked mud and dead grass under a dirty sky.
    pub fn battlefield() -> Self {
        Self {
            grass: [
                Color::srgb_u8(0x54, 0x4C, 0x36),
                Color::srgb_u8(0x68, 0x5B, 0x40),
            ],
            grass_shadow: Color::srgb_u8(0x2C, 0x28, 0x22),
            grass_highlight: Color::srgb_u8(0x80, 0x70, 0x4E),
            dirt: [
                Color::srgb_u8(0x5E, 0x4C, 0x3A),
                Color::srgb_u8(0x50, 0x40, 0x32),
            ],
            dirt_shadow: Color::srgb_u8(0x2E, 0x26, 0x22),
            softness: 0.035,
            asphalt: Color::srgb_u8(0x55, 0x52, 0x50),
            asphalt_shadow: Color::srgb_u8(0x30, 0x2E, 0x32),
            road_lines: Color::srgb_u8(0xB4, 0xAE, 0x9E),
            wetness: 0.8,
            water: Color::srgb_u8(0x3A, 0x3C, 0x38),
            warmth: 0.3,
            shade_light: 0.15,
            backlight: 0.1,
            rays: 0.2,
            wind_speed: 7.0,
            haze: Color::srgb_u8(0x8E, 0x88, 0x7C),
            haze_range: Vec2::new(8.0, 95.0),
            sky: Color::srgb_u8(0x6C, 0x6A, 0x68),
            clouds: 0.9,
            horizon: Horizon::None,
            ..Self::meadow()
        }
    }

    /// Mountain pastures under a clear, cold sky.
    pub fn alpine() -> Self {
        Self {
            grass: [
                Color::srgb_u8(0x4F, 0x9A, 0x4A),
                Color::srgb_u8(0x8C, 0xBE, 0x4A),
            ],
            grass_shadow: Color::srgb_u8(0x23, 0x5E, 0x4C),
            grass_highlight: Color::srgb_u8(0xB4, 0xDC, 0x62),
            dirt: [
                Color::srgb_u8(0xB4, 0xA5, 0x86),
                Color::srgb_u8(0xA0, 0x90, 0x72),
            ],
            dirt_shadow: Color::srgb_u8(0x6C, 0x68, 0x66),
            haze: Color::srgb_u8(0xB9, 0xDA, 0xF2),
            haze_range: Vec2::new(180.0, 900.0),
            sky: Color::srgb_u8(0x2A, 0x78, 0xC8),
            clouds: 0.45,
            horizon: Horizon::Mountains,
            ..Self::meadow()
        }
    }

    /// Turquoise water and warm sand.
    pub fn coast() -> Self {
        Self {
            grass: [
                Color::srgb_u8(0x5C, 0xA8, 0x3E),
                Color::srgb_u8(0x9C, 0xC8, 0x3A),
            ],
            grass_shadow: Color::srgb_u8(0x1F, 0x6C, 0x4A),
            grass_highlight: Color::srgb_u8(0xC2, 0xE2, 0x50),
            dirt: [
                Color::srgb_u8(0xE2, 0xCC, 0x98),
                Color::srgb_u8(0xCF, 0xB4, 0x7E),
            ],
            water: Color::srgb_u8(0x1E, 0x7F, 0xB8),
            rock: [
                Color::srgb_u8(0xB6, 0xA4, 0x90),
                Color::srgb_u8(0xD0, 0xBE, 0xA4),
            ],
            haze: Color::srgb_u8(0xB2, 0xE0, 0xF0),
            haze_range: Vec2::new(150.0, 800.0),
            sky: Color::srgb_u8(0x1F, 0x86, 0xD8),
            clouds: 0.55,
            horizon: Horizon::Islands,
            ..Self::meadow()
        }
    }

    /// Low sun on the snow.
    pub fn winter() -> Self {
        Self {
            grass: [
                Color::srgb_u8(0x8E, 0x97, 0x74),
                Color::srgb_u8(0xB2, 0xB0, 0x88),
            ],
            grass_shadow: Color::srgb_u8(0x5C, 0x6C, 0x74),
            grass_highlight: Color::srgb_u8(0xD2, 0xCE, 0xA8),
            dirt: [
                Color::srgb_u8(0xA8, 0x9C, 0x8E),
                Color::srgb_u8(0x94, 0x88, 0x7E),
            ],
            dirt_shadow: Color::srgb_u8(0x6A, 0x68, 0x78),
            water: Color::srgb_u8(0x6E, 0x9C, 0xBC),
            haze: Color::srgb_u8(0xDC, 0xE6, 0xF0),
            haze_range: Vec2::new(90.0, 420.0),
            sky: Color::srgb_u8(0x7F, 0xA6, 0xCE),
            clouds: 0.35,
            horizon: Horizon::SnowyMountains,
            ..Self::meadow()
        }
    }

    /// Orange and russet grass.
    pub fn autumn() -> Self {
        Self {
            grass: [
                Color::srgb_u8(0xC0, 0x74, 0x2C),
                Color::srgb_u8(0xDD, 0xA2, 0x3A),
            ],
            grass_shadow: Color::srgb_u8(0x7A, 0x3F, 0x3A),
            grass_highlight: Color::srgb_u8(0xF2, 0xC9, 0x5C),
            dirt: [
                Color::srgb_u8(0xB8, 0x9C, 0x7E),
                Color::srgb_u8(0xA2, 0x84, 0x68),
            ],
            dirt_shadow: Color::srgb_u8(0x6E, 0x58, 0x50),
            haze: Color::srgb_u8(0xF0, 0xD9, 0xC0),
            sky: Color::srgb_u8(0x6E, 0xA2, 0xCC),
            clouds: 0.5,
            horizon: Horizon::Forest,
            ..Self::meadow()
        }
    }
}
