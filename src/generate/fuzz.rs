//! Terrains and edits at random: nothing may panic, and editing a part must give what
//! building everything does.
//!
//! `FUZZ=2000 cargo test --release fuzz` looks further than the usual run, and
//! `FUZZ_ONLY=12` runs the case 12 alone.

use std::panic::{AssertUnwindSafe, catch_unwind};

use super::*;
use crate::{
    GuardRails, Habitat, Landform, LandformKind, PlanNode, PlanNodeKind, PlanRoad, Prop,
    RoadProfile, Structure, SurfaceRules, TreeDesign, trees::Dice,
};

/// How many cases to try: more of them with the variable `FUZZ`.
fn cases(usual: u32) -> u32 {
    std::env::var("FUZZ")
        .ok()
        .and_then(|count| count.parse().ok())
        .unwrap_or(usual)
}

/// Runs a case for each seed, and tells which ones failed.
fn try_all(usual: u32, case: impl Fn(u32) + Sync) {
    let failed = std::sync::Mutex::new(Vec::new());
    let count = cases(usual);
    let only = std::env::var("FUZZ_ONLY")
        .ok()
        .and_then(|seed| seed.parse().ok());
    let seeds = only.map_or(0..count, |seed: u32| seed..seed + 1);
    in_parallel(seeds, |seed| {
        if let Err(error) = catch_unwind(AssertUnwindSafe(|| case(seed))) {
            let text = error.downcast_ref::<String>().cloned();
            let text = text.or_else(|| error.downcast_ref::<&str>().map(|s| s.to_string()));
            failed
                .lock()
                .unwrap()
                .push((seed, text.unwrap_or_default()));
        }
    });
    let failed = failed.into_inner().unwrap();
    let first: Vec<_> = failed.iter().take(8).collect();
    assert!(
        failed.is_empty(),
        "{} of {count} failed: {first:#?}",
        failed.len()
    );
}

fn pick(dice: &mut Dice, count: usize) -> usize {
    ((dice.roll() * count as f32) as usize).min(count - 1)
}

fn place(dice: &mut Dice, reach: f32) -> Vec2 {
    Vec2::new(dice.between(-reach, reach), dice.between(-reach, reach))
}

fn profile(dice: &mut Dice) -> RoadProfile {
    let mut profile = [
        RoadProfile::country(),
        RoadProfile::street(),
        RoadProfile::avenue(),
        RoadProfile::lane(),
    ][pick(dice, 4)];
    if dice.roll() < 0.3 {
        profile.guard_rails = GuardRails::Both;
    }
    profile
}

