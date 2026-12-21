//! Roads as a plan of points and links, that can be edited. Junctions are deduced from it.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::roads::{
    Joint, Node, NodeKind, RoadNetwork, RoadProfile, Route, Span, Structure, bezier, circle_reach,
    entry_radius,
};

/// What happens at a point where roads start, end or meet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum PlanNodeKind {
    /// A junction from three roads up, else nothing.
    #[default]
    Auto,
    /// `radius` to the outer edge of the ring.
    Roundabout { radius: f32 },
    /// The turning circle of a dead end.
    DeadEnd { radius: f32 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlanNode {
    /// On the XZ plane.
    pub position: Vec2,
    #[serde(default)]
    pub kind: PlanNodeKind,
}

/// A road between two nodes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlanRoad {
    pub from: usize,
    pub to: usize,
    /// Points the road passes through, smoothly.
    #[serde(default)]
    pub via: Vec<Vec2>,
    /// Arrows of the spline, as in a CAD software, for each point from `from` to `to`: the
    /// direction of travel there, and how far it is held, in metres. `None`, or a missing
    /// one, is smooth by itself. See [`RoadPlan::set_tangent`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tangents: Vec<Option<Vec2>>,
    #[serde(default)]
    pub profile: RoadProfile,
    /// The whole road is a bridge or a tunnel. Cut it with a node where one starts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structure: Option<Structure>,
}

impl PlanRoad {
    /// Number of points, ends included.
    pub fn points(&self) -> usize {
        self.via.len() + 2
    }

    /// The arrow set at a point, if any.
    pub fn tangent(&self, point: usize) -> Option<Vec2> {
        self.tangents.get(point).copied().flatten()
    }

    fn put_tangent(&mut self, point: usize, tangent: Option<Vec2>) {
        self.tangents.resize(self.points(), None);
        self.tangents[point] = tangent.filter(|t| t.length() > 0.01);
        if self.tangents.iter().all(Option::is_none) {
            self.tangents.clear();
        }
    }

    /// Adds a point to pass through, after `segment` others.
    pub fn insert_via(&mut self, segment: usize, position: Vec2) {
        if !self.tangents.is_empty() {
            self.tangents.resize(self.points(), None);
            self.tangents.insert(segment + 1, None);
        }
        self.via.insert(segment, position);
    }

    pub fn remove_via(&mut self, via: usize) {
        self.via.remove(via);
        if via + 1 < self.tangents.len() {
            self.tangents.remove(via + 1);
        }
    }

    fn retain_via(&mut self, keep: impl Fn(Vec2) -> bool) {
        for via in (0..self.via.len()).rev() {
            if !keep(self.via[via]) {
                self.remove_via(via);
            }
        }
    }

    /// The same road, the other way.
    fn flip(mut self) -> Self {
        self.tangents.resize(
            if self.tangents.is_empty() {
                0
            } else {
                self.points()
            },
            None,
        );
        (self.from, self.to) = (self.to, self.from);
        self.via.reverse();
        self.tangents.reverse();
        self.tangents.iter_mut().flatten().for_each(|t| *t = -*t);
        self
    }
}

/// Roads to edit, rather than to write in code: see [`RoadNetwork`] for that.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoadPlan {
    pub nodes: Vec<PlanNode>,
    pub roads: Vec<PlanRoad>,
}

/// Where a point falls on a [`RoadPlan`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlanHit {
    pub road: usize,
    /// The closest point of the centre line.
    pub position: Vec2,
    pub distance: f32,
    /// Number of `via` points before it.
    pub segment: usize,
}

/// Points closer than this are the same one.
const SAME: f32 = 0.5;

/// Length of the arrows that are not set, compared to the distance to the next point.
const USUAL_REACH: f32 = 0.36;
/// Longest one that is followed. Beyond, the road would make loops.
const MOST_REACH: f32 = 1.5;

impl RoadPlan {
    pub fn is_empty(&self) -> bool {
        self.roads.is_empty() && self.nodes.is_empty()
    }

    pub fn add_node(&mut self, position: Vec2) -> usize {
        self.nodes.push(PlanNode {
            position,
            kind: PlanNodeKind::Auto,
        });
        self.nodes.len() - 1
    }

    /// Number of road ends at a node.
    pub fn degree(&self, node: usize) -> usize {
        self.roads
            .iter()
            .map(|r| usize::from(r.from == node) + usize::from(r.to == node))
            .sum()
    }

    /// Draws a road through `points`. It starts and ends on the nodes and roads that are
    /// within `snap` metres, and makes a junction wherever it crosses another road.
    pub fn draw(&mut self, points: &[Vec2], profile: RoadProfile, snap: f32) {
        self.draw_spline(points, &[], profile, snap);
    }

