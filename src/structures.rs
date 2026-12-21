//! Bridges and tunnels: the deck, piers and abutments of a bridge, the vault of a tunnel
//! and the front wall of its mouths. The road itself is drawn as anywhere else.

use bevy::prelude::*;

use crate::{
    road_mesh::{Builder, Matter, Vertex, at, flat, rgb},
    roads::{ABUTMENT, FRONT, Portal, RoadMap, Span, Structure, Track, right_of},
};

/// Thickness of a bridge under its asphalt.
const DECK: f32 = 1.1;
/// Greatest distance between two piers.
const PIERS: f32 = 24.0;
/// Thickness of the front wall of a tunnel.
const WALL: f32 = 0.8;
/// How much the opening of the front wall is narrower than the vault, which is made of
/// straight pieces: none of the ground behind shows between them.
const OVERLAP: f32 = 0.15;

fn painted(p: Vec3, normal: Vec3, color: Vec3) -> Vertex {
    Vertex {
        p,
        normal,
        uv: Vec2::ZERO,
        to_end: 0.0,
        data: color.extend(Matter::Paint as u32 as f32),
    }
}

/// The bridges and tunnels of a track.
pub(crate) fn structures(builder: &mut Builder, map: &RoadMap, track: &Track) {
    for span in &track.spans {
        match span.kind {
            Structure::Bridge => bridge(builder, map, track, span),
            Structure::Tunnel => vault(builder, track, span),
        }
    }
}

fn bridge(builder: &mut Builder, map: &RoadMap, track: &Track, span: &Span) {
    let (concrete, under) = (rgb(0xB9, 0xB5, 0xAC), rgb(0x8A, 0x87, 0x82));
    let side = track.profile.side();
    // Just beyond the bank under the shoulder: see `side_section`.
    let edge = track.profile.half_width() + side.width + 0.15;
    let knots = &track.knots[span.from..=span.to];

    // Sides and underside of the deck.
    let rows: Vec<Vec<Vertex>> = knots
        .iter()
        .map(|knot| {
            let right = flat(right_of(knot.direction));
            let (top, bottom) = (knot.height + side.height - 0.02, knot.height - DECK);
            let p = |x: f32, y: f32| at(knot.p, y) + right * x;
            vec![
                painted(p(-edge, top), -right, concrete),
                painted(p(-edge, bottom), -right, concrete),
                painted(p(-edge, bottom), Vec3::NEG_Y, under),
                painted(p(edge, bottom), Vec3::NEG_Y, under),
                painted(p(edge, bottom), right, concrete),
                painted(p(edge, top), right, concrete),
            ]
        })
        .collect();
    builder.sweep(&rows);

    let (start, end) = (knots[0].along, knots[knots.len() - 1].along);
    let nearest = |along: f32| {
        knots
            .iter()
            .min_by(|a, b| (a.along - along).abs().total_cmp(&(b.along - along).abs()))
            .unwrap()
    };
    // Piers, evenly spaced, down into the ground or the bed of the water.
    let count = ((end - start) / PIERS).floor() as usize;
    for j in 1..=count {
        let knot = nearest(start + (end - start) * j as f32 / (count + 1) as f32);
        let (bottom, foot) = (knot.height - DECK, knot.floor - 1.5);
        // Not on a road below.
        if bottom - foot < 1.5 || map.distance(knot.p) < 1.0 {
            continue;
        }
        let (right, forward) = (flat(right_of(knot.direction)), flat(knot.direction));
        let half = (bottom - foot) * 0.5;
        builder.cuboid(
            at(knot.p, foot + half),
            [right * edge * 0.45, Vec3::Y * half, forward * 0.65],
            under,
        );
        builder.cuboid(
            at(knot.p, bottom - 0.3),
            [right * edge * 0.9, Vec3::Y * 0.3, forward * 0.8],
            concrete,
        );
    }

    // Abutments, where the bank of the road stops: they hide its end.
    for (knot, inward) in [
        (&knots[0], knots[0].direction),
        (&knots[knots.len() - 1], -knots[knots.len() - 1].direction),
    ] {
        let top = knot.height - DECK + 0.05;
        let bottom = knot.floor.min(top) - 2.5;
        let (right, forward) = (flat(right_of(inward)), flat(inward));
        let half = (top - bottom) * 0.5;
        builder.cuboid(
            at(knot.p + inward * ABUTMENT, bottom + half),
            [right * (edge + 0.4), Vec3::Y * half, forward * 1.6],
            under,
        );
    }
}