/// A gesture of the editor.
fn edit(terrain: &mut AnimeTerrain, dice: &mut Dice) {
    let reach = terrain.size.max_element() * 0.6;
    let plan = &mut terrain.road_plan;
    let (nodes, roads) = (plan.nodes.len(), plan.roads.len());
    match pick(dice, 15) {
        0 => {
            let mut shape = Landform::new(LandformKind::ALL[pick(dice, 4)], place(dice, reach));
            shape.radius = dice.between(3.0, 40.0);
            shape.height = dice.between(-20.0, 30.0);
            shape.stretch = dice.between(0.3, 3.0);
            shape.rotation = dice.between(-4.0, 4.0);
            terrain.landforms.push(shape);
        }
        1 if !terrain.landforms.is_empty() => {
            let i = pick(dice, terrain.landforms.len());
            terrain.landforms[i].center += place(dice, 20.0);
        }
        2 if !terrain.landforms.is_empty() => {
            let i = pick(dice, terrain.landforms.len());
            terrain.landforms.remove(i);
        }
        3 | 4 => {
            let (center, height) = (place(dice, reach), dice.between(-6.0, 6.0));
            for (at, _) in terrain.sculpt.around(center, dice.between(1.0, 12.0)) {
                terrain.sculpt.set(at, height);
            }
        }
        5 => {
            let (center, surface) = (place(dice, reach), pick(dice, 6));
            for (at, _) in terrain.paint.around(center, dice.between(1.0, 8.0)) {
                let weights = std::array::from_fn(|i| if i == surface { 255 } else { 0 });
                terrain.paint.set(at, weights);
            }
        }
        6..=8 => {
            let count = 2 + pick(dice, 4);
            let points: Vec<_> = (0..count).map(|_| place(dice, reach)).collect();
            let tangents: Vec<_> = (0..count)
                .map(|_| (dice.roll() < 0.3).then(|| place(dice, 40.0)))
                .collect();
            plan.draw_spline(&points, &tangents, profile(dice), dice.between(0.0, 8.0));
        }
        9 if nodes > 0 => plan.nodes[pick(dice, nodes)].position += place(dice, 15.0),
        10 if nodes > 0 => {
            plan.nodes[pick(dice, nodes)].kind = match pick(dice, 3) {
                0 => PlanNodeKind::Auto,
                1 => PlanNodeKind::Roundabout {
                    radius: dice.between(0.0, 25.0),
                },
                _ => PlanNodeKind::DeadEnd {
                    radius: dice.between(0.0, 15.0),
                },
            }
        }
        11 if nodes > 0 => plan.remove_node(pick(dice, nodes)),
        12 if roads > 0 => plan.remove_road(pick(dice, roads)),
        13 if nodes > 1 => {
            let (a, b) = (pick(dice, nodes), pick(dice, nodes));
            plan.merge(a, b);
        }
        14 if roads > 0 => {
            let road = pick(dice, roads);
            let point = pick(dice, plan.roads[road].points());
            let tangent = (dice.roll() < 0.8).then(|| place(dice, 60.0));
            plan.set_tangent(road, point, tangent);
            if let Some(hit) = plan.nearest_road(place(dice, reach)) {
                plan.roads[hit.road].insert_via(hit.segment, hit.position);
            }
            plan.join_crossings();
        }
        _ => {}
    }
}

fn recipe(terrain: &AnimeTerrain, changes: Changes, old_roads: Option<Arc<RoadMap>>) -> Recipe {
    let mut terrain = terrain.clone();
    terrain.repair();
    Recipe {
        terrain,
        changes,
        height_image: None,
        grass_image: None,
        shapes: Vec::new(),
        covers: Vec::new(),
        pictures: Vec::new(),
        old_roads,
    }
}

fn small(dice: &mut Dice) -> AnimeTerrain {
    AnimeTerrain {
        size: Vec2::new(dice.between(30.0, 90.0), dice.between(30.0, 90.0)),
        seed: pick(dice, 1000) as u32,
        cell_size: 1.0,
        map_texel: 0.7,
        water_level: (dice.roll() < 0.4).then_some(0.0),
        cliffs: if dice.roll() < 0.3 { 0.6 } else { 0.0 },
        surfaces: SurfaceRules {
            rock_slope: Some(0.7),
            snow_line: Some(6.0),
            beach: 1.0,
        },
        layers: vec![],
        ..default()
    }
}

fn check_plan(terrain: &AnimeTerrain) {
    let plan = &terrain.road_plan;
    for road in &plan.roads {
        assert!(
            road.from < plan.nodes.len() && road.to < plan.nodes.len(),
            "lost node"
        );
        assert!(
            road.tangents.is_empty() || road.tangents.len() == road.points(),
            "arrows"
        );
    }
}

