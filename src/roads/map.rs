//! The roads once fitted to the terrain, and what the ground asks of them.

use std::{collections::HashSet, sync::Arc};

use bevy::prelude::*;

use crate::data::smoothstep;

use super::{
    Node,
    fit::{bank, bridge_water, covered, fitted_knots, portals},
    places::mark,
    *,
};

/// What is painted at the end of a road. Same numbers in road.wesl.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    Nothing = 0,
    Stop = 1,
    Yield = 2,
    /// Only the crosswalk, if the road has some.
    Priority = 3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Knot {
    pub p: Vec2,
    pub direction: Vec2,
    /// Distance from the start of the road.
    pub along: f32,
    pub height: f32,
    /// The ground below, before the roads: the bed, under water.
    pub floor: f32,
}

/// A road, at its final height.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Track {
    pub profile: RoadProfile,
    pub knots: Vec<Knot>,
    pub marks: [Mark; 2],
    /// Guard rails at each knot, left then right: distance to the closest end of the rail,
    /// or nothing.
    pub rails: Vec<[Option<f32>; 2]>,
    /// Bridges and tunnels, in order, apart.
    pub spans: Vec<Span>,
}

/// A mouth of a tunnel.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Portal {
    /// Middle of the road at the mouth.
    pub center: Vec3,
    /// Into the tunnel, on the XZ plane.
    pub inward: Vec2,
    /// From the middle to the wall.
    pub half_width: f32,
    /// Of the walls, above the road, then of the vault above them.
    pub wall: f32,
    pub rise: f32,
    /// Height of the ground behind the front wall, every metre across, from the left.
    pub slope: Vec<f32>,
    /// What lies above the road at the mouth, from the left, on the same points.
    pub cut: Vec<f32>,
}

impl Track {
    /// The bridge or the tunnel the piece after a knot is part of.
    pub(crate) fn span_of(&self, piece: usize) -> Option<&Span> {
        self.spans
            .iter()
            .find(|span| span.from <= piece && piece < span.to)
    }

    /// Size of the inside of a tunnel: half its width, the height of its walls and the rise
    /// of its vault.
    pub(crate) fn bore(&self) -> (f32, f32, f32) {
        bore(&self.profile)
    }
}

pub(super) fn bore(profile: &RoadProfile) -> (f32, f32, f32) {
    let side = profile.side();
    let half = profile.half_width() + side.width + 0.4;
    (half, 4.8 + side.height, (half * 0.55).min(3.2))
}

/// Height of a curb.
pub(crate) const CURB: f32 = 0.15;
/// Width of the curb around a central island.
pub(crate) const ISLAND_CURB: f32 = 0.35;
/// How far from a road the ground can be reshaped.
const REACH: f32 = 32.0;
const BUCKET: f32 = 8.0;
/// Marks a place, rather than a piece of track, in the buckets.
const PLACE: u32 = 1 << 31;

/// The roads once fitted to the terrain, with a grid to find them quickly.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct RoadMap {
    pub tracks: Vec<Track>,
    pub places: Vec<Place>,
    pub drive_on_left: bool,
    pub signs: bool,
    pub size: Vec2,
    pub portals: Vec<Portal>,
    /// Track and first knot of each piece.
    pieces: Vec<(u32, u32)>,
    grid: UVec2,
    buckets: Vec<Vec<u32>>,
}

pub(super) struct Near {
    /// Beyond the edge of the asphalt. Negative on it.
    pub(super) asphalt: f32,
    /// Beyond the sidewalk or the shoulder.
    pub(super) outside: f32,
    /// Of the asphalt.
    pub(super) height: f32,
    pub(super) side: Side,
    /// Of the road, on the XZ plane.
    pub(super) slope: Vec2,
    pub(super) island: bool,
    /// On a bridge or in a tunnel, and how far from its nearest end.
    pub(super) structure: Option<(Structure, f32)>,
}

