//! Cross-section of a road: lanes, lines, sidewalks and guard rails.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::*;

/// Line between the two directions of traffic.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CenterLine {
    None,
    #[default]
    Dashed,
    Solid,
    Double,
}

/// Where a road has guard rails.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum GuardRails {
    None,
    /// Only on the sides where the ground falls away.
    #[default]
    Drops,
    /// All along, on both sides.
    Both,
}

/// Cross-section and equipment of a road. All sizes are in metres.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoadProfile {
    /// Both directions together. With an odd number, there is no centre line.
    pub lanes: u32,
    pub lane_width: f32,
    /// Width of the raised sidewalks; 0 gives gravel shoulders instead.
    pub sidewalk: f32,
    pub center_line: CenterLine,
    pub edge_lines: bool,
    /// Crosswalks before each junction and roundabout.
    pub crosswalks: bool,
    /// Distance between street lamps, which alternate from side to side. 0 for none.
    pub lamp_spacing: f32,
    /// They stop at the junctions.
    pub guard_rails: GuardRails,
    /// Radius of the corners where roads meet.
    pub corner_radius: f32,
    /// Bumps of the terrain shorter than this are cut and filled.
    pub smoothing: f32,
}

impl Default for RoadProfile {
    fn default() -> Self {
        Self::country()
    }
}

impl RoadProfile {
    /// Two lanes, painted edges, gravel shoulders, and guard rails above the drops.
    pub fn country() -> Self {
        Self {
            lanes: 2,
            lane_width: 3.2,
            sidewalk: 0.0,
            center_line: CenterLine::Dashed,
            edge_lines: true,
            crosswalks: false,
            lamp_spacing: 0.0,
            guard_rails: GuardRails::Drops,
            corner_radius: 7.0,
            smoothing: 16.0,
        }
    }

    /// Two lanes with sidewalks, crosswalks and street lamps.
    pub fn street() -> Self {
        Self {
            sidewalk: 2.0,
            edge_lines: false,
            crosswalks: true,
            lamp_spacing: 24.0,
            guard_rails: GuardRails::None,
            corner_radius: 6.0,
            ..Self::country()
        }
    }

    /// Four lanes with sidewalks.
    pub fn avenue() -> Self {
        Self {
            lanes: 4,
            sidewalk: 2.6,
            center_line: CenterLine::Double,
            ..Self::street()
        }
    }

    /// A single narrow lane.
    pub fn lane() -> Self {
        Self {
            lanes: 1,
            lane_width: 3.6,
            center_line: CenterLine::None,
            edge_lines: false,
            corner_radius: 5.0,
            smoothing: 9.0,
            ..Self::country()
        }
    }

    /// From the centre to the edge of the asphalt.
    pub fn half_width(&self) -> f32 {
        let margin = if self.edge_lines { 0.4 } else { 0.2 };
        self.lanes.max(1) as f32 * self.lane_width.max(1.0) * 0.5 + margin
    }

    /// From the edge of the asphalt to the guard rails.
    pub(crate) fn rail_gap(&self) -> f32 {
        self.side().width - 0.25
    }

    pub(crate) fn side(&self) -> Side {
        if self.sidewalk > 0.0 {
            Side {
                width: self.sidewalk,
                height: CURB,
                paved: true,
            }
        } else {
            Side {
                width: 0.8,
                height: -0.04,
                paved: false,
            }
        }
    }
}

/// What runs along the asphalt: a sidewalk or a gravel shoulder.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Side {
    pub width: f32,
    /// Above the asphalt.
    pub height: f32,
    pub paved: bool,
}

impl Side {
    pub(super) fn mix(a: Self, b: Self, t: f32) -> Self {
        Self {
            width: a.width.lerp(b.width, t),
            height: a.height.lerp(b.height, t),
            paved: a.paved || b.paved,
        }
    }
}
