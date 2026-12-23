//! The roads once fitted to the terrain, and what the ground asks of them.

use std::{collections::HashSet, sync::Arc};

use bevy::prelude::*;

use crate::data::smoothstep;

use super::{
    Node,
    fit::{bank, bridge_water, covered, fitted_knots, portals, raised},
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
pub(super) const REACH: f32 = 32.0;
/// How far from a road what grows needs to know it, with some room.
const CLOSE: f32 = 2.0;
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
    pieces: Vec<Piece>,
    grid: UVec2,
    /// What is within [`REACH`] of each cell of the grid, then within [`CLOSE`].
    around: Buckets,
    close: Buckets,
}

/// What a grid finds in each of its cells, one cell after the other.
#[derive(Clone, Debug, Default, PartialEq)]
struct Buckets {
    /// Where each cell ends in `ids`.
    ends: Vec<u32>,
    ids: Vec<u32>,
}

impl Buckets {
    /// `areas` are in metres from the first corner of the grid.
    fn new(grid: UVec2, areas: &[(Rect, u32)]) -> Self {
        let cells = |area: Rect| {
            let low = (area.min / BUCKET).floor().max(Vec2::ZERO).as_uvec2();
            let high = (area.max / BUCKET).ceil().max(Vec2::ZERO).as_uvec2();
            let high = high.min(grid);
            (low.y..high.y)
                .flat_map(move |y| (low.x..high.x).map(move |x| (y * grid.x + x) as usize))
        };
        let mut ends = vec![0; (grid.x * grid.y) as usize];
        for cell in areas.iter().flat_map(|(area, _)| cells(*area)) {
            ends[cell] += 1;
        }
        // Where each starts, until it is filled.
        let mut count = 0;
        for end in &mut ends {
            (*end, count) = (count, count + *end);
        }
        let mut ids = vec![0; count as usize];
        for (area, id) in areas {
            for cell in cells(*area) {
                ids[ends[cell] as usize] = *id;
                ends[cell] += 1;
            }
        }
        Self { ends, ids }
    }

    fn at(&self, cell: usize) -> &[u32] {
        let start = cell.checked_sub(1).map_or(0, |last| self.ends[last]);
        &self.ids[start as usize..self.ends[cell] as usize]
    }
}

/// The straight line from a knot of a track to the next, with what each measure needs.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Piece {
    track: u32,
    /// The first one.
    knot: u32,
    from: Vec2,
    axis: Vec2,
    length: f32,
    /// Of the asphalt.
    half_width: f32,
    /// Whether the track starts here, and whether it ends here.
    tips: [bool; 2],
}

/// Where a point is from a [`Piece`].
#[derive(Clone, Copy)]
struct Measure {
    /// Along the piece, from 0 to 1.
    on: f32,
    /// From its middle line.
    lateral: f32,
    /// Beyond the end of the road, which is cut square.
    past: Option<f32>,
    /// See [`Near::asphalt`].
    asphalt: f32,
}

impl Piece {
    fn measure(&self, p: Vec2) -> Measure {
        let t = (p - self.from).dot(self.axis) / (self.length * self.length);
        let on = t.clamp(0.0, 1.0);
        let end = if t < 0.0 {
            self.tips[0]
        } else {
            t > 1.0 && self.tips[1]
        };
        let lateral = if end {
            self.axis.perp_dot(p - self.from).abs() / self.length
        } else {
            p.distance(self.from + self.axis * on)
        };
        let mut found = Measure {
            on,
            lateral,
            past: end.then(|| (t - on).abs() * self.length),
            asphalt: 0.0,
        };
        found.asphalt = found.beyond(self.half_width);
        found
    }
}

impl Measure {
    /// Beyond the edge of a road of this width. Negative on it.
    fn beyond(&self, half_width: f32) -> f32 {
        let aside = self.lateral - half_width;
        self.past.map_or(aside, |past| aside.max(past))
    }
}