impl Near {
    /// Whether the road leaves the ground alone here: above a bridge, over a tunnel.
    fn aloof(&self) -> bool {
        match self.structure {
            Some((Structure::Bridge, inside)) => inside > ABUTMENT,
            Some((Structure::Tunnel, inside)) => inside > MOUTH,
            None => false,
        }
    }

    /// Whether this is the inside of a tunnel, under the ground.
    fn buried(&self) -> bool {
        matches!(self.structure, Some((Structure::Tunnel, _))) && self.aloof()
    }
}

impl RoadMap {
    pub(crate) fn new(
        network: &RoadNetwork,
        size: Vec2,
        water: Option<f32>,
        ground: impl Fn(Vec2) -> f32,
    ) -> Option<Arc<Self>> {
        // Degenerate roads leave their junctions closed.
        let routes: Vec<_> = network
            .routes
            .iter()
            .filter(|r| r.points.len() > 1)
            .collect();
        if routes.is_empty() {
            return None;
        }
        let dry = |h: f32, above: f32| water.map_or(h, |level| h.max(level + above));
        let natural = |p: Vec2| ground(p.clamp(-size * 0.5, size * 0.5));
        let ground = |p: Vec2| dry(natural(p), 0.7);

        let mut arms: Vec<Vec<Option<Arm>>> = network
            .nodes
            .iter()
            .map(|node| vec![None; node.arms.len()])
            .collect();
        for route in &routes {
            for joint in [route.start, route.end].into_iter().flatten() {
                let direction = network.nodes[joint.node].arms[joint.arm];
                arms[joint.node][joint.arm] = Some(Arm {
                    direction,
                    profile: route.profile,
                });
            }
        }
        let height_of = |node: &Node| {
            let radius = node.reach.max(4.0);
            let around = (0..24).map(|i| {
                let i = i as f32;
                ground(node.center + Vec2::from_angle(i * 2.4) * radius * (i / 24.0).sqrt())
            });
            around.sum::<f32>() / 24.0
        };
        let heights: Vec<f32> = network.nodes.iter().map(height_of).collect();

        let track = |route: &&Route| {
            let ends = [route.start, route.end];
            let (mut knots, mut spans) = fitted_knots(
                route,
                ends.map(|end| end.map(|joint| heights[joint.node])),
                &ground,
                &natural,
            );
            for knot in &mut knots {
                knot.height = dry(knot.height, 0.3);
            }
            if let Some(level) = water {
                bridge_water(&mut knots, &mut spans, level);
            }
            covered(&knots, &mut spans, &route.profile);
            let marks = ends.map(|end| {
                end.map_or(Mark::Nothing, |joint| {
                    mark(network.nodes[joint.node].kind, &arms[joint.node], joint.arm)
                })
            });
            Track {
                profile: route.profile,
                knots,
                marks,
                rails: Vec::new(),
                spans,
            }
        };
        let tracks = routes.iter().map(track).collect();
        let places =
            network
                .nodes
                .iter()
                .zip(&arms)
                .zip(&heights)
                .filter_map(|((node, arms), height)| {
                    Place::new(node, arms.iter().flatten().copied().collect(), *height)
                });

        let mut map = Self {
            tracks,
            places: places.collect(),
            drive_on_left: network.drive_on_left,
            signs: !network.hide_signs,
            size,
            ..default()
        };
        map.index();
        let rails: Vec<_> = map
            .tracks
            .iter()
            .map(|track| map.rails(track, &ground))
            .collect();
        for (track, rails) in map.tracks.iter_mut().zip(rails) {
            track.rails = rails;
        }
        map.portals = map
            .tracks
            .iter()
            .flat_map(|t| portals(t, &natural))
            .collect();
        for p in map.crossings() {
            warn!("two roads cross at {p} without a junction");
        }
        Some(Arc::new(map))
    }

