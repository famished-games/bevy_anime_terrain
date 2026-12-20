//! Modern roads: how they are laid out, and how they reshape the ground.

use std::{collections::HashSet, f32::consts::TAU, sync::Arc};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::data::smoothstep;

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
    fn mix(a: Self, b: Self, t: f32) -> Self {
        Self {
            width: a.width.lerp(b.width, t),
            height: a.height.lerp(b.height, t),
            paved: a.paved || b.paved,
        }
    }
}

/// A place where a road can start or arrive: free, or an exit of a junction.
#[derive(Clone, Debug)]
pub struct RoadEnd {
    position: Vec2,
    direction: Vec2,
    profile: RoadProfile,
    joint: Option<Joint>,
}

/// An arm of a node.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Joint {
    pub node: usize,
    pub arm: usize,
}

impl RoadEnd {
    /// `position` and `direction` are on the XZ plane, local to the terrain.
    pub fn new(position: Vec2, direction: Vec2, profile: RoadProfile) -> Self {
        Self {
            position,
            direction: direction.normalize_or(Vec2::X),
            profile,
            joint: None,
        }
    }

    /// The same end, for a road of another kind.
    pub fn with_profile(self, profile: RoadProfile) -> Self {
        Self { profile, ..self }
    }

    pub fn position(&self) -> Vec2 {
        self.position
    }

    /// Where a road starting here goes.
    pub fn direction(&self) -> Vec2 {
        self.direction
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum NodeKind {
    /// Two roads end to end.
    Splice,
    Junction,
    Roundabout {
        radius: f32,
    },
    /// The turning circle of a dead end.
    Circle {
        radius: f32,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Node {
    pub kind: NodeKind,
    pub center: Vec2,
    /// From the centre to where the roads start.
    pub reach: f32,
    /// Away from the centre.
    pub arms: Vec<Vec2>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Route {
    pub profile: RoadProfile,
    /// Positions and directions, about one metre apart.
    pub points: Vec<(Vec2, Vec2)>,
    pub start: Option<Joint>,
    pub end: Option<Joint>,
}

/// The roads of a terrain, drawn piece after piece:
///
/// ```
/// use bevy::prelude::*;
/// use bevy_anime_terrain::prelude::*;
///
/// let mut roads = RoadNetwork::default();
/// let start = RoadEnd::new(Vec2::new(-90.0, 0.0), Vec2::X, RoadProfile::country());
/// // Angles are in degrees: negative to the left, positive to the right.
/// let [left, ahead, right] =
///     roads.road(start).straight(30.0).left(45.0, 25.0).roundabout(14.0, [-90.0, 0.0, 90.0]);
/// roads.road(left).straight(40.0).dead_end(8.0);
/// // Joins two exits with a smooth curve.
/// roads.road(ahead).connect(right);
/// ```
///
/// Exits that no road leaves from are closed. Roads must only cross at junctions.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoadNetwork {
    pub(crate) routes: Vec<Route>,
    pub(crate) nodes: Vec<Node>,
    /// Signs and stop lines go to the other side.
    pub drive_on_left: bool,
    /// No signs at the junctions.
    pub hide_signs: bool,
}

/// A road being drawn. It is part of the network as soon as it is drawn.
pub struct RoadPen<'a> {
    network: &'a mut RoadNetwork,
    route: usize,
    position: Vec2,
    direction: Vec2,
    profile: RoadProfile,
}

impl RoadNetwork {
    pub fn is_empty(&self) -> bool {
        self.routes.is_empty()
    }

    /// Adds the roads of another network.
    pub(crate) fn append(&mut self, other: Self) {
        let first = self.nodes.len();
        let shifted = |joint: Option<Joint>| {
            joint.map(|j| Joint {
                node: j.node + first,
                ..j
            })
        };
        self.nodes.extend(other.nodes);
        self.routes
            .extend(other.routes.into_iter().map(|route| Route {
                start: shifted(route.start),
                end: shifted(route.end),
                ..route
            }));
    }

    /// Starts a road.
    pub fn road(&mut self, from: RoadEnd) -> RoadPen<'_> {
        self.routes.push(Route {
            profile: from.profile,
            points: vec![(from.position, from.direction)],
            start: from.joint,
            end: None,
        });
        RoadPen {
            route: self.routes.len() - 1,
            position: from.position,
            direction: from.direction,
            profile: from.profile,
            network: self,
        }
    }
}

/// On the XZ plane, seen from above.
pub(crate) fn right_of(d: Vec2) -> Vec2 {
    Vec2::new(-d.y, d.x)
}

/// Positive angles turn right.
fn turned(d: Vec2, degrees: f32) -> Vec2 {
    let a = degrees.to_radians();
    d * a.cos() + right_of(d) * a.sin()
}

/// A cubic curve, as points about `step` metres apart with their directions. The first
/// point is left out.
pub(crate) fn bezier(a: Vec2, b: Vec2, c: Vec2, d: Vec2, step: f32) -> Vec<(Vec2, Vec2)> {
    let steps = ((a.distance(b) + b.distance(c) + c.distance(d)) / step)
        .ceil()
        .max(2.0) as u32;
    (1..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let u = 1.0 - t;
            let p = a * u * u * u + b * 3.0 * u * u * t + c * 3.0 * u * t * t + d * t * t * t;
            let slope = (b - a) * u * u + (c - b) * 2.0 * u * t + (d - c) * t * t;
            (p, slope.normalize_or(d - a))
        })
        .collect()
}

/// Distance from the centre at which the corners of a circle of `radius` meet a road.
pub(crate) fn circle_reach(radius: f32, half: f32, corner: f32) -> f32 {
    ((radius + corner).powi(2) - (half + corner).powi(2))
        .max(0.0)
        .sqrt()
}

/// Corner radius of the entries of a roundabout: wider than the ones of a crossroads.
pub(crate) fn entry_radius(profile: &RoadProfile) -> f32 {
    profile.corner_radius.max(9.0)
}

impl RoadPen<'_> {
    fn push(&mut self, position: Vec2, direction: Vec2) {
        self.network.routes[self.route]
            .points
            .push((position, direction));
        (self.position, self.direction) = (position, direction);
    }

