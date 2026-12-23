//! Places where roads meet, and the edges of their corners.

use std::f32::consts::TAU;

use bevy::prelude::*;

use crate::data::smoothstep;

use super::{
    Node,
    map::{Near, REACH},
    *,
};

/// Outer edge of the asphalt of a place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct EdgePoint {
    pub p: Vec2,
    pub inward: Vec2,
    pub side: Side,
    /// 1 where the edge is painted.
    pub line: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Arm {
    pub direction: Vec2,
    pub profile: RoadProfile,
}

/// Where roads meet, level at its final height.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Place {
    pub kind: NodeKind,
    pub center: Vec2,
    pub height: f32,
    pub reach: f32,
    pub arms: Vec<Arm>,
    /// The edge between each arm and the next one, turning right around the centre.
    pub corners: Vec<Vec<EdgePoint>>,
    /// Radius of the hole of the asphalt, 0 if there is none.
    pub hole: f32,
    /// `corners`, closed, and a bit longer on each arm.
    polygon: Vec<(Vec2, Side)>,
}

/// The straightest way through a junction has priority.
pub(super) fn mark(kind: NodeKind, arms: &[Option<Arm>], arm: usize) -> Mark {
    match kind {
        NodeKind::Splice | NodeKind::Circle { .. } => return Mark::Nothing,
        NodeKind::Roundabout { .. } => return Mark::Yield,
        NodeKind::Junction => {}
    }
    let mut through: Option<(f32, usize, usize)> = None;
    for (i, a) in arms.iter().enumerate() {
        for (j, b) in arms.iter().enumerate().skip(i + 1) {
            let (Some(a), Some(b)) = (a, b) else { continue };
            let bend = a.direction.dot(b.direction);
            // Between two equal ways, the first one stays.
            if bend < through.map_or(-0.8, |(best, ..)| best - 0.01) {
                through = Some((bend, i, j));
            }
        }
    }
    match through {
        Some((_, i, j)) if arm == i || arm == j => Mark::Priority,
        Some(_) => Mark::Stop,
        None => Mark::Yield,
    }
}

impl Place {
    pub(super) fn new(node: &Node, mut arms: Vec<Arm>, height: f32) -> Option<Self> {
        if arms.is_empty() || node.kind == NodeKind::Splice {
            return None;
        }
        arms.sort_by(|a, b| a.direction.to_angle().total_cmp(&b.direction.to_angle()));
        let lanes = arms.iter().map(|arm| arm.profile.lanes).max().unwrap_or(1);
        let hole = match node.kind {
            NodeKind::Roundabout { radius } => {
                (radius - if lanes > 2 { 8.5 } else { 6.5 }).max(radius * 0.3)
            }
            _ => 0.0,
        };
        let corners: Vec<_> = (0..arms.len())
            .map(|i| corner(node, &arms[i], &arms[(i + 1) % arms.len()], arms.len() == 1))
            .collect();
        let mut polygon = Vec::new();
        for (i, corner) in corners.iter().enumerate() {
            // Reach into the roads, so that their ends are not seen as edges.
            let (first, last) = (corner[0], corner[corner.len() - 1]);
            polygon.push((first.p + arms[i].direction * 3.0, first.side));
            polygon.extend(corner.iter().map(|edge| (edge.p, edge.side)));
            polygon.push((
                last.p + arms[(i + 1) % arms.len()].direction * 3.0,
                last.side,
            ));
        }
        Some(Self {
            kind: node.kind,
            center: node.center,
            height,
            reach: node.reach,
            arms,
            corners,
            hole,
            polygon,
        })
    }

    /// All of its ground, sidewalks included.
    pub(super) fn bounds(&self) -> Rect {
        let around = |(p, side): &(Vec2, Side)| {
            Rect::from_center_half_size(*p, Vec2::splat(side.width.max(0.0)))
        };
        let areas = self.polygon.iter().map(around);
        areas
            .reduce(|a, b| a.union(b))
            .unwrap_or(Rect::from_center_half_size(self.center, Vec2::ZERO))
    }

    /// Where it may shape the ground.
    pub(super) fn around(&self) -> Rect {
        // An absurd recipe may ask for less than nothing.
        let reach = (self.reach + 4.0 + REACH).max(0.0);
        Rect::from_center_half_size(self.center, Vec2::splat(reach))
    }

    pub(super) fn near(&self, p: Vec2) -> Near {
        let from_center = p.distance(self.center);
        let mut near = Near {
            asphalt: 0.0,
            outside: 0.0,
            height: self.height,
            side: Side {
                width: ISLAND_CURB,
                height: CURB,
                paved: true,
            },
            slope: Vec2::ZERO,
            island: false,
            structure: None,
            room: 0.0,
        };
        if self.hole > 0.0 && from_center < self.hole + 3.0 {
            near.asphalt = self.hole - from_center;
            near.outside = near.asphalt - ISLAND_CURB;
            near.island = near.outside > 0.0;
            return near;
        }
        let (mut distance, mut inside) = (f32::INFINITY, false);
        for (i, (a, side_a)) in self.polygon.iter().enumerate() {
            let (b, side_b) = self.polygon[(i + 1) % self.polygon.len()];
            let axis = b - a;
            let t = ((p - a).dot(axis) / axis.length_squared().max(1e-9)).clamp(0.0, 1.0);
            let d = p.distance(a + axis * t);
            if d < distance {
                (distance, near.side) = (d, Side::mix(*side_a, side_b, t));
            }
            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / axis.y * axis.x {
                inside = !inside;
            }
        }
        near.asphalt = if inside { -distance } else { distance };
        near.outside = near.asphalt - near.side.width;
        near
    }
}

