//! Tests of the roads: drawing, fitting, bridges, tunnels and places.

use std::sync::Arc;

use bevy::prelude::*;

use crate::data::smoothstep;

use super::{Node, *};

fn start() -> RoadEnd {
    RoadEnd::new(Vec2::new(-80.0, 0.0), Vec2::X, RoadProfile::country())
}

fn close(a: Vec2, b: Vec2) {
    assert!(a.distance(b) < 0.01, "{a} {b}");
}

#[test]
fn turns_go_the_right_way() {
    let mut roads = RoadNetwork::default();
    // Heading +X and seen from above, right is +Z.
    let end = roads.road(start()).straight(10.0).right(90.0, 20.0).stop();
    close(end.position, Vec2::new(-50.0, 20.0));
    close(end.direction, Vec2::Y);
    let end = roads.road(start()).left(90.0, 20.0).stop();
    close(end.position, Vec2::new(-60.0, -20.0));
    close(end.direction, Vec2::NEG_Y);
    let [left, ahead, right] = roads.road(start()).straight(20.0).crossroads();
    close(left.direction, Vec2::NEG_Y);
    close(ahead.direction, Vec2::X);
    close(right.direction, Vec2::Y);
    assert!(ahead.position.x > left.position.x && left.position.x > -60.0);
}

/// A roundabout, a crossroads and a dead end, on bumpy ground.
pub(crate) fn town() -> Arc<RoadMap> {
    let mut roads = RoadNetwork::default();
    let [left, ahead, right] = roads
        .road(start())
        .straight(30.0)
        .roundabout(15.0, [-90.0, 0.0, 90.0]);
    // The last exit is never used: that side must be closed.
    let [far_left, far_ahead, _] = roads
        .road(ahead.with_profile(RoadProfile::street()))
        .straight(25.0)
        .crossroads();
    roads.road(left).connect(far_left);
    roads.road(right).straight(10.0).dead_end(8.0);
    roads.road(far_ahead).straight(20.0);
    RoadMap::new(&roads, Vec2::splat(200.0), None, |p| {
        (p.x * 0.1).sin() * 3.0
    })
    .unwrap()
}

#[test]
fn guard_rails_stand_above_drops() {
    let rails = |guard_rails, ground: fn(Vec2) -> f32| {
        let mut roads = RoadNetwork::default();
        let profile = RoadProfile {
            guard_rails,
            ..RoadProfile::country()
        };
        roads
            .road(RoadEnd::new(Vec2::new(-80.0, 0.0), Vec2::X, profile))
            .straight(120.0);
        let map = RoadMap::new(&roads, Vec2::splat(200.0), None, ground).unwrap();
        [0, 1].map(|s| {
            map.tracks[0]
                .rails
                .iter()
                .filter(|rail| rail[s].is_some())
                .count()
        })
    };
    // Right of +X is +Z, where this ground goes down.
    let slope: fn(Vec2) -> f32 = |p| -0.6 * p.y;
    let [left, right] = rails(GuardRails::Drops, slope);
    assert!(left == 0 && right > 20, "{left} {right}");
    assert_eq!(rails(GuardRails::Drops, |_| 0.0), [0, 0]);
    assert_eq!(rails(GuardRails::None, slope), [0, 0]);
    let [left, right] = rails(GuardRails::Both, |_| 0.0);
    assert!(left == right && left > 20, "{left} {right}");
}

#[test]
fn guard_rails_go_around_bends() {
    let mut roads = RoadNetwork::default();
    let start = RoadEnd::new(Vec2::new(-60.0, 0.0), Vec2::X, RoadProfile::country());
    roads
        .road(start)
        .straight(60.0)
        .right(180.0, 9.0)
        .straight(60.0);
    // Level around the bend, then down towards +X: too gentle for a straight road.
    let ground = |p: Vec2| -0.2 * (p.x - 12.0).max(0.0);
    let map = RoadMap::new(&roads, Vec2::splat(200.0), None, ground).unwrap();
    let track = &map.tracks[0];
    let tip =
        (0..track.knots.len()).max_by(|a, b| track.knots[*a].p.x.total_cmp(&track.knots[*b].p.x));
    // Turning right, the outside is on the left.
    assert!(track.rails[tip.unwrap()][0].is_some() && track.rails[tip.unwrap()][1].is_none());
    assert_eq!(track.rails[5], [None; 2]);
}