    pub fn straight(mut self, length: f32) -> Self {
        let (from, direction) = (self.position, self.direction);
        let steps = length.max(0.0).ceil() as u32;
        for i in 1..=steps {
            self.push(
                from + direction * length * i as f32 / steps as f32,
                direction,
            );
        }
        self
    }

    /// Turns left by `degrees`, on an arc of `radius` metres.
    pub fn left(self, degrees: f32, radius: f32) -> Self {
        self.turn(-degrees.abs(), radius)
    }

    /// Turns right by `degrees`, on an arc of `radius` metres.
    pub fn right(self, degrees: f32, radius: f32) -> Self {
        self.turn(degrees.abs(), radius)
    }

    /// Turns by `degrees`: to the left if negative, to the right if positive.
    pub fn turn(mut self, degrees: f32, radius: f32) -> Self {
        // Any tighter and the inner edge would fold over itself.
        let radius = radius.max(self.profile.half_width() + self.profile.side().width + 0.5);
        let side = right_of(self.direction) * degrees.signum() * radius;
        let (center, start) = (self.position + side, self.direction);
        let steps = (degrees.abs().to_radians() * radius).ceil() as u32;
        for i in 1..=steps {
            let angle = degrees * i as f32 / steps as f32;
            self.push(center - turned(side, angle), turned(start, angle));
        }
        self
    }

    /// A smooth curve to any point, arriving in `direction`.
    pub fn curve_to(mut self, position: Vec2, direction: Vec2) -> Self {
        let direction = direction.normalize_or(self.direction);
        let from = self.position;
        let handle = from.distance(position) * 0.4;
        let (b, c) = (
            from + self.direction * handle,
            position - direction * handle,
        );
        for (p, d) in bezier(from, b, c, position, 1.0) {
            self.push(p, d);
        }
        self
    }

    /// Ends the road on another end, such as an exit of a junction, with a smooth curve.
    pub fn connect(mut self, to: RoadEnd) {
        self = self.curve_to(to.position, -to.direction);
        self.network.routes[self.route].end = to.joint;
    }

    /// Stops here. The returned end continues the road, possibly with another profile. The
    /// change is sudden: between different widths, a junction or a roundabout looks better.
    pub fn stop(self) -> RoadEnd {
        let [end] = self.node(NodeKind::Splice, [0.0]);
        end
    }

    /// Four roads: returns the exits on the left, ahead and on the right.
    pub fn crossroads(self) -> [RoadEnd; 3] {
        self.junction([-90.0, 0.0, 90.0])
    }