    fn index(&mut self) {
        let (grid, half) = (
            (self.size / BUCKET).ceil().as_uvec2().max(UVec2::ONE),
            self.size * 0.5,
        );
        let mut buckets = vec![Vec::new(); (grid.x * grid.y) as usize];
        let mut add = |min: Vec2, max: Vec2, id: u32| {
            let min = ((min - REACH + half) / BUCKET)
                .floor()
                .max(Vec2::ZERO)
                .as_uvec2();
            let max = ((max + REACH + half) / BUCKET)
                .ceil()
                .max(Vec2::ZERO)
                .as_uvec2()
                .min(grid);
            for y in min.y..max.y {
                for x in min.x..max.x {
                    buckets[(y * grid.x + x) as usize].push(id);
                }
            }
        };
        let mut pieces = Vec::new();
        for (t, track) in self.tracks.iter().enumerate() {
            let wide = track.profile.half_width() + track.profile.side().width;
            for (i, w) in track.knots.windows(2).enumerate() {
                add(
                    w[0].p.min(w[1].p) - wide,
                    w[0].p.max(w[1].p) + wide,
                    pieces.len() as u32,
                );
                pieces.push((t as u32, i as u32));
            }
        }
        for (i, place) in self.places.iter().enumerate() {
            let wide = place.reach + 4.0;
            add(place.center - wide, place.center + wide, i as u32 | PLACE);
        }
        (self.grid, self.buckets, self.pieces) = (grid, buckets, pieces);
    }

    /// Rectangles outside of which two sets of roads shape the ground in the same way.
    pub(crate) fn changes(old: Option<&Self>, new: Option<&Self>, areas: &mut Vec<Rect>) {
        type Key = ([u32; 6], [u32; 4]);
        let key = |track: &Track, i: usize| -> Key {
            let (a, b) = (&track.knots[i], &track.knots[i + 1]);
            let (half, side) = (track.profile.half_width(), track.profile.side());
            // A road ends square, hence another shape around its ends.
            let tips = u32::from(i == 0) + 2 * u32::from(i + 2 == track.knots.len());
            // Nor do bridges and tunnels shape it the same way.
            let tips = tips
                + 4 * track
                    .span_of(i)
                    .map_or(0, |span| 1 + span.kind as u32 + 2 * (i - span.from) as u32);
            (
                [a.p.x, a.p.y, a.height, b.p.x, b.p.y, b.height].map(f32::to_bits),
                [
                    half.to_bits(),
                    side.width.to_bits(),
                    side.height.to_bits(),
                    tips,
                ],
            )
        };
        let pieces = |map: Option<&Self>| -> HashSet<Key> {
            let tracks = map.into_iter().flat_map(|map| &map.tracks);
            tracks
                .flat_map(|track| (0..track.knots.len() - 1).map(|i| key(track, i)))
                .collect()
        };
        for (map, other) in [(old, new), (new, old)] {
            let Some(map) = map else { continue };
            let known = pieces(other);
            for track in &map.tracks {
                let wide = track.profile.half_width() + track.profile.side().width + REACH;
                let mut area: Option<Rect> = None;
                for i in 0..track.knots.len() - 1 {
                    if known.contains(&key(track, i)) {
                        areas.extend(area.take());
                        continue;
                    }
                    let piece =
                        Rect::from_corners(track.knots[i].p, track.knots[i + 1].p).inflate(wide);
                    let joined = area.map_or(piece, |area| area.union(piece));
                    area = Some(joined);
                    // Long diagonals would cover too much ground in one piece.
                    if joined.size().max_element() > wide * 2.0 + 40.0 {
                        areas.extend(area.take());
                    }
                }
                areas.extend(area);
            }
            for place in &map.places {
                if !other.is_some_and(|other| other.places.contains(place)) {
                    let reach = Vec2::splat(place.reach + 4.0 + REACH);
                    areas.push(Rect::from_center_half_size(place.center, reach));
                }
            }
        }
    }