#[test]
fn guard_rails_keep_off_the_roads() {
    let mut roads = RoadNetwork::default();
    let profile = RoadProfile {
        guard_rails: GuardRails::Both,
        ..RoadProfile::country()
    };
    let start = RoadEnd::new(Vec2::new(-60.0, 0.0), Vec2::X, profile);
    // A tight hairpin, then a crossroads.
    let end = roads
        .road(start)
        .straight(60.0)
        .right(180.0, 5.0)
        .straight(30.0)
        .crossroads();
    for end in end {
        roads.road(end).straight(20.0);
    }
    let map = RoadMap::new(&roads, Vec2::splat(200.0), None, |_| 0.0).unwrap();
    let mut count = 0;
    for track in &map.tracks {
        for (knot, rails) in track.knots.iter().zip(&track.rails) {
            for (rail, sign) in rails.iter().zip([-1.0, 1.0]) {
                if rail.is_some() {
                    let x = (profile.half_width() + profile.rail_gap()) * sign;
                    let p = knot.p + right_of(knot.direction) * x;
                    assert!(map.distance(p) > -0.45, "{p}");
                    count += 1;
                }
            }
        }
    }
    assert!(count > 50);
}

#[test]
fn crossings_are_found() {
    let crossings = |roads: &RoadNetwork| {
        RoadMap::new(roads, Vec2::splat(200.0), None, |_| 0.0)
            .unwrap()
            .crossings()
            .len()
    };
    let mut roads = RoadNetwork::default();
    // A road continued by another, with a bend, is fine.
    let end = roads.road(start()).straight(30.0).right(30.0, 20.0).stop();
    roads.road(end).left(30.0, 20.0).straight(30.0);
    assert_eq!(crossings(&roads), 0);
    // Exactly on a point of the first road.
    let across = RoadEnd::new(Vec2::new(-60.0, -20.0), Vec2::Y, RoadProfile::lane());
    roads.road(across).straight(40.0);
    assert_eq!(crossings(&roads), 1);
    assert!(town().crossings().is_empty());
}

/// A valley 20 metres deep, from -20 to 20 across X.
fn valley(p: Vec2) -> f32 {
    -20.0 * (1.0 - smoothstep(10.0, 20.0, p.x.abs()))
}

#[test]
fn a_bridge_spans_the_valley_and_leaves_it_alone() {
    let mut roads = RoadNetwork::default();
    roads
        .road(start())
        .straight(50.0)
        .bridge(|b| b.straight(60.0))
        .straight(50.0);
    let map = RoadMap::new(&roads, Vec2::splat(200.0), None, valley).unwrap();
    let track = &map.tracks[0];
    assert_eq!(track.spans.len(), 1);
    // Level across, as the two ends are.
    let deck = map.surface(Vec2::ZERO).unwrap().0;
    assert!(deck > -1.0, "{deck}");
    // The valley stays as it was, and grows plants.
    assert_eq!(map.shape(Vec2::ZERO, -20.0, 0.5), -20.0);
    assert!(map.distance(Vec2::ZERO) > 0.0);
    // Rails on both sides of the deck.
    let middle = track.knots.iter().position(|k| k.p.x >= 0.0).unwrap();
    assert!(track.rails[middle].iter().all(Option::is_some));
    // Without the bridge, the road dips and fills the valley.
    let mut low = RoadNetwork::default();
    low.road(start()).straight(160.0);
    let low = RoadMap::new(&low, Vec2::splat(200.0), None, valley).unwrap();
    assert!(low.surface(Vec2::ZERO).unwrap().0 < deck - 5.0);
    assert!(low.shape(Vec2::ZERO, -20.0, 0.5) > -20.0);
}

