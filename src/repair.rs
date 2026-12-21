//! Makes any recipe safe to build. A damaged file, or a division by zero in a game, must
//! give a strange terrain at worst: never a crash, nor a build that takes all the memory.

use bevy::prelude::*;

use crate::{
    AnimeTerrain, GrassSource, HeightSource, Landform, PlanNodeKind, RoadNetwork, RoadPlan,
    RoadProfile, ScatterLayer,
    roads::{Joint, NodeKind},
};

/// Heights and depths, in metres.
const HIGH: f32 = 1e5;
/// Distances on the ground, in metres.
const FAR: f32 = 1e5;
/// Side of a terrain, in metres. The grids that find the roads grow with its area.
const WIDEST: f32 = 2e4;
/// Roads further than this from the centre are left out.
const FAR_ROAD: f32 = 2e4;

/// Back to `usual` if it is not a number, and within bounds.
fn keep(value: &mut f32, low: f32, high: f32, usual: f32) {
    *value = if value.is_finite() {
        value.clamp(low, high)
    } else {
        usual
    };
}

fn keep2(value: &mut Vec2, reach: f32) {
    keep(&mut value.x, -reach, reach, 0.0);
    keep(&mut value.y, -reach, reach, 0.0);
}

impl AnimeTerrain {
    pub(crate) fn repair(&mut self) {
        let usual = Self::default();
        for side in [&mut self.size.x, &mut self.size.y] {
            keep(side, 0.1, WIDEST, 100.0);
        }
        keep(&mut self.cell_size, 0.01, FAR, usual.cell_size);
        keep(&mut self.map_texel, 0.01, FAR, usual.map_texel);
        keep(&mut self.chunk_size, 0.5, FAR, usual.chunk_size);
        keep(&mut self.cliffs, 0.0, 1.0, 0.0);
        keep(&mut self.cliff_height, 0.5, HIGH, usual.cliff_height);
        keep(&mut self.max_grass_slope, 0.0, 3.2, usual.max_grass_slope);
        keep(&mut self.relief_size, 0.01, FAR, usual.relief_size);
        keep(&mut self.relief_height, -HIGH, HIGH, usual.relief_height);
        keep(&mut self.bare_relief, 0.0, 1.0, 0.0);
        keep(
            &mut self.color_patch_size,
            0.01,
            FAR,
            usual.color_patch_size,
        );
        if let Some(level) = &mut self.water_level {
            keep(level, -HIGH, HIGH, 0.0);
        }
        let rules = &mut self.surfaces;
        keep(&mut rules.beach, 0.0, HIGH, 0.0);
        for rule in [&mut rules.rock_slope, &mut rules.snow_line] {
            *rule = rule.filter(|value| value.is_finite());
        }

        match &mut self.height {
            HeightSource::Hills {
                amplitude,
                wavelength,
            }
            | HeightSource::Mountains {
                amplitude,
                wavelength,
            }
            | HeightSource::Islands {
                amplitude,
                wavelength,
            } => {
                keep(amplitude, -HIGH, HIGH, 0.0);
                keep(wavelength, 0.1, FAR, 50.0);
            }
            HeightSource::Battlefield {
                amplitude,
                wavelength,
                crater_radius,
                trench_depth,
                trench_spacing,
            } => {
                keep(amplitude, -HIGH, HIGH, 0.0);
                keep(wavelength, 0.1, FAR, 40.0);
                keep(crater_radius, 0.01, FAR, 4.0);
                keep(trench_depth, 0.0, HIGH, 0.0);
                keep(trench_spacing, 0.1, FAR, 60.0);
            }
            HeightSource::Image { amplitude, .. } => keep(amplitude, -HIGH, HIGH, 0.0),
            HeightSource::Flat | HeightSource::Function(_) => {}
        }
        match &mut self.grass {
            GrassSource::Paths { width, spacing } => {
                keep(width, 0.0, FAR, 2.0);
                keep(spacing, 0.1, FAR, 40.0);
            }
            GrassSource::Patches { coverage, size } => {
                keep(coverage, 0.0, 1.0, 0.5);
                keep(size, 0.01, FAR, 9.0);
            }
            _ => {}
        }
        self.landforms.iter_mut().for_each(repair_landform);
        self.layers.iter_mut().for_each(repair_layer);
        for prop in &mut self.props {
            keep2(&mut prop.position, FAR);
            keep(&mut prop.lift, -HIGH, HIGH, 0.0);
            keep(&mut prop.yaw, -1e3, 1e3, 0.0);
            keep(&mut prop.scale, 0.001, 1e4, 1.0);
        }
        for shaft in &mut self.light_shafts {
            keep2(&mut shaft.position, FAR);
            keep(&mut shaft.lift, -HIGH, HIGH, 0.0);
            keep(&mut shaft.radius, 0.05, 1e3, 4.0);
            keep(&mut shaft.length, 0.5, 1e4, 40.0);
            keep(&mut shaft.strength, 0.0, 100.0, 1.0);
        }
        repair_network(&mut self.roads);
        self.road_plan.repair();
    }
}

fn repair_landform(shape: &mut Landform) {
    keep2(&mut shape.center, FAR);
    keep(&mut shape.radius, 0.1, FAR, 30.0);
    keep(&mut shape.height, -HIGH, HIGH, 0.0);
    keep(&mut shape.roughness, 0.0, 1.0, 0.3);
    keep(&mut shape.stretch, 0.1, 10.0, 1.0);
    keep(&mut shape.rotation, -1e3, 1e3, 0.0);
}

