//! Tests of the tools.

use super::*;
use crate::filter::Kind;

fn flat() -> AnimeTerrain {
    AnimeTerrain {
        height: bevy_anime_terrain::HeightSource::Flat,
        ..default()
    }
}

#[test]
fn brushes_shape_the_ground() {
    let (mut editor, mut terrain) = (Editor::default(), flat());
    for _ in 0..30 {
        sculpt(&mut editor, &mut terrain, Vec2::ZERO, Sculpt::Raise, 0.03);
    }
    let top = terrain.ground_height(Vec2::ZERO);
    assert!(top > 1.0 && terrain.ground_height(Vec2::X * 20.0) == 0.0);
    // Smoothing lowers the top, flattening brings everything to its level.
    editor.base.clear();
    for _ in 0..30 {
        sculpt(&mut editor, &mut terrain, Vec2::ZERO, Sculpt::Smooth, 0.03);
    }
    assert!(terrain.ground_height(Vec2::ZERO) < top);
    editor.level = 5.0;
    for _ in 0..200 {
        sculpt(&mut editor, &mut terrain, Vec2::ZERO, Sculpt::Flatten, 0.03);
    }
    assert!((terrain.ground_height(Vec2::ONE) - 5.0).abs() < 0.05);
}

#[test]
fn a_draft_can_be_changed_until_it_ends() {
    let mut editor = Editor::default();
    let mut document = Document::new(default(), None);
    let points = vec![Vec2::ZERO, Vec2::X * 30.0, Vec2::new(60.0, 20.0)];
    editor.draft = Some(Draft {
        before: default(),
        points,
        tangents: vec![],
    });
    assert!(undo_point(&mut editor, &mut document));
    assert_eq!(document.map.terrain.road_plan.roads[0].via.len(), 0);
    editor.finish_road(&mut document);
    assert!(editor.draft.is_none() && document.map.terrain.road_plan.roads.len() == 1);
}

#[test]
fn pulling_on_a_road_bends_it() {
    let mut editor = Editor::default();
    let mut terrain = flat();
    terrain
        .road_plan
        .draw(&[Vec2::X * -40.0, Vec2::X * 40.0], RoadProfile::lane(), 1.0);
    editor.selection = Selection::Road(0);
    drag(&mut editor, &mut terrain, Vec2::Y * 12.0, false);
    assert_eq!(editor.selection, Selection::Via(0, 0));
    assert_eq!(terrain.road_plan.roads[0].via, [Vec2::Y * 12.0]);
    editor.selection.delete(&mut terrain);
    assert!(terrain.road_plan.roads[0].via.is_empty());
}

#[test]
fn arrows_are_pulled_by_their_tip() {
    let mut terrain = flat();
    terrain
        .road_plan
        .draw(&[Vec2::X * -40.0, Vec2::X * 40.0], RoadProfile::lane(), 1.0);
    let mut editor = Editor {
        selection: Selection::Road(0),
        ..default()
    };
    // One at each end, towards the road.
    let shown = arrows(editor.selection, &terrain);
    assert_eq!(
        shown,
        [Selection::Arrow(0, 0, true), Selection::Arrow(0, 1, false)]
    );
    assert!(position(shown[1], &terrain).unwrap().x < 40.0);

    editor.selection = shown[1];
    drag(&mut editor, &mut terrain, Vec2::new(40.0, 20.0), false);
    assert_eq!(position(shown[1], &terrain), Some(Vec2::new(40.0, 20.0)));
    assert_eq!(terrain.road_plan.roads[0].tangent(1), Some(Vec2::Y * -20.0));
    // By steps of 15 degrees.
    drag(&mut editor, &mut terrain, Vec2::new(41.0, 20.0), true);
    let arrow = position(shown[1], &terrain).unwrap() - Vec2::X * 40.0;
    assert!((degrees(arrow) + 90.0).abs() < 1e-3);
    editor.selection.delete(&mut terrain);
    assert!(terrain.road_plan.roads[0].tangents.is_empty());
}

#[test]
fn picking_follows_the_filter() {
    let mut terrain = flat();
    terrain
        .road_plan
        .draw(&[Vec2::X * -40.0, Vec2::X * 40.0], RoadProfile::lane(), 1.0);
    terrain.props.push(Prop {
        asset: "cabin.glb".into(),
        ..default()
    });
    let pick = |filter: &Filter| {
        pick(
            Selection::Nothing,
            &terrain,
            filter,
            Some(Vec2::ZERO),
            Some(Vec2::ZERO),
            Some,
        )
    };
    let mut filter = Filter::default();
    assert_eq!(pick(&filter), Selection::Prop(0));
    filter.only(Kind::Roads);
    assert_eq!(pick(&filter), Selection::Road(0));
    filter.only(Kind::Landforms);
    assert_eq!(pick(&filter), Selection::Nothing);
}