#[test]
fn a_hump_under_a_bridge_changes_what_grows_there() {
    let mut roads = RoadNetwork::default();
    roads
        .road(start())
        .straight(50.0)
        .bridge(|b| b.straight(60.0))
        .straight(50.0);
    let map = |ground: fn(Vec2) -> f32| RoadMap::new(&roads, Vec2::splat(200.0), None, ground);
    // Up to the deck, or nearly.
    let hump = |p: Vec2| valley(p).max(-0.8 - p.length());
    let changes = |old: &Option<Arc<RoadMap>>, new: &Option<Arc<RoadMap>>| {
        let mut areas = Vec::new();
        RoadMap::changes(old.as_deref(), new.as_deref(), &mut areas);
        areas
    };
    let (before, after) = (map(valley), map(hump));
    assert!(changes(&before, &map(valley)).is_empty());
    // On the side of the road too, away from the hump.
    let side = Vec2::new(0.0, 3.0);
    assert!(changes(&before, &after).iter().any(|a| a.contains(side)));
}

#[test]
fn a_tunnel_goes_through_the_hill() {
    let hill = |p: Vec2| -valley(p);
    let mut roads = RoadNetwork::default();
    // From the foot of the slope on one side to the other.
    roads
        .road(start())
        .straight(65.0)
        .tunnel(|t| t.straight(30.0))
        .straight(65.0);
    let map = RoadMap::new(&roads, Vec2::splat(200.0), None, hill).unwrap();
    // Under the hill, which keeps its top: the surface there is the hill's.
    assert!(map.surface(Vec2::ZERO).is_none());
    assert_eq!(map.shape(Vec2::ZERO, 20.0, 0.5), 20.0);
    // But the road is there, at the height of its ends, well under the top.
    let middle = map.tracks[0].knots.iter().find(|k| k.p.x >= 0.0).unwrap();
    assert!((middle.height - 10.0).abs() < 1.0, "{}", middle.height);
    // Two mouths, facing each other, with the hill behind their front wall.
    assert_eq!(map.portals.len(), 2);
    let [a, b] = [&map.portals[0], &map.portals[1]];
    assert!(a.inward.dot(b.inward) < -0.99);
    assert!(a.slope[FRONT as usize] > a.center.y + a.wall);
    // At the mouth, the ground is still cut.
    let mouth = a.center.xz() + a.inward * (MOUTH * 0.5);
    let cut = map.shape(mouth, 10.0, 0.5);
    assert!(cut < map.surface(mouth).unwrap().0 - 0.2, "{cut}");
}

#[test]
fn water_is_crossed_on_a_bridge() {
    // Water from -15 to 15, the bed 3 metres down.
    let lake = |p: Vec2| -3.0 * (1.0 - smoothstep(10.0, 20.0, p.x.abs())) + 0.5;
    let mut roads = RoadNetwork::default();
    roads.road(start()).straight(160.0);
    let map = RoadMap::new(&roads, Vec2::splat(200.0), Some(0.0), lake).unwrap();
    let span = map.tracks[0].spans[0];
    assert_eq!(
        (span.kind, map.tracks[0].spans.len()),
        (Structure::Bridge, 1)
    );
    // From one bank to the other, high above the water in the middle.
    let knots = &map.tracks[0].knots;
    assert!(knots[span.from].floor > 0.0 && knots[span.to].floor > 0.0);
    assert!(map.surface(Vec2::ZERO).unwrap().0 > 2.0);
    // The water stays: no causeway.
    assert_eq!(map.shape(Vec2::ZERO, -2.5, 0.5), -2.5);
}

#[test]
fn a_bridge_goes_over_a_road() {
    let mut roads = RoadNetwork::default();
    roads
        .road(start())
        .straight(60.0)
        .bridge(|b| b.straight(40.0))
        .straight(60.0);
    let across = RoadEnd::new(Vec2::new(0.0, -80.0), Vec2::Y, RoadProfile::lane());
    roads.road(across).straight(160.0);
    let map = RoadMap::new(&roads, Vec2::splat(200.0), None, |_| 0.0).unwrap();
    assert!(map.crossings().is_empty());
    // Below it, the other road is on the ground.
    assert!(map.distance(Vec2::ZERO) < 0.0);
}