    /// Same as [`draw`](Self::draw), with arrows at some points: see [`PlanRoad::tangents`].
    pub fn draw_spline(
        &mut self,
        points: &[Vec2],
        tangents: &[Option<Vec2>],
        profile: RoadProfile,
        snap: f32,
    ) {
        let [first, middle @ .., last] = points else {
            return;
        };
        if points.windows(2).all(|w| w[0].distance(w[1]) < SAME) {
            return;
        }
        let from = self.node_near_or_new(*first, snap);
        let to = self.node_near_or_new(*last, snap);
        if from == to && middle.len() < 2 {
            return;
        }
        self.roads.push(PlanRoad {
            from,
            to,
            via: middle.to_vec(),
            tangents: vec![],
            profile,
            structure: None,
        });
        let road = self.roads.len() - 1;
        for (point, tangent) in tangents.iter().enumerate().take(points.len()) {
            if tangent.is_some() {
                self.set_tangent(road, point, *tangent);
            }
        }
        self.join_crossings();
    }

    fn node_near_or_new(&mut self, p: Vec2, snap: f32) -> usize {
        if let Some((node, _)) = self.nearest_node(p).filter(|(_, d)| *d <= snap.max(SAME)) {
            return node;
        }
        match self.nearest_road(p).filter(|hit| hit.distance <= snap) {
            Some(hit) => self.split(hit),
            None => self.add_node(p),
        }
    }

    pub fn nearest_node(&self, p: Vec2) -> Option<(usize, f32)> {
        let nodes = self
            .nodes
            .iter()
            .enumerate()
            .map(|(i, node)| (i, node.position.distance(p)));
        nodes.min_by(|a, b| a.1.total_cmp(&b.1))
    }

    pub fn nearest_road(&self, p: Vec2) -> Option<PlanHit> {
        let mut best: Option<PlanHit> = None;
        for road in 0..self.roads.len() {
            for w in self.curve(road).windows(2) {
                let axis = w[1].0 - w[0].0;
                let t = ((p - w[0].0).dot(axis) / axis.length_squared().max(1e-9)).clamp(0.0, 1.0);
                let position = w[0].0 + axis * t;
                let distance = position.distance(p);
                if best.is_none_or(|best| distance < best.distance) {
                    best = Some(PlanHit {
                        road,
                        position,
                        distance,
                        segment: w[1].1,
                    });
                }
            }
        }
        best
    }

    /// Cuts a road in two, and returns the new node.
    pub fn split(&mut self, hit: PlanHit) -> usize {
        let old = self.roads[hit.road].clone();
        let segment = hit.segment.min(old.via.len());
        // Next to an arrow, the new node gets one too, for the road to keep its shape.
        let shaped = old.tangent(segment).is_some() || old.tangent(segment + 1).is_some();
        let heading = if shaped { self.direction_at(hit) } else { None };
        let node = self.add_node(hit.position);

        let arrows = |points: std::ops::Range<usize>| points.map(|i| old.tangent(i));
        let mut first = PlanRoad {
            to: node,
            via: old.via[..segment].to_vec(),
            tangents: arrows(0..segment + 1).chain([None]).collect(),
            ..old.clone()
        };
        let mut second = PlanRoad {
            from: node,
            via: old.via[segment..].to_vec(),
            tangents: [None]
                .into_iter()
                .chain(arrows(segment + 1..old.points()))
                .collect(),
            ..old.clone()
        };
        let ends = [self.nodes[old.from].position, self.nodes[old.to].position];
        let previous = first
            .via
            .last()
            .copied()
            .unwrap_or(ends[0])
            .distance(hit.position);
        let next = second
            .via
            .first()
            .copied()
            .unwrap_or(ends[1])
            .distance(hit.position);
        // The arrows around now reach for a closer point.
        let shorter = |t: Vec2, gap: f32| t.clamp_length_max((gap * 0.5).max(0.1));
        let (last, into) = (first.points() - 1, second.points() - 1);
        first.put_tangent(last, heading.map(|d| d * previous * USUAL_REACH));
        second.put_tangent(0, heading.map(|d| d * next * USUAL_REACH));
        first.put_tangent(
            segment,
            first.tangent(segment).map(|t| shorter(t, previous)),
        );
        second.put_tangent(1.min(into), second.tangent(1).map(|t| shorter(t, next)));
        // Points too close to the new node would make a kink.
        first.retain_via(|p| p.distance(hit.position) > 2.0);
        second.retain_via(|p| p.distance(hit.position) > 2.0);
        self.roads[hit.road] = first;
        self.roads.push(second);
        node
    }

    /// Direction of travel on a road, at the closest place to a hit.
    fn direction_at(&self, hit: PlanHit) -> Option<Vec2> {
        let curve = self.curve(hit.road);
        let middle = |w: &[(Vec2, usize)]| w[0].0.midpoint(w[1].0).distance_squared(hit.position);
        let piece = curve
            .windows(2)
            .min_by(|a, b| middle(a).total_cmp(&middle(b)))?;
        (piece[1].0 - piece[0].0).try_normalize()
    }

    /// Position of a point of a road, ends included.
    pub fn point(&self, road: usize, point: usize) -> Vec2 {
        let road = &self.roads[road];
        match point {
            0 => self.nodes[road.from].position,
            _ if point > road.via.len() => self.nodes[road.to].position,
            _ => road.via[point - 1],
        }
    }