    /// The road ends on another one: returns its left and right sides.
    pub fn t_junction(self) -> [RoadEnd; 2] {
        self.junction([-90.0, 90.0])
    }

    /// A side road on the left: returns the exits ahead and on the left.
    pub fn side_road_left(self) -> [RoadEnd; 2] {
        self.junction([0.0, -90.0])
    }

    /// A side road on the right: returns the exits ahead and on the right.
    pub fn side_road_right(self) -> [RoadEnd; 2] {
        self.junction([0.0, 90.0])
    }

    /// Any junction. Each exit is an angle from the road ahead, in degrees: negative to
    /// the left, positive to the right. Keep them at least 30 degrees apart.
    pub fn junction<const N: usize>(self, exits: [f32; N]) -> [RoadEnd; N] {
        self.node(NodeKind::Junction, exits)
    }

    /// A roundabout, `radius` metres to the outer edge of the ring. Exits are as in
    /// [`Self::junction`].
    pub fn roundabout<const N: usize>(self, radius: f32, exits: [f32; N]) -> [RoadEnd; N] {
        let radius = radius.max(self.profile.half_width() * 1.5 + 5.0);
        self.node(NodeKind::Roundabout { radius }, exits)
    }

    /// Ends on a turning circle.
    pub fn dead_end(self, radius: f32) {
        let radius = radius.max(self.profile.half_width() + 1.0);
        let [] = self.node(NodeKind::Circle { radius }, []);
    }

    fn node<const N: usize>(mut self, kind: NodeKind, exits: [f32; N]) -> [RoadEnd; N] {
        let points = &self.network.routes[self.route].points;
        let length: f32 = points.windows(2).map(|w| w[0].0.distance(w[1].0)).sum();
        if length < 6.0 {
            self = self.straight(6.0 - length);
        }
        let ahead = self.direction;
        let arms: Vec<_> = [-ahead]
            .into_iter()
            .chain(exits.map(|degrees| turned(ahead, degrees)))
            .collect();
        let half = self.profile.half_width();
        let reach = match kind {
            NodeKind::Splice => 0.0,
            NodeKind::Roundabout { radius } | NodeKind::Circle { radius } => {
                circle_reach(radius, half, entry_radius(&self.profile)) + 0.2
            }
            NodeKind::Junction => {
                let mut reach = half + 2.0;
                for (i, a) in arms.iter().enumerate() {
                    for b in &arms[..i] {
                        let gap = a.angle_to(*b).abs().max(0.4);
                        if gap < 3.0 {
                            let corner = half + self.profile.corner_radius;
                            reach = reach.max(corner / (gap * 0.5).tan());
                        }
                    }
                }
                reach + 0.2
            }
        };
        let center = self.position + ahead * reach;
        let node = self.network.nodes.len();
        self.network.routes[self.route].end = Some(Joint { node, arm: 0 });
        let ends = std::array::from_fn(|i| RoadEnd {
            position: center + arms[i + 1] * reach,
            direction: arms[i + 1],
            profile: self.profile,
            joint: Some(Joint { node, arm: i + 1 }),
        });
        self.network.nodes.push(Node {
            kind,
            center,
            reach,
            arms,
        });
        ends
    }
}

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
}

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
    /// Track and first knot of each piece.
    pieces: Vec<(u32, u32)>,
    grid: UVec2,
    buckets: Vec<Vec<u32>>,
}