    fn cell(&self, p: Vec2) -> UVec2 {
        ((p + self.size * 0.5) / BUCKET)
            .max(Vec2::ZERO)
            .as_uvec2()
            .min(self.grid - 1)
    }

    fn bucket(&self, p: Vec2) -> &[u32] {
        let cell = self.cell(p);
        &self.buckets[(cell.y * self.grid.x + cell.x) as usize]
    }

    /// Whether a rectangle holds a road, or ground that one could have shaped.
    pub(crate) fn touches(&self, min: Vec2, max: Vec2) -> bool {
        let (min, max) = (self.cell(min), self.cell(max));
        (min.y..=max.y).any(|y| {
            (min.x..=max.x).any(|x| !self.buckets[(y * self.grid.x + x) as usize].is_empty())
        })
    }

    /// The nearest point of each road and place around.
    fn visit(&self, p: Vec2, mut found: impl FnMut(Near)) {
        // The pieces of a track follow each other.
        let mut best: Option<(u32, Near)> = None;
        for id in self.bucket(p) {
            if id & PLACE != 0 {
                found(self.places[(id ^ PLACE) as usize].near(p));
                continue;
            }
            let (t, i) = self.pieces[*id as usize];
            let near = self.tracks[t as usize].near(i as usize, p);
            match &mut best {
                Some((track, best)) if *track == t => {
                    if near.asphalt < best.asphalt {
                        *best = near;
                    }
                }
                _ => {
                    if let Some((_, near)) = best.replace((t, near)) {
                        found(near);
                    }
                }
            }
        }
        if let Some((_, near)) = best {
            found(near);
        }
    }

    /// Where a road needs guard rails. `ground` is the one before the roads.
    fn rails(&self, track: &Track, ground: &impl Fn(Vec2) -> f32) -> Vec<[Option<f32>; 2]> {
        /// Without a rail for less than this, it goes on.
        const GAP: f32 = 16.0;
        /// Shorter rails are left out.
        const SHORTEST: f32 = 10.0;
        let (knots, profile) = (&track.knots, &track.profile);
        let mut rails = vec![[None; 2]; knots.len()];
        if profile.guard_rails == GuardRails::None {
            return rails;
        }
        let (half, side) = (profile.half_width(), profile.side());
        // Sets the knots of every run of `from` shorter than a length.
        let flip_short = |on: &mut [bool], from: bool, shortest: f32, ends: bool| {
            let mut i = 0;
            while i < on.len() {
                let last = (i..on.len())
                    .take_while(|j| on[*j] == on[i])
                    .last()
                    .unwrap_or(i);
                let free = i > 0 && last + 1 < on.len();
                if on[i] == from && (free || ends) && knots[last].along - knots[i].along < shortest
                {
                    on[i..=last].fill(!from);
                }
                i = last + 1;
            }
        };
        for (s, sign) in [-1.0, 1.0].into_iter().enumerate() {
            let beside =
                |knot: &Knot, gap: f32| knot.p + right_of(knot.direction) * (half + gap) * sign;
            let needed = |i: usize| {
                let knot = &knots[i];
                // Always along a bridge, never in a tunnel.
                let span = track.spans.iter().find(|s| s.from <= i && i <= s.to);
                match span.map(|span| span.kind) {
                    Some(Structure::Bridge) => return true,
                    Some(Structure::Tunnel) => return false,
                    None => {}
                }
                // Outside of a sharp bend, where cars leave the road.
                let near = |j: &usize| (knots[*j].along - knot.along).abs() < 10.0;
                let before = (0..i).rev().take_while(near).last().unwrap_or(i);
                let after = (i..knots.len()).take_while(near).last().unwrap_or(i);
                let turn = knots[before].direction.angle_to(knots[after].direction);
                let outside = -turn * sign > 0.6;
                // Steep enough close by, or high enough a little further.
                let drops: &[(f32, f32)] = if outside {
                    &[(4.0, 0.5), (9.0, 1.0), (16.0, 2.0), (24.0, 4.0)]
                } else {
                    &[(4.0, 1.4), (9.0, 3.2)]
                };
                profile.guard_rails == GuardRails::Both
                    || drops.iter().any(|(far, drop)| {
                        knot.height - ground(beside(knot, side.width + far)) > *drop
                    })
            };
            let mut on: Vec<bool> = (0..knots.len()).map(needed).collect();
            flip_short(&mut on, false, GAP, false);
            // Never on another road, nor on the other leg of a hairpin. A bridge keeps
            // them above the road below.
            for (i, (on, knot)) in on.iter_mut().zip(knots).enumerate() {
                let gap = profile.rail_gap();
                let bridge = track.span_of(i.min(knots.len() - 2)).is_some_and(|span| {
                    span.kind == Structure::Bridge && i > span.from && i < span.to
                });
                // Slow: only where there would be a rail.
                *on = *on && (bridge || self.distance(beside(knot, gap)) > gap - side.width - 0.15);
            }
            flip_short(&mut on, true, SHORTEST, true);
            let mut i = 0;
            while i < on.len() {
                let last = (i..on.len())
                    .take_while(|j| on[*j] == on[i])
                    .last()
                    .unwrap_or(i);
                if on[i] {
                    for k in i..=last {
                        let along = knots[k].along;
                        rails[k][s] = Some((along - knots[i].along).min(knots[last].along - along));
                    }
                }
                i = last + 1;
            }
        }
        rails
    }

