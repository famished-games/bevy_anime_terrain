//! The whole plugin running in a real app, without a window nor a graphics card: what
//! entities and assets a terrain leaves in the world, after it is built, edited, rebuilt,
//! restyled and removed. Nothing may be left behind, and nothing may be built for no
//! reason.

use std::time::{Duration, Instant};

use bevy::{
    prelude::*,
    render::{RenderPlugin, settings::WgpuSettings},
    window::ExitCondition,
};

use crate::{
    AnimeTerrain, AnimeTerrainPlugin, AnimeTerrainStyle, GroundMaterial, LightShaft, Prop,
    RoadMaterial, SnowTracks, TerrainData, TerrainScene,
    generate::{Building, Generated, Pending},
    ground::GroundTile,
    plants::PlantLayer,
    shafts::ShaftMaterial,
};

/// The plugin with everything a game has, but no window and no renderer.
fn app() -> App {
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: ExitCondition::DontExit,
                ..default()
            })
            .set(RenderPlugin {
                render_creation: WgpuSettings {
                    backends: None,
                    ..default()
                }
                .into(),
                ..default()
            })
            .disable::<bevy::winit::WinitPlugin>()
            // One global logger per process, and the tests share one.
            .disable::<bevy::log::LogPlugin>(),
    )
    .add_plugins(AnimeTerrainPlugin);
    // What `App::run` does first: without it, the loaders of glTF files never come.
    app.finish();
    app.cleanup();
    app
}