/// How far past the end of a junction the edges of two roads can meet, in metres.
const FAR_TIP: f32 = 12.0;

/// The edge from one arm to the next one on its right. `alone` if they are the same.
fn corner(node: &Node, a: &Arm, b: &Arm, alone: bool) -> Vec<EdgePoint> {
    let (u, v, c) = (a.direction, b.direction, node.center);
    let gap = if alone {
        TAU
    } else {
        (v.to_angle() - u.to_angle()).rem_euclid(TAU)
    };
    let (half_a, half_b) = (a.profile.half_width(), b.profile.half_width());
    let start = c + u * node.reach + right_of(u) * half_a;
    let end = c + v * node.reach - right_of(v) * half_b;
    let mut path = vec![start];
    let curve = |a, b, c, d| bezier(a, b, c, d, 0.7).into_iter().map(|(p, _)| p);
    let handle = node.reach * 0.6;
    let wide = curve(start, start - u * handle, end - v * handle, end);
    match node.kind {
        NodeKind::Splice => {}
        NodeKind::Junction if gap > 3.0 => path.extend(wide),
        NodeKind::Junction => {
            // Where the two edges would meet without a rounded corner.
            let (from, to) = (c + right_of(u) * half_a, c - right_of(v) * half_b);
            let tip = from + u * ((to - from).perp_dot(v) / u.perp_dot(v));
            let room = (start - tip).dot(u).min((end - tip).dot(v));
            // The edges of two roads that leave almost together meet far away, or never:
            // there is no corner between them.
            if (-FAR_TIP..node.reach + 5.0 * FAR_TIP).contains(&room) {
                let room = room.max(0.01);
                let radius = a.profile.corner_radius.max(b.profile.corner_radius);
                let cut = (radius / (gap * 0.5).tan()).min(room);
                // As close as possible to an arc of a circle.
                let sweep = TAU * 0.5 - gap;
                let handle = cut * (1.0 - 4.0 / 3.0 * (sweep * 0.25).tan() / (sweep * 0.5).tan());
                path.push(tip + u * cut);
                path.extend(curve(
                    tip + u * cut,
                    tip + u * handle,
                    tip + v * handle,
                    tip + v * cut,
                ));
            }
        }
        NodeKind::Roundabout { radius } | NodeKind::Circle { radius } => {
            // Smaller entries if the arms are close to each other.
            let mut fillet = entry_radius(&a.profile).max(entry_radius(&b.profile));
            let reach = |half: f32, fillet: f32| circle_reach(radius, half, fillet);
            let spread = |half: f32, fillet: f32| (half + fillet).atan2(reach(half, fillet));
            let fits = |f: f32| {
                spread(half_a, f) + spread(half_b, f) < gap - 0.02
                    && reach(half_a, f).max(reach(half_b, f)) <= node.reach
            };
            while fillet > 0.3 && !fits(fillet) {
                fillet *= 0.85;
            }
            if fits(fillet) {
                let mut arc = |center: Vec2, radius: f32, from: f32, to: f32| {
                    let steps = ((to - from).abs() * radius / 0.8).ceil().max(2.0) as u32;
                    path.extend((0..=steps).map(|i| {
                        let angle = u.to_angle() + from.lerp(to, i as f32 / steps as f32);
                        center + Vec2::from_angle(angle) * radius
                    }));
                };
                let quarter = TAU / 4.0;
                let (from, to) = (spread(half_a, fillet), gap - spread(half_b, fillet));
                let around =
                    |angle: f32| c + Vec2::from_angle(u.to_angle() + angle) * (radius + fillet);
                arc(around(from), fillet, -quarter, from - 2.0 * quarter);
                arc(c, radius, from, to);
                arc(around(to), fillet, to + 2.0 * quarter, gap + quarter);
            } else {
                path.extend(wide);
            }
        }
    }
    path.push(end);
    path.dedup_by(|a, b| a.distance(*b) < 0.02);

    let (side_a, side_b) = (a.profile.side(), b.profile.side());
    let line = |profile: &RoadProfile| f32::from(profile.edge_lines);
    let last = path.len() - 1;
    (0..=last)
        .map(|i| {
            let along = match i {
                0 => -u,
                _ if i == last => v,
                _ => (path[i + 1] - path[i - 1]).normalize_or(v),
            };
            let t = smoothstep(0.2, 0.8, i as f32 / last.max(1) as f32);
            EdgePoint {
                p: path[i],
                inward: right_of(along),
                side: Side::mix(side_a, side_b, t),
                line: line(&a.profile).lerp(line(&b.profile), t),
            }
        })
        .collect()
}
