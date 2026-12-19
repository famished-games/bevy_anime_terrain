//! Roads as a plan of points and links, that can be edited. Junctions are deduced from it.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::roads::{
    bezier, circle_reach, entry_radius, Joint, Node, NodeKind, RoadNetwork, RoadProfile, Route,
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
    #[serde(default)]
    pub profile: RoadProfile,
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

impl RoadPlan {
    pub fn is_empty(&self) -> bool {
        self.roads.is_empty() && self.nodes.is_empty()
    }

    pub fn add_node(&mut self, position: Vec2) -> usize {
        self.nodes.push(PlanNode { position, kind: PlanNodeKind::Auto });
        self.nodes.len() - 1
    }

    /// Number of road ends at a node.
    pub fn degree(&self, node: usize) -> usize {
        self.roads.iter().map(|r| usize::from(r.from == node) + usize::from(r.to == node)).sum()
    }

    /// Draws a road through `points`. It starts and ends on the nodes and roads that are
    /// within `snap` metres, and makes a junction wherever it crosses another road.
    pub fn draw(&mut self, points: &[Vec2], profile: RoadProfile, snap: f32) {
        let [first, middle @ .., last] = points else { return };
        if points.windows(2).all(|w| w[0].distance(w[1]) < SAME) {
            return;
        }
        let from = self.node_near_or_new(*first, snap);
        let to = self.node_near_or_new(*last, snap);
        if from == to && middle.len() < 2 {
            return;
        }
        self.roads.push(PlanRoad { from, to, via: middle.to_vec(), profile });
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
        let nodes = self.nodes.iter().enumerate().map(|(i, node)| (i, node.position.distance(p)));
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
                    best = Some(PlanHit { road, position, distance, segment: w[1].1 });
                }
            }
        }
        best
    }

    /// Cuts a road in two, and returns the new node.
    pub fn split(&mut self, hit: PlanHit) -> usize {
        let node = self.add_node(hit.position);
        let road = &mut self.roads[hit.road];
        let rest = road.via.split_off(hit.segment.min(road.via.len()));
        let second = PlanRoad { from: node, to: road.to, via: rest, profile: road.profile };
        road.to = node;
        // Points too close to the new node would make a kink.
        road.via.retain(|p| p.distance(hit.position) > 2.0);
        self.roads.push(second);
        let last = self.roads.len() - 1;
        self.roads[last].via.retain(|p| p.distance(hit.position) > 2.0);
        node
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
            let flip = |mut road: PlanRoad| {
                (road.from, road.to) = (road.to, road.from);
                road.via.reverse();
                road
            };
            let mut second = self.roads.remove(b);
            let mut first = self.roads.remove(a);
            first = if first.to == node { first } else { flip(first) };
            second = if second.from == node { second } else { flip(second) };
            first.via.push(self.nodes[node].position);
            first.via.extend(second.via);
            first.to = second.to;
            self.roads.push(first);
            self.drop_node(node);
            return;
        }
        self.roads.retain(|road| road.from != node && road.to != node);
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
        self.roads.retain(|road| road.from != road.to || road.via.len() > 1);
        self.drop_node(node);
    }

    /// Makes a junction wherever two roads cross.
    pub fn join_crossings(&mut self) {
        // Each turn adds a node: the limit only stops degenerate plans.
        for _ in 0..200 {
            let Some((a, b)) = self.crossing() else { return };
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
                if boxes[i].inflate(0.1).intersect(boxes[j].inflate(0.1)).is_empty() {
                    continue;
                }
                for a in curves[i].windows(2) {
                    for b in curves[j].windows(2) {
                        let Some(p) = crossing_point(a[0].0, a[1].0, b[0].0, b[1].0) else { continue };
                        // Where they meet already.
                        if self.nodes.iter().any(|node| node.position.distance(p) < 3.0) {
                            continue;
                        }
                        let hit = |road, segment| PlanHit { road, position: p, distance: 0.0, segment };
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

    /// Direction in which a road leaves a node. Where only two meet, one carries on from
    /// the other.
    fn arm(&self, node: usize, road: usize, start: bool) -> Vec2 {
        let heading = self.heading(road, start);
        let ends = self.ends_at(node);
        if let [a, b] = ends[..]
            && self.nodes[node].kind == PlanNodeKind::Auto
        {
            let other = if (road, start) == a { b } else { a };
            let through = heading - self.heading(other.0, other.1);
            return through.normalize_or(heading);
        }
        heading
    }

    /// The centre line from node to node, with the number of `via` points passed.
    pub fn curve(&self, road: usize) -> Vec<(Vec2, usize)> {
        let PlanRoad { from, to, via, .. } = &self.roads[road];
        let (a, b) = (self.nodes[*from].position, self.nodes[*to].position);
        let points: Vec<Vec2> = [a].into_iter().chain(via.iter().copied()).chain([b]).collect();
        let start = self.arm(*from, road, true);
        let end = -self.arm(*to, road, false);
        let mut line = vec![(a, 0)];
        for (segment, piece) in through(&points, start, end, 2.0).into_iter().enumerate() {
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
            let largest = |f: &dyn Fn(&RoadProfile) -> f32| arms.iter().map(|a| f(&a.1)).fold(0.0, f32::max);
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
                    (NodeKind::Roundabout { radius }, reach.fold(0.0, f32::max) + 0.2)
                }
                (PlanNodeKind::Auto | PlanNodeKind::DeadEnd { .. }, _) => {
                    (NodeKind::Junction, junction_reach(&arms))
                }
            };
            for (arm, (road, start)) in ends.iter().enumerate() {
                let joint = Joint { node: network.nodes.len(), arm };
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
            let length = self.nodes[road.from].position.distance(self.nodes[road.to].position);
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
                let reach = joints[i][side].map_or(0.0, |joint: Joint| network.nodes[joint.node].reach);
                (center, direction, reach)
            };
            let (a, leaving, reach_a) = end(0, road.from);
            let (b, arriving, reach_b) = end(1, road.to);
            let (start, stop) = (a + leaving * reach_a, b + arriving * reach_b);
            let clear = |p: &&Vec2| p.distance(a) > reach_a + 4.0 && p.distance(b) > reach_b + 4.0;
            let via: Vec<Vec2> = road.via.iter().filter(clear).copied().collect();
            if via.is_empty() && a.distance(b) < reach_a + reach_b + 1.5 {
                too_short.push(i);
                continue;
            }
            let points: Vec<Vec2> = [start].into_iter().chain(via).chain([stop]).collect();
            let mut line = vec![(start, leaving)];
            line.extend(through(&points, leaving, -arriving, 1.0).into_iter().flatten());
            network.routes.push(Route {
                profile: road.profile,
                points: line,
                start: joints[i][0],
                end: joints[i][1],
            });
        }
        (network, too_short)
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

/// A smooth curve through points, one piece for each segment.
fn through(points: &[Vec2], start: Vec2, end: Vec2, step: f32) -> Vec<Vec<(Vec2, Vec2)>> {
    let last = points.len() - 1;
    let tangent = |i: usize| match i {
        0 => start,
        _ if i == last => end,
        _ => {
            // Weighted, so that a short segment next to a long one does not overshoot.
            let (before, after) = (points[i] - points[i - 1], points[i + 1] - points[i]);
            let (b, a) = (before.length().max(1e-3), after.length().max(1e-3));
            (before / (b * b) + after / (a * a)).normalize_or(start)
        }
    };
    (0..last)
        .map(|i| {
            let (a, d) = (points[i], points[i + 1]);
            let handle = a.distance(d) * 0.36;
            bezier(a, a + tangent(i) * handle, d - tangent(i + 1) * handle, d, step)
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
        line(&mut plan, &[[-90.0, 0.0], [-30.0, 40.0], [30.0, -40.0], [90.0, 0.0]]);
        let hit = plan.nearest_road(Vec2::new(-30.0, 40.0)).unwrap();
        assert!(hit.distance < 0.01);
        let middle = plan.nearest_road(Vec2::ZERO).unwrap();
        assert_eq!(middle.segment, 1);
        plan.split(middle);
        assert_eq!(plan.roads.iter().map(|r| r.via.len()).collect::<Vec<_>>(), [1, 1]);
    }
}