    /// The other road end at a node where the road only carries on.
    fn carries_on(&self, road: usize, start: bool) -> Option<(usize, bool)> {
        let node = if start {
            self.roads[road].from
        } else {
            self.roads[road].to
        };
        match self.ends_at(node)[..] {
            [a, b] if self.nodes[node].kind == PlanNodeKind::Auto => {
                Some(if a == (road, start) { b } else { a })
            }
            _ => None,
        }
    }

    /// Sets the arrow of a point, in the direction of travel, or gives it back to the
    /// automatic smoothing. A road that carries on from this one stays aligned with it.
    pub fn set_tangent(&mut self, road: usize, point: usize, tangent: Option<Vec2>) {
        let last = self.roads[road].points() - 1;
        self.roads[road].put_tangent(point, tangent);
        if point != 0 && point != last {
            return;
        }
        let Some((other, start)) = self.carries_on(road, point == 0) else {
            return;
        };
        let end = if start {
            0
        } else {
            self.roads[other].points() - 1
        };
        let Some(old) = self.roads[other].tangent(end) else {
            return;
        };
        // Both leave the node, or both arrive there: one of them runs backwards.
        let sign = if start == (point == 0) { -1.0 } else { 1.0 };
        let turned = tangent.map(|t| t.normalize_or_zero() * sign * old.length());
        self.roads[other].put_tangent(end, turned);
    }

    /// The arrow of a point towards the next one, or the previous one: the one that is set,
    /// else the one the smoothing gives. `None` where there is no such point.
    pub fn arrow(&self, road: usize, point: usize, forward: bool) -> Option<Vec2> {
        let last = self.roads[road].points() - 1;
        let next = if forward {
            (point < last).then(|| point + 1)
        } else {
            point.checked_sub(1)
        }?;
        let points: Vec<Vec2> = (0..=last).map(|i| self.point(road, i)).collect();
        let (from, to) = (self.roads[road].from, self.roads[road].to);
        let direction = match point {
            0 => self.arm(from, road, true),
            _ if point == last => -self.arm(to, road, false),
            _ => direction(&points, point, self.roads[road].tangent(point)),
        };
        let reach = reach(
            points[point].distance(points[next]),
            self.roads[road].tangent(point),
        );
        Some(direction * if forward { reach } else { -reach })
    }

    /// Removes a road, and the nodes it leaves alone.
    pub fn remove_road(&mut self, road: usize) {
        let removed = self.roads.remove(road);
        let mut ends = [removed.from, removed.to];
        ends.sort_unstable();
        // The last one first: removing a node renumbers the next ones.
        for node in ends.into_iter().rev() {
            if node < self.nodes.len() && self.degree(node) == 0 {
                self.drop_node(node);
            }
        }
    }

    /// Removes a node. Between two roads of the same kind, they become one; else the
    /// roads that lead to it go too.
    pub fn remove_node(&mut self, node: usize) {
        let touching: Vec<usize> = (0..self.roads.len())
            .filter(|i| self.roads[*i].from == node || self.roads[*i].to == node)
            .collect();
        if let [a, b] = touching[..]
            && self.degree(node) == 2
        {
            let mut second = self.roads.remove(b);
            let mut first = self.roads.remove(a);
            first = if first.to == node {
                first
            } else {
                first.flip()
            };
            second = if second.from == node {
                second
            } else {
                second.flip()
            };
            let met = first.tangent(first.points() - 1).or(second.tangent(0));
            let mut tangents: Vec<_> = (0..first.points() - 1).map(|i| first.tangent(i)).collect();
            tangents.push(met);
            tangents.extend((1..second.points()).map(|i| second.tangent(i)));
            first.tangents = if tangents.iter().any(Option::is_some) {
                tangents
            } else {
                vec![]
            };
            // A bridge only stays one if the whole road is.
            if first.structure != second.structure {
                first.structure = None;
            }
            first.via.push(self.nodes[node].position);
            first.via.extend(second.via);
            first.to = second.to;
            self.roads.push(first);
            self.drop_node(node);
            return;
        }
        self.roads
            .retain(|road| road.from != node && road.to != node);
        self.drop_node(node);
        for other in (0..self.nodes.len()).rev() {
            if self.degree(other) == 0 {
                self.drop_node(other);
            }
        }
    }

    /// Removes a node that no road uses.
    fn drop_node(&mut self, node: usize) {
        self.nodes.remove(node);
        for road in &mut self.roads {
            for end in [&mut road.from, &mut road.to] {
                *end -= usize::from(*end > node);
            }
        }
    }

    /// Merges `node` into `into`: the roads of both meet there.
    pub fn merge(&mut self, node: usize, into: usize) {
        if node == into {
            return;
        }
        for road in &mut self.roads {
            for end in [&mut road.from, &mut road.to] {
                if *end == node {
                    *end = into;
                }
            }
        }
        self.roads
            .retain(|road| road.from != road.to || road.via.len() > 1);
        self.drop_node(node);
    }