fn repair_layer(layer: &mut ScatterLayer) {
    let usual = ScatterLayer::grass();
    keep(&mut layer.density, 0.0, 1e4, 0.0);
    keep(&mut layer.height, 0.0, 1e3, 1.0);
    keep(&mut layer.width, 0.0, 1e3, 1.0);
    keep(&mut layer.size_variation, 0.0, 1.0, 0.0);
    keep(&mut layer.coverage, 0.0, 1.0, 0.0);
    keep(&mut layer.patch_size, 0.01, FAR, 10.0);
    keep(&mut layer.wind_response, -10.0, 10.0, 0.0);
    let full = usual.full_density_distance;
    keep(&mut layer.full_density_distance, 0.01, FAR, full);
    keep(&mut layer.min_density, 0.01, 1.0, usual.min_density);
    keep(&mut layer.max_distance, 0.01, FAR, usual.max_distance);
    for from in [&mut layer.middle_from, &mut layer.far_from] {
        *from = from.filter(|from| from.is_finite());
    }
}

fn repair_profile(profile: &mut RoadProfile) {
    let usual = RoadProfile::country();
    profile.lanes = profile.lanes.clamp(1, 16);
    keep(&mut profile.lane_width, 1.0, 20.0, usual.lane_width);
    keep(&mut profile.sidewalk, 0.0, 50.0, 0.0);
    keep(&mut profile.lamp_spacing, 0.0, FAR, 0.0);
    if profile.lamp_spacing > 0.0 {
        profile.lamp_spacing = profile.lamp_spacing.max(1.0);
    }
    keep(&mut profile.corner_radius, 0.0, 100.0, usual.corner_radius);
    keep(&mut profile.smoothing, 0.0, 1e3, usual.smoothing);
}

impl RoadPlan {
    /// Also removes the roads that lead nowhere.
    fn repair(&mut self) {
        for node in &mut self.nodes {
            keep2(&mut node.position, FAR_ROAD);
            match &mut node.kind {
                PlanNodeKind::Auto => {}
                PlanNodeKind::Roundabout { radius } | PlanNodeKind::DeadEnd { radius } => {
                    keep(radius, 0.0, 1e3, 12.0);
                }
            }
        }
        let nodes = self.nodes.len();
        self.roads
            .retain(|road| road.from < nodes && road.to < nodes);
        for road in &mut self.roads {
            repair_profile(&mut road.profile);
            road.via.iter_mut().for_each(|via| keep2(via, FAR_ROAD));
            if !road.tangents.is_empty() {
                road.tangents.resize(road.points(), None);
            }
            for tangent in road.tangents.iter_mut().flatten() {
                keep2(tangent, FAR_ROAD);
            }
        }
    }
}

fn repair_network(network: &mut RoadNetwork) {
    for node in &mut network.nodes {
        keep2(&mut node.center, FAR_ROAD);
        keep(&mut node.reach, 0.0, 1e3, 10.0);
        match &mut node.kind {
            NodeKind::Splice | NodeKind::Junction => {}
            NodeKind::Roundabout { radius } | NodeKind::Circle { radius } => {
                keep(radius, 1.0, 1e3, 12.0);
            }
        }
        for arm in &mut node.arms {
            keep2(arm, 1.0);
            *arm = arm.normalize_or(Vec2::X);
        }
    }
    let nodes = &network.nodes;
    let exists = |joint: &Joint| {
        let node = nodes.get(joint.node);
        node.is_some_and(|node| joint.arm < node.arms.len())
    };
    for route in &mut network.routes {
        repair_profile(&mut route.profile);
        route.start = route.start.filter(exists);
        route.end = route.end.filter(exists);
        route
            .points
            .retain(|(p, d)| p.is_finite() && d.is_finite() && p.abs().max_element() < FAR_ROAD);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_terrains_are_left_alone() {
        for terrain in [
            AnimeTerrain::default(),
            AnimeTerrain::mountains(),
            AnimeTerrain::islands(),
            AnimeTerrain::winter(),
            AnimeTerrain::battlefield(),
            AnimeTerrain::poppy_field(),
        ] {
            let mut repaired = terrain.clone();
            repaired.repair();
            assert!(repaired == terrain);
        }
        for map in ["example", "stelvio"] {
            let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/maps");
            let text = std::fs::read_to_string(format!("{folder}/{map}.terrain")).unwrap();
            // Reading repairs: writing it again must give the same file.
            let file = crate::TerrainFile::from_text(&text).unwrap();
            let again = crate::TerrainFile::from_text(&file.to_text().unwrap()).unwrap();
            assert!(again.terrain == file.terrain, "{map}");
        }
    }

    #[test]
    fn sizes_are_bounded() {
        let mut terrain = AnimeTerrain {
            size: Vec2::new(1e30, f32::NAN),
            ..default()
        };
        terrain.repair();
        assert_eq!(terrain.size, Vec2::new(WIDEST, 100.0));
    }

    #[test]
    fn roads_to_nowhere_are_removed() {
        let mut terrain = AnimeTerrain::default();
        terrain
            .road_plan
            .draw(&[Vec2::ZERO, Vec2::X * 60.0], RoadProfile::lane(), 0.0);
        terrain
            .road_plan
            .roads
            .push(terrain.road_plan.roads[0].clone());
        terrain.road_plan.roads[1].to = 12;
        terrain.road_plan.roads[0].profile.lanes = u32::MAX;
        terrain.repair();
        assert_eq!(terrain.road_plan.roads.len(), 1);
        assert_eq!(terrain.road_plan.roads[0].profile.lanes, 16);
    }
}