struct Near {
    /// Beyond the edge of the asphalt. Negative on it.
    asphalt: f32,
    /// Beyond the sidewalk or the shoulder.
    outside: f32,
    /// Of the asphalt.
    height: f32,
    side: Side,
    /// Of the road, on the XZ plane.
    slope: Vec2,
    island: bool,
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
        let ground = |p: Vec2| dry(ground(p.clamp(-size * 0.5, size * 0.5)), 0.7);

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
            let mut knots = fitted_knots(
                route,
                ends.map(|end| end.map(|joint| heights[joint.node])),
                &ground,
            );
            for knot in &mut knots {
                knot.height = dry(knot.height, 0.3);
            }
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
            // Never on another road, nor on the other leg of a hairpin.
            for (on, knot) in on.iter_mut().zip(knots) {
                let gap = profile.rail_gap();
                // Slow: only where there would be a rail.
                *on = *on && self.distance(beside(knot, gap)) > gap - side.width - 0.15;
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
            if near.outside <= 0.0 && best.as_ref().is_none_or(|b| near.asphalt < b.asphalt) {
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

    /// Distance to the nearest road, sidewalk included: negative on it.
    pub(crate) fn distance(&self, p: Vec2) -> f32 {
        let mut distance = f32::INFINITY;
        self.visit(p, |near| distance = distance.min(near.outside));
        distance
    }

    /// Height of the ground once the roads are cut and filled. `cell` is the size of a
    /// quad of the ground.
    pub(crate) fn shape(&self, p: Vec2, natural: f32, cell: f32) -> f32 {
        let (mut low, mut high) = (f32::NEG_INFINITY, f32::INFINITY);
        let mut under: Option<f32> = None;
        let mut island = None;
        self.visit(p, |near| {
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
                let o = near.outside;
                let slope = 0.55 * o * o / (o + 2.5) + 0.02 * o * o;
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
        let side = |a: Vec2, b: Vec2, p: Vec2| (b - a).perp_dot(p - a);
        let mut seen = HashSet::new();
        for id in 0..self.pieces.len() as u32 {
            let (t, a, b) = ends(id);
            for other in self.bucket((a + b) * 0.5) {
                if other & PLACE != 0 || *other <= id {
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

/// Follows the ground without its bumps, and meets the places at their own height.
fn fitted_knots(
    route: &Route,
    pinned: [Option<f32>; 2],
    ground: &impl Fn(Vec2) -> f32,
) -> Vec<Knot> {
    let mut knots: Vec<Knot> = Vec::with_capacity(route.points.len());
    for (p, direction) in &route.points {
        let along = match knots.last() {
            Some(last) if last.p.distance(*p) < 1e-3 => continue,
            Some(last) => last.along + last.p.distance(*p),
            None => 0.0,
        };
        knots.push(Knot {
            p: *p,
            direction: *direction,
            along,
            height: 0.0,
        });
    }
    let raw: Vec<f32> = knots.iter().map(|knot| ground(knot.p)).collect();
    let sigma = route.profile.smoothing.max(0.1) * 0.5;
    let window = (sigma * 3.0).ceil() as usize;
    let length = knots.last().map_or(0.0, |knot| knot.along);
    let smooth = |here: f32, from: usize| {
        let (mut sum, mut total) = (0.0, 0.0);
        let mut add = |height: f32, distance: f32| {
            let weight = (-0.5 * (distance / sigma).powi(2)).exp();
            sum += height * weight;
            total += weight;
        };
        for j in from.saturating_sub(window)..(from + window + 1).min(knots.len()) {
            add(raw[j], knots[j].along - here);
        }
        // A place is level: as if the road went on at its height.
        for (pin, distance) in pinned.into_iter().zip([here, length - here]) {
            for beyond in 1..=window {
                if let Some(pin) = pin {
                    add(pin, distance + beyond as f32);
                }
            }
        }
        sum / total
    };
    let mut heights: Vec<f32> = (0..knots.len())
        .map(|i| smooth(knots[i].along, i))
        .collect();
    // What is still missing at each end, spread along the road.
    let ends = [heights[0], heights[heights.len() - 1]];
    let blend = length.clamp(0.01, 40.0);
    for (height, knot) in heights.iter_mut().zip(&knots) {
        for ((pin, end), distance) in pinned
            .into_iter()
            .zip(ends)
            .zip([knot.along, length - knot.along])
        {
            *height += pin.map_or(0.0, |pin| {
                (pin - end) * (1.0 - smoothstep(0.0, blend, distance))
            });
        }
    }
    for (knot, height) in knots.iter_mut().zip(heights) {
        knot.height = height;
    }
    knots
}

/// The straightest way through a junction has priority.
fn mark(kind: NodeKind, arms: &[Option<Arm>], arm: usize) -> Mark {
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
        Near {
            asphalt: beyond(half),
            outside: beyond(half + side.width),
            height: a.height.lerp(b.height, on),
            side,
            slope: axis / (length * length) * (b.height - a.height),
            island: false,
        }
    }
}

impl Place {
    fn new(node: &Node, mut arms: Vec<Arm>, height: f32) -> Option<Self> {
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

    fn near(&self, p: Vec2) -> Near {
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

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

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
        let tip = (0..track.knots.len())
            .max_by(|a, b| track.knots[*a].p.x.total_cmp(&track.knots[*b].p.x));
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
}