/// Runs the app until every terrain is built, every file loaded, and nothing changes any
/// more for a while.
fn settle(app: &mut App) {
    let start = Instant::now();
    let mut quiet = 0;
    let mut last = None;
    while quiet < 20 {
        app.update();
        let world = app.world_mut();
        let busy = world
            .query_filtered::<(), Or<(With<Pending>, With<Building>)>>()
            .iter(world)
            .count();
        let unbuilt = world
            .query_filtered::<(), (
                Or<(With<AnimeTerrain>, With<TerrainScene>)>,
                Without<TerrainData>,
            )>()
            .iter(world)
            .count();
        let now = Some((assets(app), everything(app)));
        let still = busy + unbuilt == 0 && now == last;
        quiet = if still { quiet + 1 } else { 0 };
        last = now;
        assert!(
            start.elapsed() < Duration::from_secs(120),
            "the terrain is still not built"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Every entity in the world.
fn everything(app: &mut App) -> usize {
    count::<()>(app)
}

fn count<F: bevy::ecs::query::QueryFilter>(app: &mut App) -> usize {
    let world = app.world_mut();
    world.query_filtered::<(), F>().iter(world).count()
}

fn entities<F: bevy::ecs::query::QueryFilter>(app: &mut App) -> Vec<Entity> {
    let world = app.world_mut();
    let mut list: Vec<_> = world.query_filtered::<Entity, F>().iter(world).collect();
    list.sort();
    list
}

/// How many assets of each kind the terrains use.
fn assets(app: &App) -> [usize; 5] {
    let world = app.world();
    [
        world.resource::<Assets<Mesh>>().len(),
        world.resource::<Assets<Image>>().len(),
        world.resource::<Assets<GroundMaterial>>().len(),
        world.resource::<Assets<RoadMaterial>>().len(),
        world.resource::<Assets<ShaftMaterial>>().len(),
    ]
}

/// The marks in the snow stay when the terrain is built again, on every ground, and go with
/// it.
#[test]
fn tracks_in_the_snow_outlive_a_build() {
    let mut app = app();
    app.world_mut().spawn((
        AnimeTerrain {
            size: Vec2::splat(40.0),
            layers: Vec::new(),
            ..AnimeTerrain::winter()
        },
        AnimeTerrainStyle::winter(),
    ));
    app.world_mut().spawn(Camera3d::default());
    settle(&mut app);
    let before = assets(&app);
    let entity = terrain(&mut app);
    let mut tracks = app.world_mut().get_mut::<SnowTracks>(entity).unwrap();
    tracks.press(Vec2::ZERO, 0.5, 0.2);
    tracks.puff(Vec3::ZERO, Vec3::Y, 1.0);
    settle(&mut app);
    // The texture of the marks, and the mesh of the powder.
    let after = assets(&app);
    println!("{before:?} {after:?}");
    assert_eq!(
        after.iter().sum::<usize>(),
        before.iter().sum::<usize>() + 2
    );
    recipe(&mut app).seed += 1;
    settle(&mut app);
    let world = app.world();
    let tracks = world.get::<SnowTracks>(entity).unwrap();
    assert!(tracks.depth_at(Vec2::ZERO) > 0.19);
    let grounds = world.resource::<Assets<GroundMaterial>>();
    assert!(grounds.iter().all(|(_, ground)| ground.tracks.is_some()));
    app.world_mut().despawn(entity);
    settle(&mut app);
    let left = assets(&app);
    assert!(
        left.iter()
            .zip(before)
            .all(|(left, before)| *left <= before)
    );
}

fn terrain(app: &mut App) -> Entity {
    entities::<With<AnimeTerrain>>(app)[0]
}

fn recipe(app: &mut App) -> Mut<'_, AnimeTerrain> {
    let entity = terrain(app);
    app.world_mut().get_mut::<AnimeTerrain>(entity).unwrap()
}

/// A small terrain with a bit of everything: plants, a road, a prop, two shafts.
fn small() -> AnimeTerrain {
    let mut terrain = AnimeTerrain {
        size: Vec2::splat(60.0),
        light_shafts: vec![
            LightShaft::new(Vec2::new(-10.0, 5.0)),
            LightShaft::new(Vec2::new(12.0, -8.0)),
        ],
        props: vec![Prop {
            asset: "props/cabin.glb".into(),
            position: Vec2::new(8.0, 8.0),
            ..default()
        }],
        ..default()
    };
    terrain.road_plan.draw_spline(
        &[
            Vec2::new(-25.0, -20.0),
            Vec2::new(0.0, 0.0),
            Vec2::new(25.0, 15.0),
        ],
        &[],
        crate::RoadProfile::country(),
        4.0,
    );
    terrain
}

#[test]
fn a_terrain_builds_its_whole_scene() {
    let mut app = app();
    let recipe = small();
    let layers = recipe.layers.len();
    app.world_mut().spawn(recipe);
    settle(&mut app);

    assert_eq!(count::<With<TerrainData>>(&mut app), 1);
    assert!(count::<With<GroundTile>>(&mut app) > 0, "no ground");
    assert_eq!(count::<With<PlantLayer>>(&mut app), layers);
    assert_eq!(count::<With<MeshMaterial3d<ShaftMaterial>>>(&mut app), 2);
    assert!(
        count::<With<MeshMaterial3d<RoadMaterial>>>(&mut app) > 0,
        "no road"
    );
    let data = app
        .world_mut()
        .query::<&TerrainData>()
        .single(app.world())
        .unwrap();
    assert!(data.roads.is_some(), "the road is missing from the data");
    // Every height can be read, and is a number.
    for x in [-29.0, 0.0, 29.0] {
        for z in [-29.0, 0.0, 29.0] {
            assert!(data.height_at(Vec2::new(x, z)).is_finite());
        }
    }
}

#[test]
fn rebuilding_leaves_nothing_behind() {
    let mut app = app();
    app.world_mut().spawn(small());
    settle(&mut app);
    let (all, used) = (everything(&mut app), assets(&app));
    // Other hills: guard rails come and go with the slopes, so only the same terrain
    // again must give the same world.
    for seed in [2, 3, 4, 5, 1] {
        recipe(&mut app).seed = seed;
        settle(&mut app);
    }
    assert_eq!(
        everything(&mut app),
        all,
        "entities were left by the builds"
    );
    assert_eq!(assets(&app), used, "assets were left by the builds");
}

#[test]
fn moving_props_and_shafts_builds_nothing() {
    let mut app = app();
    app.world_mut().spawn(small());
    settle(&mut app);
    let ground = entities::<With<GroundTile>>(&mut app);
    let generated = entities::<With<Generated>>(&mut app);
    let shafts = entities::<With<MeshMaterial3d<ShaftMaterial>>>(&mut app);
    // The first one of the recipe, at x = -10.
    let first = *shafts
        .iter()
        .find(|shaft| {
            let x = app.world().get::<Transform>(**shaft).unwrap().translation.x;
            (x + 10.0).abs() < 1e-3
        })
        .unwrap();
    let before = app.world().get::<Transform>(first).unwrap().translation;

    {
        let mut recipe = recipe(&mut app);
        recipe.light_shafts[0].position += Vec2::new(5.0, 0.0);
        recipe.props[0].position += Vec2::new(0.0, 3.0);
    }
    app.update();
    // Started nothing in the background.
    assert_eq!(count::<With<Building>>(&mut app), 0);
    settle(&mut app);

    assert_eq!(entities::<With<GroundTile>>(&mut app), ground);
    assert_eq!(entities::<With<Generated>>(&mut app), generated);
    assert_eq!(
        entities::<With<MeshMaterial3d<ShaftMaterial>>>(&mut app),
        shafts
    );
    let after = app.world().get::<Transform>(first).unwrap().translation;
    assert!(
        (after.x - before.x - 5.0).abs() < 1e-4,
        "the shaft did not move"
    );
}

#[test]
fn shafts_follow_the_recipe_and_the_sun() {
    let mut app = app();
    app.world_mut().spawn(small());
    settle(&mut app);
    recipe(&mut app)
        .light_shafts
        .push(LightShaft::new(Vec2::new(0.0, 20.0)));
    settle(&mut app);
    assert_eq!(count::<With<MeshMaterial3d<ShaftMaterial>>>(&mut app), 3);
    assert_eq!(assets(&app)[4], 3);

    recipe(&mut app).light_shafts.truncate(1);
    settle(&mut app);
    assert_eq!(count::<With<MeshMaterial3d<ShaftMaterial>>>(&mut app), 1);
    assert_eq!(assets(&app)[4], 1, "the materials of removed shafts stay");

    // Another hour, the same entities, turned towards the new sun.
    let shaft = entities::<With<MeshMaterial3d<ShaftMaterial>>>(&mut app)[0];
    let material = app
        .world()
        .get::<MeshMaterial3d<ShaftMaterial>>(shaft)
        .unwrap()
        .0
        .clone();
    let sun = |app: &App| {
        let materials = app.world().resource::<Assets<ShaftMaterial>>();
        materials.get(&material).unwrap().to_sun()
    };
    let morning = sun(&app);
    let entity = terrain(&mut app);
    app.world_mut()
        .get_mut::<AnimeTerrainStyle>(entity)
        .unwrap()
        .sun = Vec2::new(60.0, 20.0);
    settle(&mut app);
    assert_eq!(
        entities::<With<MeshMaterial3d<ShaftMaterial>>>(&mut app),
        vec![shaft]
    );
    assert!(
        sun(&app).distance(morning) > 0.1,
        "the shaft did not follow the sun"
    );
}

#[test]
fn a_new_style_builds_nothing() {
    let mut app = app();
    app.world_mut().spawn(small());
    settle(&mut app);
    let generated = entities::<With<Generated>>(&mut app);
    let used = assets(&app);

    let entity = terrain(&mut app);
    *app.world_mut()
        .get_mut::<AnimeTerrainStyle>(entity)
        .unwrap() = AnimeTerrainStyle::winter();
    app.update();
    assert_eq!(count::<With<Building>>(&mut app), 0);
    settle(&mut app);
    assert_eq!(entities::<With<Generated>>(&mut app), generated);
    assert_eq!(assets(&app), used);
}

#[test]
fn removing_a_terrain_removes_all_it_made() {
    let mut app = app();
    settle(&mut app);
    let (all, used) = (everything(&mut app), assets(&app));

    let entity = app.world_mut().spawn(small()).id();
    settle(&mut app);
    assert!(everything(&mut app) > all);
    app.world_mut().entity_mut(entity).despawn();
    for _ in 0..10 {
        app.update();
    }
    assert_eq!(everything(&mut app), all);
    assert_eq!(assets(&app), used, "assets were left by the terrain");
}

#[test]
fn two_terrains_keep_to_themselves() {
    let mut app = app();
    let a = app.world_mut().spawn(small()).id();
    let b = app
        .world_mut()
        .spawn((small(), Transform::from_xyz(100.0, 0.0, 0.0)))
        .id();
    settle(&mut app);
    let shafts = count::<With<MeshMaterial3d<ShaftMaterial>>>(&mut app);
    assert_eq!(shafts, 4);

    app.world_mut().entity_mut(a).despawn();
    for _ in 0..10 {
        app.update();
    }
    assert_eq!(count::<With<MeshMaterial3d<ShaftMaterial>>>(&mut app), 2);
    assert!(app.world().get::<TerrainData>(b).is_some());
    let children = app.world().get::<Children>(b).map_or(0, |c| c.len());
    assert!(children > 0, "the other terrain lost its scene");
}

#[test]
fn the_maps_that_come_with_the_crate_open_and_build() {
    for (name, props, shafts) in [("example", 1, 3), ("arboretum", 0, 4)] {
        let mut app = app();
        let file = app
            .world()
            .resource::<AssetServer>()
            .load(format!("maps/{name}.terrain"));
        app.world_mut().spawn(TerrainScene(file));
        settle(&mut app);
        let recipe = recipe(&mut app).clone();
        assert_eq!(recipe.props.len(), props, "{name}");
        assert_eq!(recipe.light_shafts.len(), shafts, "{name}");
        assert_eq!(
            count::<With<MeshMaterial3d<ShaftMaterial>>>(&mut app),
            shafts,
            "{name}"
        );
        let mut repaired = recipe.clone();
        repaired.repair();
        assert_eq!(repaired, recipe, "{name} holds values out of range");
    }
}
