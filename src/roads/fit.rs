//! Fits a road to the ground: heights, bridges over water, and tunnel mouths.

use bevy::prelude::*;

use crate::data::smoothstep;

use super::{map::bore, *};

/// How far into a tunnel the ground is still cut, and the mouth still open: the front
/// wall then hides where the mountain starts.
pub(crate) const MOUTH: f32 = 2.0;
/// How far onto a bridge the ground is still filled, under its first support.
pub(crate) const ABUTMENT: f32 = 1.0;
/// Thickness of a bridge under its asphalt.
pub(crate) const DECK: f32 = 1.1;
/// What a bridge needs under its asphalt: its deck, then the grass.
pub(crate) const ROOM: f32 = DECK + 0.5;
/// Height of the deck under a bridge over water, above the water.
const OVER_WATER: f32 = 2.5;
/// A bridge over water starts this far before it, on dry land.
const BANK: f32 = 4.0;
/// Half the width of the front wall of a tunnel, at most.
pub(crate) const FRONT: f32 = 20.0;

/// Follows the ground without its bumps, and meets the places at their own height.
/// Bridges and tunnels go straight from one end to the other. Returns them too, with
/// the indices of the knots.
pub(super) fn fitted_knots(
    route: &Route,
    pinned: [Option<f32>; 2],
    ground: &impl Fn(Vec2) -> f32,
    natural: &impl Fn(Vec2) -> f32,
) -> (Vec<Knot>, Vec<Span>) {
    let mut knots: Vec<Knot> = Vec::with_capacity(route.points.len());
    // The knot of each point.
    let mut knot_of = Vec::with_capacity(route.points.len());
    for (p, direction) in &route.points {
        let along = match knots.last() {
            Some(last) if last.p.distance(*p) < 1e-3 => {
                knot_of.push(knots.len() - 1);
                continue;
            }
            Some(last) => last.along + last.p.distance(*p),
            None => 0.0,
        };
        knot_of.push(knots.len());
        knots.push(Knot {
            p: *p,
            direction: *direction,
            along,
            height: 0.0,
            floor: natural(*p),
        });
    }
    let mut spans: Vec<Span> = route
        .spans
        .iter()
        .filter_map(|span| {
            let (from, to) = (*knot_of.get(span.from)?, *knot_of.get(span.to)?);
            (from < to).then_some(Span { from, to, ..*span })
        })
        .collect();
    spans.sort_by_key(|span| span.from);
    // Overlapping ones are merged into the first.
    spans.dedup_by(|next, kept| {
        let overlap = next.from < kept.to;
        if overlap {
            kept.to = kept.to.max(next.to);
        }
        overlap
    });
    let mut raw: Vec<f32> = knots.iter().map(|knot| ground(knot.p)).collect();
    for span in &spans {
        let (a, b) = (&knots[span.from], &knots[span.to]);
        let (low, high) = (raw[span.from], raw[span.to]);
        for j in span.from + 1..span.to {
            let t = (knots[j].along - a.along) / (b.along - a.along).max(1e-3);
            raw[j] = low.lerp(high, t);
        }
    }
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
    (knots, spans)
}

/// Bridges where the road goes over water, from bank to bank, a little higher than the
/// water in their middle.
pub(super) fn bridge_water(knots: &mut [Knot], spans: &mut Vec<Span>, level: f32) {
    let wet: Vec<bool> = knots.iter().map(|knot| knot.floor < level).collect();
    let mut i = 0;
    let mut found = Vec::new();
    while i < knots.len() {
        if !wet[i] {
            i += 1;
            continue;
        }
        let last = (i..knots.len()).take_while(|j| wet[*j]).last().unwrap_or(i);
        // Onto the banks, for the abutments.
        let along = |k: usize| knots[k].along;
        let from = (0..i)
            .rev()
            .take_while(|k| along(i) - along(*k) <= BANK)
            .last()
            .unwrap_or(i);
        let to = (last..knots.len())
            .take_while(|k| along(*k) - along(last) <= BANK)
            .last()
            .unwrap_or(last);
        if to > from {
            found.push(Span {
                kind: Structure::Bridge,
                from,
                to,
            });
        }
        i = last + 1;
    }
    for span in found {
        // Those that were drawn come first.
        if spans
            .iter()
            .any(|other| other.from <= span.to && span.from <= other.to)
        {
            continue;
        }
        let (start, end) = (knots[span.from].along, knots[span.to].along);
        let ramp = ((end - start) * 0.5).min(25.0);
        for knot in &mut knots[span.from..=span.to] {
            let inside = (knot.along - start).min(end - knot.along);
            let deck = level + OVER_WATER * smoothstep(0.0, ramp, inside);
            knot.height = knot.height.max(deck);
        }
        spans.push(span);
    }
    spans.sort_by_key(|span| span.from);
}