    /// Makes a junction wherever two roads cross.
    pub fn join_crossings(&mut self) {
        // Each turn adds a node: the limit only stops degenerate plans.
        for _ in 0..200 {
            let Some((a, b)) = self.crossing() else {
                return;
            };
            let first = self.split(a);
            let second = self.split(b);
            self.nodes[second].position = self.nodes[first].position;
            self.merge(second, first);
        }
    }

    fn crossing(&self) -> Option<(PlanHit, PlanHit)> {
        let curves: Vec<_> = (0..self.roads.len()).map(|road| self.curve(road)).collect();
        let boxes: Vec<_> = curves
            .iter()
            .map(|curve| {
                let start = Rect::from_center_size(curve[0].0, Vec2::ZERO);
                curve.iter().fold(start, |all, p| all.union_point(p.0))
            })
            .collect();
        for i in 0..curves.len() {
            for j in i + 1..curves.len() {
                if boxes[i]
                    .inflate(0.1)
                    .intersect(boxes[j].inflate(0.1))
                    .is_empty()
                {
                    continue;
                }
                for a in curves[i].windows(2) {
                    for b in curves[j].windows(2) {
                        let Some(p) = crossing_point(a[0].0, a[1].0, b[0].0, b[1].0) else {
                            continue;
                        };
                        // Where they meet already.
                        if self
                            .nodes
                            .iter()
                            .any(|node| node.position.distance(p) < 3.0)
                        {
                            continue;
                        }
                        let hit = |road, segment| PlanHit {
                            road,
                            position: p,
                            distance: 0.0,
                            segment,
                        };
                        return Some((hit(i, a[1].1), hit(j, b[1].1)));
                    }
                }
            }
        }
        None
    }

    /// Where a road goes from a node: towards its next point.
    fn heading(&self, road: usize, from_start: bool) -> Vec2 {
        let road = &self.roads[road];
        let (a, b) = (self.nodes[road.from].position, self.nodes[road.to].position);
        if from_start {
            (*road.via.first().unwrap_or(&b) - a).normalize_or(Vec2::X)
        } else {
            (*road.via.last().unwrap_or(&a) - b).normalize_or(Vec2::NEG_X)
        }
    }

    /// Roads at a node: index, and whether they start there.
    fn ends_at(&self, node: usize) -> Vec<(usize, bool)> {
        let mut ends = Vec::new();
        for (i, road) in self.roads.iter().enumerate() {
            if road.from == node {
                ends.push((i, true));
            }
            if road.to == node {
                ends.push((i, false));
            }
        }
        ends
    }

    /// Direction in which the arrow of a road end leaves the node, if it has one.
    fn forced(&self, (road, start): (usize, bool)) -> Option<Vec2> {
        let road = &self.roads[road];
        let tangent = if start {
            road.tangent(0)
        } else {
            road.tangent(road.points() - 1).map(|t| -t)
        };
        tangent.and_then(Vec2::try_normalize)
    }

    /// Direction in which a road leaves a node. Where only two meet, one carries on from
    /// the other.
    fn arm(&self, node: usize, road: usize, start: bool) -> Vec2 {
        let heading = self.heading(road, start);
        let ends = self.ends_at(node);
        if let [a, b] = ends[..]
            && self.nodes[node].kind == PlanNodeKind::Auto
        {
            let own = |end, direction: Vec2| {
                if end == (road, start) {
                    direction
                } else {
                    -direction
                }
            };
            let forced = self.forced(a).map(|d| own(a, d));
            if let Some(direction) = forced.or_else(|| self.forced(b).map(|d| own(b, d))) {
                return direction;
            }
            let other = if (road, start) == a { b } else { a };
            let through = heading - self.heading(other.0, other.1);
            return through.normalize_or(heading);
        }
        self.forced((road, start)).unwrap_or(heading)
    }

    /// The centre line from node to node, with the number of `via` points passed.
    pub fn curve(&self, road: usize) -> Vec<(Vec2, usize)> {
        let PlanRoad { from, to, .. } = &self.roads[road];
        let count = self.roads[road].points();
        let points: Vec<Vec2> = (0..count).map(|i| self.point(road, i)).collect();
        let tangents: Vec<_> = (0..count).map(|i| self.roads[road].tangent(i)).collect();
        let start = self.arm(*from, road, true);
        let end = -self.arm(*to, road, false);
        let mut line = vec![(points[0], 0)];
        for (segment, piece) in through(&points, &tangents, start, end, 2.0)
            .into_iter()
            .enumerate()
        {
            line.extend(piece.into_iter().map(|(p, _)| (p, segment)));
        }
        line
    }

    /// Roads too short to fit between their junctions: they are not drawn.
    pub fn too_short(&self) -> Vec<usize> {
        self.assemble().1
    }

    pub(crate) fn network(&self) -> RoadNetwork {
        self.assemble().0
    }