    /// Height and normal of the road or sidewalk at a point.
    pub(crate) fn surface(&self, p: Vec2) -> Option<(f32, Vec3)> {
        let mut best: Option<Near> = None;
        self.visit(p, |near| {
            // Deep in a tunnel, the surface is that of the mountain.
            if near.outside <= 0.0
                && !near.buried()
                && best.as_ref().is_none_or(|b| near.asphalt < b.asphalt)
            {
                best = Some(near);
            }
        });
        let near = best?;
        let side = if near.asphalt > 0.0 {
            near.side.height
        } else {
            0.0
        };
        Some((
            near.height + side,
            Vec3::new(-near.slope.x, 1.0, -near.slope.y).normalize(),
        ))
    }

    /// On the island of a roundabout, the distance to its curb.
    pub(crate) fn island_at(&self, p: Vec2) -> Option<f32> {
        let mut island = None;
        self.visit(p, |near| {
            if near.island {
                island = Some(near.outside);
            }
        });
        island
    }

    /// Distance to the nearest road on the ground, sidewalk included: negative on it.
    /// Plants grow under bridges and over tunnels.
    pub(crate) fn distance(&self, p: Vec2) -> f32 {
        let mut distance = f32::INFINITY;
        self.visit(p, |near| {
            // Nor in the mouth of a tunnel, which opens the ground.
            let mouth =
                matches!(near.structure, Some((Structure::Tunnel, inside)) if inside < MOUTH + 3.0);
            if !near.aloof() || mouth {
                distance = distance.min(near.outside);
            }
        });
        distance
    }

    /// Height of the ground once the roads are cut and filled. `cell` is the size of a
    /// quad of the ground.
    pub(crate) fn shape(&self, p: Vec2, natural: f32, cell: f32) -> f32 {
        let (mut low, mut high) = (f32::NEG_INFINITY, f32::INFINITY);
        let mut under: Option<f32> = None;
        let mut island = None;
        self.visit(p, |near| {
            if near.aloof() {
                return;
            }
            let level = near.height + near.side.height - 0.05;
            if near.island {
                // A gentle mound, which starts below the curb.
                let mound = 1.05 * smoothstep(0.0, 6.0, near.outside);
                island = Some(near.height - 0.05 + mound);
            } else if near.outside <= 0.0 {
                // Well under the asphalt, but not at the edge of the road, where that
                // would show.
                let width = if near.side.paved {
                    near.side.width
                } else {
                    f32::INFINITY
                };
                let (from, to) = ((cell * 1.5).min(width * 0.4), (cell * 2.5).min(width * 0.9));
                let drop = 0.35 + near.side.height.max(0.0);
                let level = level - drop * smoothstep(from, to, -near.outside);
                under = Some(under.map_or(level, |other| other.min(level)));
            } else {
                // Flat along the road, then steeper and steeper.
                let slope = bank(near.outside);
                low = low.max(level - slope);
                high = high.min(level + slope);
            }
        });
        if let Some(level) = under {
            level
        } else if let Some(height) = island {
            height
        } else if low > high {
            (low + high) * 0.5
        } else {
            natural.clamp(low, high)
        }
    }

