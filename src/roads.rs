//! Modern roads: how they are laid out, and how they reshape the ground.

mod fit;
mod map;
mod network;
mod places;
mod profile;
#[cfg(test)]
pub(crate) mod tests;

pub use network::{RoadEnd, RoadNetwork, RoadPen, Structure};
pub use profile::{CenterLine, GuardRails, RoadProfile};

pub(crate) use fit::{ABUTMENT, DECK, FRONT, MOUTH, ROOM};
pub(crate) use map::{CURB, ISLAND_CURB, Knot, Mark, Portal, RoadMap, Track};
pub(crate) use network::{
    Joint, Node, NodeKind, Route, Span, bezier, circle_reach, entry_radius, right_of,
};
pub(crate) use places::{Arm, Place};
pub(crate) use profile::Side;
