//! The roads as drawn: ends, junctions, routes, and the pen that draws them.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::*;

/// A place where a road can start or arrive: free, or an exit of a junction.
#[derive(Clone, Debug)]
pub struct RoadEnd {
    pub(super) position: Vec2,
    pub(super) direction: Vec2,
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

/// What carries a road over a valley or through a mountain. See [`RoadPen::bridge`] and
/// [`RoadPen::tunnel`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Structure {
    Bridge,
    Tunnel,
}

/// A bridge or a tunnel, from one point of a road to another: in a [`Route`], indices of
/// its points; in a [`Track`], of its knots.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Span {
    pub kind: Structure,
    pub from: usize,
    pub to: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Route {
    pub profile: RoadProfile,
    /// Positions and directions, about one metre apart.
    pub points: Vec<(Vec2, Vec2)>,
    pub start: Option<Joint>,
    pub end: Option<Joint>,
    /// Older maps have none.
    #[serde(default)]
    pub spans: Vec<Span>,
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
            spans: Vec::new(),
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

    /// A bridge, drawn with the pieces of `draw`: the road goes from one end to the other
    /// at a steady slope, whatever the ground below, which it leaves as it is.
    ///
    /// ```
    /// # use bevy::prelude::*;
    /// # use bevy_anime_terrain::prelude::*;
    /// # let mut roads = RoadNetwork::default();
    /// # let start = RoadEnd::new(Vec2::ZERO, Vec2::X, RoadProfile::country());
    /// roads.road(start).straight(20.0).bridge(|b| b.straight(60.0)).straight(20.0);
    /// ```
    ///
    /// A road over water becomes a bridge by itself. Over another road, there is no need
    /// for a junction.
    pub fn bridge(self, draw: impl FnOnce(Self) -> Self) -> Self {
        self.structure(Structure::Bridge, draw)
    }

    /// A tunnel, drawn with the pieces of `draw`, any of them: the road goes from one end
    /// to the other at a steady slope, under the ground, which it leaves as it is. Start
    /// and end it at the foot of the slope.
    pub fn tunnel(self, draw: impl FnOnce(Self) -> Self) -> Self {
        self.structure(Structure::Tunnel, draw)
    }

    fn structure(self, kind: Structure, draw: impl FnOnce(Self) -> Self) -> Self {
        let from = self.network.routes[self.route].points.len() - 1;
        let pen = draw(self);
        let route = &mut pen.network.routes[pen.route];
        let to = route.points.len() - 1;
        if to > from {
            route.spans.push(Span { kind, from, to });
        }
        pen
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