/// Moves the ends of the bridges in, to where there is room under their deck: the road gets
/// there on the ground, which would come through it otherwise. One with no room at all stays
/// as it was drawn, and those over water go from bank to bank.
pub(super) fn raised(knots: &[Knot], spans: &mut [Span], water: Option<f32>) {
    let low = |k: usize| knots[k].height - knots[k].floor < ROOM;
    let dry = |k: usize| water.is_none_or(|level| knots[k].floor >= level);
    for span in spans.iter_mut().filter(|s| s.kind == Structure::Bridge) {
        let (mut from, mut to) = (span.from, span.to);
        while from < to && low(from) && dry(from + 1) {
            from += 1;
        }
        while to > from && low(to) && dry(to - 1) {
            to -= 1;
        }
        if from < to {
            (span.from, span.to) = (from, to);
        }
    }
}

/// Moves the mouths of the tunnels in, to where the mountain covers their vault: the
/// road gets there in a cutting. A tunnel that nothing covers is only a cutting.
pub(super) fn covered(knots: &[Knot], spans: &mut Vec<Span>, profile: &RoadProfile) {
    let (_, wall, rise) = bore(profile);
    let cover = wall + rise + 1.5;
    let under = |k: usize| knots[k].floor - knots[k].height > cover;
    for span in spans.iter_mut().filter(|s| s.kind == Structure::Tunnel) {
        while span.from < span.to && !under(span.from) {
            span.from += 1;
        }
        while span.to > span.from && !under(span.to) {
            span.to -= 1;
        }
    }
    spans.retain(|span| span.to > span.from);
}

/// Shape of the ground cut along a road, `o` metres beyond its sidewalk or shoulder, as
/// in `RoadMap::shape`.
pub(super) fn bank(o: f32) -> f32 {
    0.55 * o * o / (o + 2.5) + 0.02 * o * o
}

/// The two mouths of each tunnel of a track.
pub(super) fn portals(track: &Track, natural: &impl Fn(Vec2) -> f32) -> Vec<Portal> {
    let (half_width, wall, rise) = track.bore();
    let (half, side) = (track.profile.half_width(), track.profile.side());
    let tunnels = track.spans.iter().filter(|s| s.kind == Structure::Tunnel);
    let mouths = tunnels.flat_map(|span| [(span.from, 1.0), (span.to, -1.0)]);
    mouths
        .map(|(k, sign)| {
            let knot = &track.knots[k];
            let inward = knot.direction * sign;
            let right = right_of(inward);
            let level = knot.height + side.height - 0.05;
            let across = (-FRONT as i32..=FRONT as i32).map(|x| x as f32);
            // Behind the cut into the mountain, where it is whole.
            let behind = knot.p + inward * (MOUTH + 1.5);
            Portal {
                center: Vec3::new(knot.p.x, knot.height, knot.p.y),
                inward,
                half_width,
                wall,
                rise,
                slope: across
                    .clone()
                    .map(|x| natural(behind + right * x))
                    .collect(),
                cut: across
                    .map(|x| {
                        let o = x.abs() - half - side.width;
                        if o <= 0.0 { level } else { level + bank(o) }
                    })
                    .collect(),
            }
        })
        .collect()
}