#[test]
fn fuzz_edits_match_a_complete_build() {
    try_all(60, |seed| {
        let mut dice = Dice::new(seed, 77);
        let mut terrain = small(&mut dice);
        let built = build(recipe(&terrain, Changes::all(), None));
        let mut data = built.complete.unwrap().data;
        for step in 0..12 {
            let old = terrain.clone();
            (0..1 + pick(&mut dice, 3)).for_each(|_| edit(&mut terrain, &mut dice));
            check_plan(&terrain);
            let changes = Changes::between(&old, &terrain);
            assert!(!changes.everything);
            let part = build(recipe(&terrain, changes, data.roads.clone()));
            if let Some((roads, parts)) = part.roads {
                data.roads = roads;
                for part in parts {
                    let positions = part.mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap();
                    let positions = positions.as_float3().unwrap();
                    let fine = positions.iter().flatten().all(|x| x.is_finite());
                    assert!(fine, "step {step}: a road is not finite");
                }
            }
            part.patches
                .iter()
                .for_each(|patch| data.paste(&patch.data));
            let whole = build(recipe(&terrain, Changes::all(), None))
                .complete
                .unwrap()
                .data;
            let pairs = data.heights.values.iter().zip(&whole.heights.values);
            let worst = pairs.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            assert!(worst < 1e-3, "step {step}: {worst} m apart");
            assert!(
                whole.heights.values.iter().all(|h| h.is_finite()),
                "step {step}: not finite"
            );
            let texels = data.mask.values.iter().zip(&whole.mask.values);
            let wrong = texels.filter(|(a, b)| a.abs_diff(**b) > 2).count();
            assert_eq!(wrong, 0, "step {step}: texels of grass");
            assert!(
                data.surfaces.values == whole.surfaces.values,
                "step {step}: surfaces"
            );
            assert!(
                data.paved.values == whole.paved.values,
                "step {step}: paved"
            );
        }
    });
}

/// A number nobody should write, now and then.
fn odd(dice: &mut Dice, usual: f32) -> f32 {
    const ODD: [f32; 10] = [
        0.0,
        -1.0,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        1e30,
        -1e30,
        1e-30,
        5e9,
        -0.0,
    ];
    if dice.roll() < 0.3 {
        ODD[pick(dice, ODD.len())]
    } else {
        usual
    }
}

fn odd2(dice: &mut Dice, usual: Vec2) -> Vec2 {
    Vec2::new(odd(dice, usual.x), odd(dice, usual.y))
}