/// What the roads leave to what grows at a point.
pub(crate) struct Clearance {
    /// On the island of a roundabout, the distance to its curb.
    pub island: Option<f32>,
    /// To the nearest road on the ground, sidewalk included: negative on it. Beyond a metre,
    /// only that it is further. Plants grow over tunnels, and under bridges that leave them room.
    pub distance: f32,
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
    /// From the ground, before the roads, up to the asphalt.
    pub(super) room: f32,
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
            raised(&knots, &mut spans, water);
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
        let half = self.size * 0.5;
        let (mut around, mut close) = (Vec::new(), Vec::new());
        self.pieces.clear();
        for (t, track) in (0..).zip(&self.tracks) {
            let half_width = track.profile.half_width();
            let wide = half_width + track.profile.side().width;
            for (i, w) in track.knots.windows(2).enumerate() {
                let axis = w[1].p - w[0].p;
                let id = self.pieces.len() as u32;
                let area = Rect::from_corners(w[0].p + half, w[1].p + half).inflate(wide);
                around.push((area.inflate(REACH), id));
                close.push((area.inflate(CLOSE), id));
                self.pieces.push(Piece {
                    track: t,
                    knot: i as u32,
                    from: w[0].p,
                    axis,
                    length: axis.length(),
                    half_width,
                    tips: [i == 0, i + 2 == track.knots.len()],
                });
            }
        }
        for (i, place) in (0..).zip(&self.places) {
            let area = place.around();
            let area = Rect::from_corners(area.min + half, area.max + half);
            around.push((area, i | PLACE));
            let area = place.bounds();
            let area = Rect::from_corners(area.min + half, area.max + half);
            close.push((area.inflate(CLOSE), i | PLACE));
        }
        self.grid = (self.size / BUCKET).ceil().as_uvec2().max(UVec2::ONE);
        self.around = Buckets::new(self.grid, &around);
        self.close = Buckets::new(self.grid, &close);
    }

    /// Rectangles outside of which two sets of roads shape the ground in the same way.
    pub(crate) fn changes(old: Option<&Self>, new: Option<&Self>, areas: &mut Vec<Rect>) {
        type Key = ([u32; 6], [u32; 4], [u32; 2]);
        let key = |track: &Track, i: usize| -> Key {
            let (a, b) = (&track.knots[i], &track.knots[i + 1]);
            let (half, side) = (track.profile.half_width(), track.profile.side());
            // A road ends square, hence another shape around its ends.
            let tips = u32::from(i == 0) + 2 * u32::from(i + 2 == track.knots.len());
            // What grows under a bridge depends on the room there.
            let bridge = track
                .span_of(i)
                .is_some_and(|span| span.kind == Structure::Bridge);
            let floors = if bridge { [a.floor, b.floor] } else { [0.0; 2] };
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
                floors.map(f32::to_bits),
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
                    areas.push(place.around());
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

    fn bucket<'a>(&self, buckets: &'a Buckets, p: Vec2) -> &'a [u32] {
        let cell = self.cell(p);
        buckets.at((cell.y * self.grid.x + cell.x) as usize)
    }

    /// Whether a rectangle holds a road, or ground that one could have shaped.
    pub(crate) fn touches(&self, min: Vec2, max: Vec2) -> bool {
        let (min, max) = (self.cell(min), self.cell(max));
        (min.y..=max.y).any(|y| {
            (min.x..=max.x).any(|x| !self.around.at((y * self.grid.x + x) as usize).is_empty())
        })
    }

    /// The nearest point of each road and place among some of them.
    fn visit(&self, buckets: &Buckets, p: Vec2, mut found: impl FnMut(Near)) {
        // The pieces of a track follow each other.
        let mut best: Option<(&Piece, Measure)> = None;
        let near =
            |(piece, at): (&Piece, Measure)| self.tracks[piece.track as usize].near(piece, at);
        for id in self.bucket(buckets, p) {
            if id & PLACE != 0 {
                found(self.places[(id ^ PLACE) as usize].near(p));
                continue;
            }
            let piece = &self.pieces[*id as usize];
            let at = piece.measure(p);
            match &mut best {
                Some((other, nearest)) if other.track == piece.track => {
                    if at.asphalt < nearest.asphalt {
                        best = Some((piece, at));
                    }
                }
                _ => {
                    if let Some(last) = best.replace((piece, at)) {
                        found(near(last));
                    }
                }
            }
        }
        if let Some(last) = best {
            found(near(last));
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
        self.visit(&self.close, p, |near| {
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

    /// See [`Clearance::distance`].
    pub(crate) fn distance(&self, p: Vec2) -> f32 {
        self.clearance(p).distance
    }

    pub(crate) fn clearance(&self, p: Vec2) -> Clearance {
        let mut found = Clearance {
            island: None,
            distance: f32::INFINITY,
        };
        self.visit(&self.close, p, |near| {
            if near.island {
                found.island = Some(near.outside);
            }
            let bare = match near.structure {
                Some((Structure::Bridge, _)) => near.room < ROOM,
                // The mouth opens the ground.
                Some((Structure::Tunnel, inside)) => inside < MOUTH + 3.0,
                None => true,
            };
            if bare || !near.aloof() {
                found.distance = found.distance.min(near.outside);
            }
        });
        found
    }

    /// Height of the ground once the roads are cut and filled. `cell` is the size of a
    /// quad of the ground.
    pub(crate) fn shape(&self, p: Vec2, natural: f32, cell: f32) -> f32 {
        let (mut low, mut high) = (f32::NEG_INFINITY, f32::INFINITY);
        let mut under: Option<f32> = None;
        let mut island = None;
        self.visit(&self.around, p, |near| {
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
            let piece = &self.pieces[id as usize];
            let knots = &self.tracks[piece.track as usize].knots;
            let i = piece.knot as usize;
            (piece.track, knots[i].p, knots[i + 1].p)
        };
        // Bridges and tunnels go over and under the other roads.
        let apart_from_the_ground = |id: u32| {
            let piece = &self.pieces[id as usize];
            let track = &self.tracks[piece.track as usize];
            track.span_of(piece.knot as usize).is_some()
        };
        let side = |a: Vec2, b: Vec2, p: Vec2| (b - a).perp_dot(p - a);
        let mut seen = HashSet::new();
        for id in 0..self.pieces.len() as u32 {
            let (t, a, b) = ends(id);
            if apart_from_the_ground(id) {
                continue;
            }
            for other in self.bucket(&self.around, (a + b) * 0.5) {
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
    fn near(&self, piece: &Piece, at: Measure) -> Near {
        let i = piece.knot as usize;
        let (a, b, length) = (&self.knots[i], &self.knots[i + 1], piece.length);
        let side = self.profile.side();
        let structure = self.span_of(i).map(|span| {
            let along = a.along + at.on * length;
            let inside =
                (along - self.knots[span.from].along).min(self.knots[span.to].along - along);
            (span.kind, inside)
        });
        Near {
            asphalt: at.asphalt,
            outside: at.beyond(piece.half_width + side.width),
            height: a.height.lerp(b.height, at.on),
            side,
            slope: piece.axis / (length * length) * (b.height - a.height),
            island: false,
            structure,
            room: (a.height - a.floor).lerp(b.height - b.floor, at.on),
        }
    }
}