    fn assemble(&self) -> (RoadNetwork, Vec<usize>) {
        let mut network = RoadNetwork::default();
        // For each end of each road, what it is attached to.
        let mut joints = vec![[None; 2]; self.roads.len()];
        for (i, node) in self.nodes.iter().enumerate() {
            let ends = self.ends_at(i);
            let arms: Vec<(Vec2, RoadProfile)> = ends
                .iter()
                .map(|(road, start)| (self.arm(i, *road, *start), self.roads[*road].profile))
                .collect();
            let largest =
                |f: &dyn Fn(&RoadProfile) -> f32| arms.iter().map(|a| f(&a.1)).fold(0.0, f32::max);
            let (kind, reach) = match (node.kind, arms.len()) {
                (_, 0) | (PlanNodeKind::Auto, 1) => continue,
                (PlanNodeKind::Auto | PlanNodeKind::DeadEnd { .. }, 2) => (NodeKind::Splice, 0.0),
                (PlanNodeKind::DeadEnd { radius }, 1) => {
                    let half = largest(&RoadProfile::half_width);
                    let radius = radius.max(half + 1.0);
                    let reach = circle_reach(radius, half, entry_radius(&arms[0].1)) + 0.2;
                    (NodeKind::Circle { radius }, reach)
                }
                (PlanNodeKind::Roundabout { radius }, _) => {
                    let half = largest(&RoadProfile::half_width);
                    let radius = radius.max(half * 1.5 + 5.0);
                    let reach = arms.iter().map(|(_, profile)| {
                        circle_reach(radius, profile.half_width(), entry_radius(profile))
                    });
                    (
                        NodeKind::Roundabout { radius },
                        reach.fold(0.0, f32::max) + 0.2,
                    )
                }
                (PlanNodeKind::Auto | PlanNodeKind::DeadEnd { .. }, _) => {
                    (NodeKind::Junction, junction_reach(&arms))
                }
            };
            for (arm, (road, start)) in ends.iter().enumerate() {
                let joint = Joint {
                    node: network.nodes.len(),
                    arm,
                };
                joints[*road][usize::from(!start)] = Some(joint);
            }
            network.nodes.push(Node {
                kind,
                center: node.position,
                reach,
                arms: arms.into_iter().map(|(direction, _)| direction).collect(),
            });
        }

        // Sharp angles ask for wide junctions: these give way before a road disappears.
        for (i, road) in self.roads.iter().enumerate() {
            let sides = joints[i].map(|joint: Option<Joint>| joint.map(|joint| joint.node));
            let reach = |node: Option<usize>| node.map_or(0.0, |node| network.nodes[node].reach);
            let reaches = sides.map(reach);
            let length = self.nodes[road.from]
                .position
                .distance(self.nodes[road.to].position);
            let excess = reaches[0] + reaches[1] + 4.0 - length;
            if excess <= 0.0 {
                continue;
            }
            let least = road.profile.half_width() + 2.2;
            let spare: [f32; 2] = std::array::from_fn(|side| match sides[side] {
                Some(node) if network.nodes[node].kind == NodeKind::Junction => {
                    (reaches[side] - least).max(0.0)
                }
                _ => 0.0,
            });
            let share = (excess / (spare[0] + spare[1]).max(1e-3)).min(1.0);
            for (side, spare) in sides.into_iter().zip(spare) {
                if let Some(node) = side {
                    network.nodes[node].reach -= spare * share;
                }
            }
        }

        let mut too_short = Vec::new();
        for (i, road) in self.roads.iter().enumerate() {
            let end = |side: usize, node: usize| {
                let center = self.nodes[node].position;
                let direction = self.arm(node, i, side == 0);
                let reach =
                    joints[i][side].map_or(0.0, |joint: Joint| network.nodes[joint.node].reach);
                (center, direction, reach)
            };
            let (a, leaving, reach_a) = end(0, road.from);
            let (b, arriving, reach_b) = end(1, road.to);
            let (start, stop) = (a + leaving * reach_a, b + arriving * reach_b);
            let clear = |p: Vec2| p.distance(a) > reach_a + 4.0 && p.distance(b) > reach_b + 4.0;
            let via = road.via.iter().enumerate().filter(|(_, p)| clear(**p));
            let (via, arrows): (Vec<Vec2>, Vec<_>) =
                via.map(|(k, p)| (*p, road.tangent(k + 1))).unzip();
            if via.is_empty() && a.distance(b) < reach_a + reach_b + 1.5 {
                too_short.push(i);
                continue;
            }
            let points: Vec<Vec2> = [start].into_iter().chain(via).chain([stop]).collect();
            let mut line = vec![(start, leaving)];
            // The junction already goes a part of the way.
            let rest = |t: Option<Vec2>, reach: f32| {
                t.map(|t| t.normalize_or_zero() * (t.length() - reach).max(t.length() * 0.4))
            };
            let first = rest(road.tangent(0), reach_a);
            let last = rest(road.tangent(road.points() - 1), reach_b);
            let arrows: Vec<_> = [first].into_iter().chain(arrows).chain([last]).collect();
            line.extend(
                through(&points, &arrows, leaving, -arriving, 1.0)
                    .into_iter()
                    .flatten(),
            );
            let last = line.len() - 1;
            network.routes.push(Route {
                profile: road.profile,
                points: line,
                start: joints[i][0],
                end: joints[i][1],
                spans: road
                    .structure
                    .map(|kind| Span {
                        kind,
                        from: 0,
                        to: last,
                    })
                    .into_iter()
                    .collect(),
            });
        }
        carry_through(&mut network);
        (network, too_short)
    }
}