#[test]
fn fuzz_absurd_terrains_do_not_panic() {
    try_all(300, |seed| {
        let dice = &mut Dice::new(seed, 5);
        let mut terrain = small(dice);
        // Huge terrains are legal, and only slow: they are not tried here.
        let shape = terrain.size;
        for side in 0..2 {
            let size = odd(dice, shape[side]);
            terrain.size[side] = if size > 1e3 { shape[side] } else { size };
        }
        let (amplitude, wavelength) = (odd(dice, 8.0), odd(dice, 30.0));
        terrain.height = match pick(dice, 5) {
            0 => HeightSource::Flat,
            1 => HeightSource::Hills {
                amplitude,
                wavelength,
            },
            2 => HeightSource::Mountains {
                amplitude,
                wavelength,
            },
            3 => HeightSource::Islands {
                amplitude,
                wavelength,
            },
            _ => HeightSource::Battlefield {
                amplitude,
                wavelength,
                crater_radius: odd(dice, 4.0),
                trench_depth: odd(dice, 2.0),
                trench_spacing: odd(dice, 40.0),
            },
        };
        terrain.grass = match pick(dice, 3) {
            0 => GrassSource::Everywhere,
            1 => GrassSource::Paths {
                width: odd(dice, 2.0),
                spacing: odd(dice, 30.0),
            },
            _ => GrassSource::Patches {
                coverage: odd(dice, 0.5),
                size: odd(dice, 9.0),
            },
        };
        terrain.cliffs = odd(dice, 0.5);
        terrain.cliff_height = odd(dice, 9.0);
        terrain.water_level = (dice.roll() < 0.5).then(|| odd(dice, 0.0));
        terrain.relief_size = odd(dice, 6.0);
        terrain.relief_height = odd(dice, 1.0);
        terrain.color_patch_size = odd(dice, 13.0);
        terrain.bare_relief = odd(dice, 0.5);
        terrain.chunk_size = odd(dice, 10.0);
        terrain.max_grass_slope = odd(dice, 0.8);
        for _ in 0..pick(dice, 4) {
            terrain.landforms.push(Landform {
                kind: LandformKind::ALL[pick(dice, 4)],
                center: odd2(dice, Vec2::ONE),
                radius: odd(dice, 20.0),
                height: odd(dice, 9.0),
                roughness: odd(dice, 0.5),
                stretch: odd(dice, 1.0),
                rotation: odd(dice, 0.0),
                seed,
            });
        }
        let plan = &mut terrain.road_plan;
        for _ in 0..pick(dice, 5) {
            let position = place(dice, 40.0);
            let radius = odd(dice, 12.0);
            let kind = [
                PlanNodeKind::Auto,
                PlanNodeKind::DeadEnd { radius },
                PlanNodeKind::Roundabout { radius },
            ][pick(dice, 3)];
            plan.nodes.push(PlanNode {
                position: odd2(dice, position),
                kind,
            });
        }
        for _ in 0..pick(dice, 5) {
            let mut profile = profile(dice);
            profile.lanes = [0, 1, 2, 5, u32::MAX][pick(dice, 5)];
            profile.lane_width = odd(dice, 3.0);
            profile.sidewalk = odd(dice, 2.0);
            profile.lamp_spacing = odd(dice, 20.0);
            profile.corner_radius = odd(dice, 6.0);
            profile.smoothing = odd(dice, 12.0);
            let via = place(dice, 40.0);
            plan.roads.push(PlanRoad {
                from: pick(dice, 5),
                to: pick(dice, 5),
                via: vec![odd2(dice, via); pick(dice, 3)],
                tangents: vec![Some(odd2(dice, via)); pick(dice, 7)],
                profile,
                structure: [None, Some(Structure::Bridge), Some(Structure::Tunnel)][pick(dice, 3)],
            });
        }
        let odd_edge = [i32::MIN, i32::MAX, 0][pick(dice, 3)];
        terrain.sculpt.set(IVec2::splat(odd_edge), odd(dice, 2.0));
        terrain.layers.push(ScatterLayer {
            density: odd(dice, 1.0),
            coverage: odd(dice, 0.5),
            patch_size: odd(dice, 20.0),
            habitat: Habitat::ALL[pick(dice, 7)],
            ..ScatterLayer::tree(TreeDesign::default())
        });
        terrain.props.push(Prop {
            position: odd2(dice, Vec2::ONE),
            align: true,
            ..default()
        });

        let old = AnimeTerrain {
            landforms: vec![],
            sculpt: EditGrid::new(1.0),
            road_plan: default(),
            ..terrain.clone()
        };
        let built = build(recipe(&old, Changes::all(), None));
        let data = built.complete.unwrap().data;
        let changes = Changes::between(&old, &terrain);
        build(recipe(&terrain, changes, data.roads.clone()));
        let data = build(recipe(&terrain, Changes::all(), None))
            .complete
            .unwrap()
            .data;
        let p = odd2(dice, Vec2::ONE);
        let _ = (
            data.height_at(p),
            data.normal_at(p),
            data.surface_at(p),
            data.is_road(p),
        );
        let _ = terrain.props[0].transform(&data);
        water_mesh(&data, odd(dice, 0.0));
    });
}

#[test]
fn fuzz_damaged_files_are_refused_or_read() {
    let mut terrain = small(&mut Dice::new(3, 3));
    let mut dice = Dice::new(9, 9);
    (0..40).for_each(|_| edit(&mut terrain, &mut dice));
    let text = crate::TerrainFile::new(terrain, default())
        .to_text()
        .unwrap();
    try_all(400, |seed| {
        let mut dice = Dice::new(seed, 21);
        let mut bytes = text.clone().into_bytes();
        for _ in 0..1 + pick(&mut dice, 4) {
            let at = pick(&mut dice, bytes.len());
            match pick(&mut dice, 4) {
                0 => bytes.truncate(at.max(1)),
                1 => bytes[at] = b"0123456789-.,()[]eNaN"[pick(&mut dice, 21)],
                2 => drop(bytes.drain(at..(at + pick(&mut dice, 60)).min(bytes.len() - 1).max(at))),
                _ => {
                    let part = bytes[at..(at + 40).min(bytes.len())].to_vec();
                    bytes.splice(at..at, part);
                }
            }
        }
        let Ok(text) = String::from_utf8(bytes) else {
            return;
        };
        if let Ok(file) = crate::TerrainFile::from_text(&text) {
            check_plan(&file.terrain);
            let plan = &file.terrain.road_plan;
            plan.too_short();
            (0..plan.roads.len()).for_each(|road| drop(plan.curve(road)));
        }
    });
}