    /// Where roads cross outside of the junctions, once for each pair of roads.
    pub(crate) fn crossings(&self) -> Vec<Vec2> {
        let mut crossings = Vec::new();
        let ends = |id: u32| {
            let (t, i) = self.pieces[id as usize];
            let knots = &self.tracks[t as usize].knots;
            (t, knots[i as usize].p, knots[i as usize + 1].p)
        };
        // Bridges and tunnels go over and under the other roads.
        let apart_from_the_ground = |id: u32| {
            let (t, i) = self.pieces[id as usize];
            self.tracks[t as usize].span_of(i as usize).is_some()
        };
        let side = |a: Vec2, b: Vec2, p: Vec2| (b - a).perp_dot(p - a);
        let mut seen = HashSet::new();
        for id in 0..self.pieces.len() as u32 {
            let (t, a, b) = ends(id);
            if apart_from_the_ground(id) {
                continue;
            }
            for other in self.bucket((a + b) * 0.5) {
                if other & PLACE != 0 || *other <= id || apart_from_the_ground(*other) {
                    continue;
                }
                let (u, c, d) = ends(*other);
                if u == t {
                    continue;
                }
                let apart = |a, b, c, d| (side(a, b, c) > 0.0) != (side(a, b, d) > 0.0);
                // A road may go on from the end of another.
                let tips = |t: u32| {
                    let knots = &self.tracks[t as usize].knots;
                    [knots[0].p, knots[knots.len() - 1].p]
                };
                let follow = tips(t).iter().any(|p| {
                    tips(u)
                        .iter()
                        .any(|q| p.distance(*q) < 0.01 && p.distance(a).min(p.distance(b)) < 0.01)
                });
                let cross = !follow && apart(a, b, c, d) && apart(c, d, a, b);
                if cross && seen.insert((t, u)) {
                    crossings.push(a);
                }
            }
        }
        crossings
    }
}

impl Track {
    fn near(&self, i: usize, p: Vec2) -> Near {
        let (a, b) = (&self.knots[i], &self.knots[i + 1]);
        let axis = b.p - a.p;
        let length = axis.length();
        let t = (p - a.p).dot(axis) / (length * length);
        let on = t.clamp(0.0, 1.0);
        let past = (t - on).abs() * length;
        // The road is cut square at its ends.
        let end = if t < 0.0 {
            i == 0
        } else {
            t > 1.0 && i + 2 == self.knots.len()
        };
        let lateral = if end {
            axis.perp_dot(p - a.p).abs() / length
        } else {
            p.distance(a.p + axis * on)
        };
        let beyond = |half: f32| {
            if end {
                (lateral - half).max(past)
            } else {
                lateral - half
            }
        };
        let (half, side) = (self.profile.half_width(), self.profile.side());
        let structure = self.span_of(i).map(|span| {
            let along = a.along + on * length;
            let inside =
                (along - self.knots[span.from].along).min(self.knots[span.to].along - along);
            (span.kind, inside)
        });
        Near {
            asphalt: beyond(half),
            outside: beyond(half + side.width),
            height: a.height.lerp(b.height, on),
            side,
            slope: axis / (length * length) * (b.height - a.height),
            island: false,
            structure,
        }
    }
}