/// Joins into one route the roads that meet end to end where one of them is a bridge or a
/// tunnel. Its grade then carries on smoothly, and only one track shapes the ground there.
fn carry_through(network: &mut RoadNetwork) {
    let reversed = |route: &mut Route| {
        route.points.reverse();
        for (_, direction) in &mut route.points {
            *direction = -*direction;
        }
        let last = route.points.len() - 1;
        route.spans.reverse();
        for span in &mut route.spans {
            (span.from, span.to) = (last - span.to, last - span.from);
        }
        std::mem::swap(&mut route.start, &mut route.end);
    };
    loop {
        // A splice with two different routes, of the same profile, one with a structure.
        let pair = (0..network.nodes.len()).find_map(|node| {
            if network.nodes[node].kind != NodeKind::Splice {
                return None;
            }
            let at = |joint: Option<Joint>| joint.is_some_and(|joint| joint.node == node);
            let ends: Vec<(usize, bool)> = (network.routes.iter().enumerate())
                .flat_map(|(i, route)| {
                    [(i, true), (i, false)]
                        .into_iter()
                        .filter(move |(_, start)| at(if *start { route.start } else { route.end }))
                })
                .collect();
            let [a, b] = ends[..] else { return None };
            let (first, second) = (&network.routes[a.0], &network.routes[b.0]);
            let joinable = a.0 != b.0
                && first.profile == second.profile
                && !(first.spans.is_empty() && second.spans.is_empty());
            joinable.then_some((a, b))
        });
        let Some(((a, a_start), (b, b_start))) = pair else {
            return;
        };
        let mut second = network.routes[b].clone();
        if a_start {
            reversed(&mut network.routes[a]);
        }
        if !b_start {
            reversed(&mut second);
        }
        let first = &mut network.routes[a];
        let offset = first.points.len() - 1;
        first.points.extend(second.points.into_iter().skip(1));
        for span in second.spans {
            let span = Span {
                from: span.from + offset,
                to: span.to + offset,
                ..span
            };
            match first.spans.last_mut() {
                Some(last) if last.kind == span.kind && last.to == span.from => last.to = span.to,
                _ => first.spans.push(span),
            }
        }
        first.end = second.end;
        network.routes.remove(b);
    }
}

/// How far from its centre a junction needs its roads to start.
fn junction_reach(arms: &[(Vec2, RoadProfile)]) -> f32 {
    let mut reach = arms.iter().map(|(_, p)| p.half_width()).fold(0.0, f32::max) + 2.0;
    for (i, (u, a)) in arms.iter().enumerate() {
        for (v, b) in &arms[..i] {
            let gap = u.angle_to(*v).abs().max(0.4);
            if gap < 3.0 {
                let (half_a, half_b) = (a.half_width(), b.half_width());
                // Where the two edges meet, then the rounded corner.
                let tip = (half_a.max(half_b) + half_a.min(half_b) * gap.cos()) / gap.sin();
                let corner = a.corner_radius.max(b.corner_radius) / (gap * 0.5).tan();
                reach = reach.max(tip + corner);
            }
        }
    }
    reach.min(60.0) + 0.2
}

/// Direction of a curve at one of its middle points.
fn direction(points: &[Vec2], i: usize, tangent: Option<Vec2>) -> Vec2 {
    // Weighted, so that a short segment next to a long one does not overshoot.
    let (before, after) = (points[i] - points[i - 1], points[i + 1] - points[i]);
    let (b, a) = (before.length().max(1e-3), after.length().max(1e-3));
    let smooth = (before / (b * b) + after / (a * a)).normalize_or(after.normalize_or(Vec2::X));
    tangent.and_then(Vec2::try_normalize).unwrap_or(smooth)
}

/// How far a curve holds its direction, towards a point at some distance.
fn reach(distance: f32, tangent: Option<Vec2>) -> f32 {
    tangent.map_or(distance * USUAL_REACH, |t| {
        t.length().min(distance * MOST_REACH)
    })
}

/// A smooth curve through points, one piece for each segment. The directions of both ends
/// are given, the ones in between follow the tangents that are set.
fn through(
    points: &[Vec2],
    tangents: &[Option<Vec2>],
    start: Vec2,
    end: Vec2,
    step: f32,
) -> Vec<Vec<(Vec2, Vec2)>> {
    let last = points.len() - 1;
    let toward = |i: usize| match i {
        0 => start,
        _ if i == last => end,
        _ => direction(points, i, tangents[i]),
    };
    (0..last)
        .map(|i| {
            let (a, d) = (points[i], points[i + 1]);
            let gap = a.distance(d);
            let b = a + toward(i) * reach(gap, tangents[i]);
            let c = d - toward(i + 1) * reach(gap, tangents[i + 1]);
            bezier(a, b, c, d, step)
        })
        .collect()
}