#[test]
fn old_maps_have_no_bridges() {
    let route =
        r#"(profile: (), points: [((0, 0), (1, 0)), ((1, 0), (1, 0))], start: None, end: None)"#;
    let route: Route = ron::from_str(route).unwrap();
    assert!(route.spans.is_empty());
}

#[test]
fn unused_exits_are_closed() {
    let map = town();
    assert_eq!(
        map.places.iter().map(|p| p.arms.len()).collect::<Vec<_>>(),
        [4, 3, 1]
    );
    assert_eq!(map.tracks[0].marks, [Mark::Nothing, Mark::Yield]);
    // Straight through the crossroads, then the side road.
    assert_eq!(map.tracks[1].marks, [Mark::Yield, Mark::Priority]);
    assert_eq!(map.tracks[2].marks, [Mark::Yield, Mark::Stop]);
}

#[test]
fn surface_is_continuous_and_above_the_ground() {
    let map = town();
    for track in &map.tracks {
        for w in track.knots.windows(2) {
            let (a, b) = (
                map.surface(w[0].p).unwrap().0,
                map.surface(w[1].p).unwrap().0,
            );
            assert!((a - b).abs() < 0.5, "{a} {b} at {}", w[0].p);
            assert!(map.shape(w[0].p, 50.0, 0.5) < a - 0.1);
        }
    }
    for place in &map.places {
        for arm in &place.arms {
            let mouth = place.center + arm.direction * place.reach;
            assert!((map.surface(mouth).unwrap().0 - place.height).abs() < 0.05);
            assert!(map.distance(mouth) < -2.0);
        }
    }
}

#[test]
fn island_is_planted_and_the_far_ground_untouched() {
    let map = town();
    let ring = &map.places[0];
    assert!(map.surface(ring.center).is_none() && map.distance(ring.center) > 0.0);
    assert!(map.surface(ring.center + Vec2::splat(8.0)).is_some());
    assert!(map.shape(ring.center, -20.0, 0.5) > ring.height);
    assert_eq!(map.shape(Vec2::new(90.0, 90.0), 12.5, 0.5), 12.5);
}

#[test]
fn roads_leaving_together_make_a_small_junction() {
    // The edges used to meet kilometres away: the mesh took all the memory.
    for angle in [0.0, 1e-7, 1e-5, 1e-3, 0.02, 0.1, 0.3] {
        let arm = |direction: Vec2| Arm {
            direction,
            profile: RoadProfile::country(),
        };
        let arms = vec![arm(Vec2::X), arm(Vec2::from_angle(angle)), arm(Vec2::NEG_X)];
        let node = Node {
            kind: NodeKind::Junction,
            center: Vec2::ZERO,
            reach: 20.0,
            arms: arms.iter().map(|arm| arm.direction).collect(),
        };
        let place = Place::new(&node, arms, 0.0).unwrap();
        let edges: Vec<_> = place.corners.iter().flatten().collect();
        assert!(edges.len() < 500, "{angle}: {} points", edges.len());
        let far = edges.iter().map(|edge| edge.p.length()).fold(0.0, f32::max);
        assert!(
            far < 60.0 && edges.iter().all(|edge| edge.p.is_finite()),
            "{angle}: {far} m"
        );
    }
}

#[test]
fn asphalt_is_on_the_inner_side_of_corners() {
    for place in &town().places {
        for edge in place.corners.iter().flatten() {
            assert!(edge.p.is_finite() && edge.inward.is_normalized());
            assert!(
                place.near(edge.p + edge.inward * 0.3).asphalt < 0.0,
                "{}",
                edge.p
            );
            assert!(
                place.near(edge.p - edge.inward * 0.3).asphalt > 0.0,
                "{}",
                edge.p
            );
        }
    }
}