/// Inside a tunnel: walls and a vault over the road, and a floor out to the walls.
fn vault(builder: &mut Builder, track: &Track, span: &Span) {
    let (stone, shoulder) = (rgb(0x9C, 0x98, 0x90), rgb(0x7A, 0x77, 0x72));
    let (half, wall, rise) = track.bore();
    let side = track.profile.side();
    let edge = track.profile.half_width() + side.width;
    let floor = side.height - 0.02;
    // Each segment, from the left: two points across and up, and their normal.
    let mut outline: Vec<[(Vec2, Vec2); 2]> = vec![
        [
            (Vec2::new(-edge, floor), Vec2::Y),
            (Vec2::new(-half, floor), Vec2::Y),
        ],
        [
            (Vec2::new(-half, floor), Vec2::X),
            (Vec2::new(-half, wall), Vec2::X),
        ],
    ];
    const STEPS: usize = 12;
    let arch = |i: usize| {
        let angle = std::f32::consts::PI * (1.0 - i as f32 / STEPS as f32);
        let (x, y) = (half * angle.cos(), wall + rise * angle.sin());
        // Towards the inside of the ellipse.
        let normal = -Vec2::new(x / (half * half), (y - wall) / (rise * rise)).normalize();
        (Vec2::new(x, y), normal)
    };
    for i in 0..STEPS {
        outline.push([arch(i), arch(i + 1)]);
    }
    outline.push([
        (Vec2::new(half, wall), -Vec2::X),
        (Vec2::new(half, floor), -Vec2::X),
    ]);
    outline.push([
        (Vec2::new(half, floor), Vec2::Y),
        (Vec2::new(edge, floor), Vec2::Y),
    ]);

    let rows: Vec<Vec<Vertex>> = track.knots[span.from..=span.to]
        .iter()
        .map(|knot| {
            let right = flat(right_of(knot.direction));
            let point = |(p, normal): (Vec2, Vec2)| {
                let color = if normal == Vec2::Y { shoulder } else { stone };
                painted(
                    at(knot.p, knot.height + p.y) + right * p.x,
                    (right * normal.x + Vec3::Y * normal.y).normalize(),
                    color,
                )
            };
            outline.iter().flat_map(|s| s.map(point)).collect()
        })
        .collect();
    builder.sweep(&rows);
}

/// The front wall of a mouth of a tunnel, from the cut of the road up to above the slope
/// of the mountain, with the opening of the vault.
pub(crate) fn front_wall(builder: &mut Builder, portal: &Portal) {
    let (stone, top_stone) = (rgb(0xAE, 0xA8, 0x9C), rgb(0x8E, 0x8A, 0x82));
    let right = flat(right_of(portal.inward));
    let (out, inward) = (-flat(portal.inward), flat(portal.inward));
    let base = portal.center.y;
    let arch_top = base + portal.wall + portal.rise;
    // Across, every metre, as in `Portal`.
    let sample = |values: &[f32], x: f32| {
        let f = (x + FRONT).clamp(0.0, 2.0 * FRONT);
        let i = (f.floor() as usize).min(values.len() - 2);
        values[i].lerp(values[i + 1], f - i as f32)
    };
    let top = |x: f32| {
        let slope = sample(&portal.slope, x);
        let around = x.abs() < portal.half_width + 1.5;
        if around {
            Some(slope.max(arch_top + 1.0) + 0.4)
        } else {
            (slope > sample(&portal.cut, x) + 0.3).then_some(slope + 0.4)
        }
    };
    let half = portal.half_width - OVERLAP;
    let opening = |x: f32| {
        let t = (x / half).clamp(-1.0, 1.0);
        base + portal.wall + (portal.rise - OVERLAP) * (1.0 - t * t).sqrt()
    };
    let point = |x: f32, y: f32| at(portal.center.xz(), y) + right * x;
    let mut xs: Vec<f32> = (0..=(FRONT as usize * 4))
        .map(|i| i as f32 * 0.5 - FRONT)
        .chain([-half, half])
        .collect();
    xs.sort_by(f32::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    for pair in xs.windows(2) {
        let [x0, x1] = [pair[0], pair[1]];
        let (Some(t0), Some(t1)) = (top(x0), top(x1)) else {
            continue;
        };
        let middle = (x0 + x1) * 0.5;
        let lower = |x: f32| {
            if middle.abs() < half {
                opening(x)
            } else {
                sample(&portal.cut, x) - 1.0
            }
        };
        let (l0, l1) = (lower(x0), lower(x1));
        if t0 > l0 && t1 > l1 {
            builder.fan(
                &[point(x0, l0), point(x1, l1), point(x1, t1), point(x0, t0)],
                out,
                stone,
            );
        }
        // Its top, as thick as the wall.
        builder.fan(
            &[
                point(x0, t0),
                point(x1, t1),
                point(x1, t1) + inward * WALL,
                point(x0, t0) + inward * WALL,
            ],
            Vec3::Y,
            top_stone,
        );
    }
}