fn crossing_point(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> Option<Vec2> {
    let (u, v) = (b - a, d - c);
    let det = u.perp_dot(v);
    if det.abs() < 1e-6 {
        return None;
    }
    let (t, s) = ((c - a).perp_dot(v) / det, (c - a).perp_dot(u) / det);
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&s)).then(|| a + u * t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roads::RoadMap;

    #[test]
    fn a_road_of_the_plan_can_be_a_tunnel() {
        // A hill 20 m high between x = -20 and 20, the road cut where it starts and ends.
        let hill = |p: Vec2| 20.0 * (1.0 - crate::data::smoothstep(10.0, 20.0, p.x.abs()));
        let mut plan = RoadPlan::default();
        let points = [-90.0, -15.0, 15.0, 90.0].map(|x| Vec2::new(x, 0.0));
        for pair in points.windows(2) {
            plan.draw_spline(pair, &[], RoadProfile::country(), 4.0);
        }
        assert_eq!(plan.roads.len(), 3);
        let middle = plan
            .roads
            .iter()
            .position(|road| {
                plan.nodes[road.from].position.x.abs() < 20.0
                    && plan.nodes[road.to].position.x.abs() < 20.0
            })
            .unwrap();
        plan.roads[middle].structure = Some(Structure::Tunnel);
        let map = RoadMap::new(&plan.network(), Vec2::splat(200.0), None, hill).unwrap();
        // The hill keeps its top, with two mouths in it.
        assert!(map.surface(Vec2::ZERO).is_none());
        assert_eq!(map.shape(Vec2::ZERO, 20.0, 0.5), 20.0);
        assert_eq!(map.portals.len(), 2);

        // Saved and read again, it is still one.
        let text = ron::to_string(&plan).unwrap();
        assert!(text.contains("Tunnel"));
        let back: RoadPlan = ron::from_str(&text).unwrap();
        assert_eq!(back, plan);
        // Older plans, without it, are on the ground.
        let mut flat = plan.clone();
        flat.roads[middle].structure = None;
        assert!(!ron::to_string(&flat).unwrap().contains("structure"));
    }

    fn line(plan: &mut RoadPlan, points: &[[f32; 2]]) {
        let points: Vec<Vec2> = points.iter().map(|p| Vec2::from_array(*p)).collect();
        plan.draw(&points, RoadProfile::country(), 4.0);
    }

    fn map(plan: &RoadPlan) -> std::sync::Arc<RoadMap> {
        RoadMap::new(&plan.network(), Vec2::splat(400.0), None, |p| p.x * 0.02).unwrap()
    }

    #[test]
    fn a_sharp_angle_keeps_its_roads() {
        let mut plan = RoadPlan::default();
        line(&mut plan, &[[-60.0, 0.0], [60.0, 0.0]]);
        line(&mut plan, &[[0.0, 0.0], [-36.0, 16.0]]);
        assert_eq!(plan.roads.len(), 3);
        assert!(plan.too_short().is_empty());
        let map = map(&plan);
        // Asphalt all along the shortest one.
        for t in [0.2, 0.5, 0.9] {
            assert!(map.surface(Vec2::new(-36.0, 16.0) * t).is_some());
        }
    }

    #[test]
    fn crossing_roads_make_a_junction() {
        let mut plan = RoadPlan::default();
        line(&mut plan, &[[-100.0, 0.0], [100.0, 0.0]]);
        line(&mut plan, &[[0.0, -90.0], [5.0, 90.0]]);
        assert_eq!((plan.nodes.len(), plan.roads.len()), (5, 4));
        assert!(plan.too_short().is_empty());
        let map = map(&plan);
        assert_eq!((map.places.len(), map.places[0].arms.len()), (1, 4));
        assert!(map.surface(Vec2::ZERO).is_some() && map.surface(Vec2::new(50.0, 1.0)).is_some());
        assert!(map.crossings().is_empty());
    }

    #[test]
    fn ends_snap_to_roads() {
        let mut plan = RoadPlan::default();
        line(&mut plan, &[[-100.0, 0.0], [100.0, 0.0]]);
        line(&mut plan, &[[20.0, 3.0], [20.0, 80.0]]);
        let hub = plan.nearest_node(Vec2::new(20.0, 0.0)).unwrap();
        assert!(hub.1 < 0.1 && plan.degree(hub.0) == 3);
        // And the node can become a roundabout.
        plan.nodes[hub.0].kind = PlanNodeKind::Roundabout { radius: 15.0 };
        assert!(map(&plan).places[0].hole > 0.0);
        // Without the side road, the node only joins two pieces: it can go.
        let side = plan.nearest_road(Vec2::new(20.0, 60.0)).unwrap().road;
        plan.remove_road(side);
        assert_eq!((plan.nodes.len(), plan.roads.len()), (3, 2));
        plan.remove_node(plan.nearest_node(Vec2::new(20.0, 0.0)).unwrap().0);
        assert_eq!((plan.nodes.len(), plan.roads.len()), (2, 1));
    }

    #[test]
    fn curves_pass_through_their_points() {
        let mut plan = RoadPlan::default();
        line(
            &mut plan,
            &[[-90.0, 0.0], [-30.0, 40.0], [30.0, -40.0], [90.0, 0.0]],
        );
        let hit = plan.nearest_road(Vec2::new(-30.0, 40.0)).unwrap();
        assert!(hit.distance < 0.01);
        let middle = plan.nearest_road(Vec2::ZERO).unwrap();
        assert_eq!(middle.segment, 1);
        plan.split(middle);
        assert_eq!(
            plan.roads.iter().map(|r| r.via.len()).collect::<Vec<_>>(),
            [1, 1]
        );
    }

    /// Direction of the curve of a road, near one of its ends.
    fn leaves(plan: &RoadPlan, road: usize) -> Vec2 {
        let curve = plan.curve(road);
        (curve[1].0 - curve[0].0).normalize()
    }

    #[test]
    fn arrows_bend_the_road() {
        let mut plan = RoadPlan::default();
        line(&mut plan, &[[0.0, 0.0], [100.0, 0.0]]);
        let straight = map(&plan);
        assert!(straight.surface(Vec2::new(50.0, 0.0)).is_some());
        plan.set_tangent(0, 0, Some(Vec2::Y * 60.0));
        assert!(leaves(&plan, 0).dot(Vec2::Y) > 0.98);
        // The asphalt follows, not only the outline.
        let bent = map(&plan);
        assert!(bent.surface(Vec2::new(1.0, 10.0)).is_some());
        assert!(bent.surface(Vec2::new(30.0, 0.0)).is_none());
        // A longer arrow holds its direction longer.
        let top = |plan: &RoadPlan| plan.curve(0).iter().map(|p| p.0.y).fold(0.0, f32::max);
        let before = top(&plan);
        plan.set_tangent(0, 0, Some(Vec2::Y * 90.0));
        assert!(top(&plan) > before + 5.0);
        assert_eq!(plan.arrow(0, 0, true), Some(Vec2::Y * 90.0));
        assert_eq!(
            (plan.arrow(0, 0, false), plan.arrow(0, 1, true)),
            (None, None)
        );
        plan.set_tangent(0, 0, None);
        assert!(plan.roads[0].tangents.is_empty() && top(&plan) < 0.01);
    }

    #[test]
    fn roads_that_carry_on_stay_aligned() {
        for backwards in [false, true] {
            let mut plan = RoadPlan::default();
            line(&mut plan, &[[-80.0, 0.0], [0.0, 0.0]]);
            let mut next = [[0.0, 0.0], [80.0, 0.0]];
            if backwards {
                next.reverse();
            }
            line(&mut plan, &next);
            let end = usize::from(backwards);
            plan.set_tangent(1, end, Some(Vec2::new(0.0, 20.0)));
            plan.set_tangent(0, 1, Some(Vec2::new(30.0, 30.0)));
            let hub = plan.roads[0].to;
            let sum = plan.arm(hub, 0, false) + plan.arm(hub, 1, !backwards);
            assert!(sum.length() < 1e-4, "{sum}");
            assert!((plan.roads[1].tangent(end).unwrap().length() - 20.0).abs() < 1e-3);
        }
    }

    #[test]
    fn arrows_follow_their_points() {
        let mut plan = RoadPlan::default();
        line(&mut plan, &[[-90.0, 0.0], [0.0, 30.0], [90.0, 0.0]]);
        let arrow = Some(Vec2::new(20.0, -10.0));
        plan.set_tangent(0, 1, arrow);
        plan.roads[0].insert_via(0, Vec2::new(-50.0, 20.0));
        assert_eq!(
            (plan.roads[0].tangent(1), plan.roads[0].tangent(2)),
            (None, arrow)
        );
        let back = plan.roads[0].clone().flip();
        assert_eq!(back.tangent(1), arrow.map(|t| -t));
        assert_eq!(back.flip(), plan.roads[0]);
        plan.roads[0].remove_via(0);
        assert_eq!(plan.roads[0].tangent(1), arrow);
        // Cutting a road, then joining it again, keeps its shape.
        let curve = plan.curve(0);
        plan.split(plan.nearest_road(Vec2::new(45.0, 12.0)).unwrap());
        assert_eq!(plan.roads.len(), 2);
        let far = |plan: &RoadPlan| {
            curve
                .iter()
                .map(|p| plan.nearest_road(p.0).unwrap().distance)
                .fold(0.0, f32::max)
        };
        assert!(far(&plan) < 2.0, "{}", far(&plan));
        let middle = plan.roads[0].to;
        plan.remove_node(middle);
        assert_eq!((plan.roads.len(), plan.roads[0].via.len()), (1, 2));
        assert!(far(&plan) < 4.0, "{}", far(&plan));
    }
}
