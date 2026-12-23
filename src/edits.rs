//! What is sculpted and painted by hand, kept apart from what is generated.
//!
//! The strokes are stored on their own sparse grid, in metres: they survive any change of
//! the terrain below. Cloning shares the tiles, so keeping a copy for each undo is cheap.

use std::{
    collections::BTreeMap,
    io::{Read, Write},
    sync::Arc,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use bevy::prelude::*;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::data::smoothstep;

/// Side of a tile, in cells.
const TILE: i32 = 32;
/// A small file can unpack to more than the memory of the computer.
const MOST_BYTES: u64 = 1 << 31;
const TILE_CELLS: usize = (TILE * TILE) as usize;

/// Values over an endless plane, stored only where they are not zero.
#[derive(Clone, Debug)]
pub struct EditGrid<T> {
    cell: f32,
    tiles: BTreeMap<(i32, i32), Arc<Vec<T>>>,
}

/// What an [`EditGrid`] can hold.
pub trait EditValue: bytemuck::Pod + Default + PartialEq + Send + Sync {}

impl<T: bytemuck::Pod + Default + PartialEq + Send + Sync> EditValue for T {}

impl<T: EditValue> PartialEq for EditGrid<T> {
    fn eq(&self, other: &Self) -> bool {
        self.cell == other.cell
            && self.tiles.len() == other.tiles.len()
            && self
                .tiles
                .iter()
                .zip(&other.tiles)
                .all(|((ka, a), (kb, b))| ka == kb && (Arc::ptr_eq(a, b) || a == b))
    }
}

impl<T: EditValue> EditGrid<T> {
    /// `cell` is the distance between two values, in metres.
    pub fn new(cell: f32) -> Self {
        Self {
            cell: cell.max(0.01),
            tiles: BTreeMap::new(),
        }
    }

    pub fn cell(&self) -> f32 {
        self.cell
    }

    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }

    pub fn clear(&mut self) {
        self.tiles.clear();
    }

    fn split(at: IVec2) -> ((i32, i32), usize) {
        let tile = at.div_euclid(IVec2::splat(TILE));
        let inside = at - tile * TILE;
        ((tile.x, tile.y), (inside.y * TILE + inside.x) as usize)
    }

    pub fn get(&self, at: IVec2) -> T {
        let (tile, index) = Self::split(at);
        self.tiles
            .get(&tile)
            .map_or(T::default(), |tile| tile[index])
    }

    /// The values around one, row by row, or `None` if there is nothing there.
    fn around_one(&self, home: IVec2) -> Option<[T; 9]> {
        let at = |i: usize| home.wrapping_add(IVec2::new(i as i32 % 3 - 1, i as i32 / 3 - 1));
        let ((tile, first), (last_tile, _)) = (Self::split(at(0)), Self::split(at(8)));
        if tile != last_tile {
            return Some(std::array::from_fn(|i| self.get(at(i))));
        }
        // Finding a tile takes longer than reading it.
        let tile = self.tiles.get(&tile)?;
        Some(std::array::from_fn(|i| {
            tile[first + i / 3 * TILE as usize + i % 3]
        }))
    }

    pub fn set(&mut self, at: IVec2, value: T) {
        let (key, index) = Self::split(at);
        match self.tiles.get_mut(&key) {
            Some(tile) if tile[index] != value => Arc::make_mut(tile)[index] = value,
            None if value != T::default() => {
                let mut tile = vec![T::default(); TILE_CELLS];
                tile[index] = value;
                self.tiles.insert(key, Arc::new(tile));
            }
            _ => {}
        }
    }

    /// Cells within `radius` metres of a point, with their position.
    pub fn around(
        &self,
        center: Vec2,
        radius: f32,
    ) -> impl Iterator<Item = (IVec2, Vec2)> + use<T> {
        let cell = self.cell;
        let low = ((center - radius) / cell).floor().as_ivec2();
        let high = ((center + radius) / cell).ceil().as_ivec2();
        (low.y..=high.y)
            .flat_map(move |y| (low.x..=high.x).map(move |x| IVec2::new(x, y)))
            .map(move |at| (at, at.as_vec2() * cell))
            .filter(move |(_, p)| p.distance(center) <= radius)
    }

    /// Rectangles, in metres, outside of which two grids have the same effect.
    pub(crate) fn changes(&self, other: &Self, changed: &mut Vec<Rect>) {
        if self.cell != other.cell {
            for (grid, _) in [(self, 0), (other, 1)] {
                changed.extend(
                    grid.tiles
                        .keys()
                        .map(|key| grid.area(*key, IVec2::ZERO, IVec2::splat(TILE))),
                );
            }
            return;
        }
        let zeros = vec![T::default(); TILE_CELLS];
        let keys = self
            .tiles
            .keys()
            .chain(other.tiles.keys().filter(|k| !self.tiles.contains_key(k)));
        for key in keys {
            let (a, b) = (self.tiles.get(key), other.tiles.get(key));
            if let (Some(a), Some(b)) = (a, b)
                && Arc::ptr_eq(a, b)
            {
                continue;
            }
            let (a, b) = (a.map_or(&zeros, |t| t), b.map_or(&zeros, |t| t));
            let (mut low, mut high) = (IVec2::MAX, IVec2::MIN);
            for (i, _) in a
                .iter()
                .zip(b.iter())
                .enumerate()
                .filter(|(_, (a, b))| a != b)
            {
                let at = IVec2::new(i as i32 % TILE, i as i32 / TILE);
                (low, high) = (low.min(at), high.max(at));
            }
            if low.x <= high.x {
                changed.push(self.area(*key, low, high));
            }
        }
    }

    /// Where the given cells of a tile can be felt, once interpolated.
    fn area(&self, tile: (i32, i32), low: IVec2, high: IVec2) -> Rect {
        // Not in integers: a damaged file can hold the furthest tiles there are.
        let origin = IVec2::new(tile.0, tile.1).as_vec2() * TILE as f32;
        Rect::from_corners(
            (origin + (low - 2).as_vec2()) * self.cell,
            (origin + (high + 2).as_vec2()) * self.cell,
        )
    }

    fn pack(&self) -> String {
        let mut bytes = Vec::new();
        for ((x, y), tile) in &self.tiles {
            // Tiles that came back to zero are of no use.
            if tile.iter().any(|value| *value != T::default()) {
                bytes.extend(x.to_le_bytes());
                bytes.extend(y.to_le_bytes());
                bytes.extend(bytemuck::cast_slice::<T, u8>(tile));
            }
        }
        let mut encoder =
            flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        // Writing to memory cannot fail.
        encoder.write_all(&bytes).expect("in memory");
        STANDARD.encode(encoder.finish().expect("in memory"))
    }

    fn unpack(cell: f32, packed: &str) -> Result<Self, String> {
        if !(cell.is_finite() && cell > 0.0) {
            return Err(format!("invalid cell size {cell}"));
        }
        let packed = STANDARD.decode(packed).map_err(|error| error.to_string())?;
        let mut bytes = Vec::new();
        let decoder = flate2::read::DeflateDecoder::new(packed.as_slice());
        decoder
            .take(MOST_BYTES)
            .read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
        if bytes.len() as u64 == MOST_BYTES {
            return Err("too many strokes".into());
        }
        let size = 8 + TILE_CELLS * size_of::<T>();
        if bytes.len() % size != 0 {
            return Err("truncated strokes".into());
        }
        let mut grid = Self::new(cell);
        for tile in bytes.chunks(size) {
            let coordinate =
                |i: usize| i32::from_le_bytes([tile[i], tile[i + 1], tile[i + 2], tile[i + 3]]);
            let values = tile[8..]
                .chunks(size_of::<T>())
                .map(bytemuck::pod_read_unaligned);
            grid.tiles
                .insert((coordinate(0), coordinate(4)), Arc::new(values.collect()));
        }
        Ok(grid)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename = "Strokes")]
struct Packed {
    cell: f32,
    data: String,
}

impl<T: EditValue> Serialize for EditGrid<T> {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        Packed {
            cell: self.cell,
            data: self.pack(),
        }
        .serialize(to)
    }
}

impl<'de, T: EditValue> Deserialize<'de> for EditGrid<T> {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let packed = Packed::deserialize(from)?;
        Self::unpack(packed.cell, &packed.data).map_err(serde::de::Error::custom)
    }
}

/// Smooth weights of three neighbours, for `x` in -0.5..0.5 around the middle one.
fn spline(x: f32) -> [f32; 3] {
    [
        0.5 * (0.5 - x).powi(2),
        0.75 - x * x,
        0.5 * (0.5 + x).powi(2),
    ]
}

/// The nearest value to a point given in cells, and the weights around it along each axis.
fn splines(g: Vec2) -> (IVec2, [f32; 3], [f32; 3]) {
    let home = g.round();
    (home.as_ivec2(), spline(g.x - home.x), spline(g.y - home.y))
}

impl EditGrid<f32> {
    pub(crate) fn make_finite(&mut self) {
        for tile in self.tiles.values_mut() {
            if tile.iter().any(|value| !value.is_finite()) {
                for value in Arc::make_mut(tile) {
                    *value = if value.is_finite() { *value } else { 0.0 };
                }
            }
        }
    }

    /// Smoothly interpolated, without any visible crease.
    pub fn sample(&self, p: Vec2) -> f32 {
        if self.tiles.is_empty() {
            return 0.0;
        }
        let (home, wx, wy) = splines(p / self.cell);
        let Some(values) = self.around_one(home) else {
            return 0.0;
        };
        let mut sum = 0.0;
        for (i, value) in values.into_iter().enumerate() {
            sum += value * wx[i % 3] * wy[i / 3];
        }
        sum
    }
}

/// How a stroke fades towards its border: 1 in the middle. `softness` is from 0 to 1.
pub fn brush_falloff(distance: f32, radius: f32, softness: f32) -> f32 {
    let inner = radius * (1.0 - softness.clamp(0.0, 1.0)) * 0.98;
    1.0 - smoothstep(inner, radius.max(inner + 1e-4), distance)
}

/// What a point of the ground is covered with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Surface {
    Grass,
    Dirt,
    Rock,
    Snow,
    Sand,
}

impl Surface {
    pub const ALL: [Self; 5] = [Self::Grass, Self::Dirt, Self::Rock, Self::Snow, Self::Sand];
}

/// Painted weight of each [`Surface`], in the order of [`Surface::ALL`]. The rest, up to
/// 255, is left to the rules of the terrain.
pub type SurfaceWeights = [u8; 5];

/// Moves the weights towards a surface, or towards the rules of the terrain with `None`.
pub fn blend_surface(
    weights: SurfaceWeights,
    surface: Option<Surface>,
    amount: f32,
) -> SurfaceWeights {
    let amount = amount.clamp(0.0, 1.0);
    std::array::from_fn(|i| {
        let goal = if surface.is_some_and(|s| s as usize == i) {
            255.0
        } else {
            0.0
        };
        let now = weights[i] as f32;
        // Rounded towards the goal, so that light strokes get there in the end.
        let next = now.lerp(goal, amount);
        if amount == 0.0 {
            weights[i]
        } else if goal > now {
            next.ceil() as u8
        } else {
            next.floor() as u8
        }
    })
}

/// Weights from 0 to 1. As smooth as the heights: a path one cell wide would be a saw.
pub(crate) fn sample_surface(grid: &EditGrid<SurfaceWeights>, p: Vec2) -> [f32; 5] {
    let mut sum = [0.0; 5];
    if grid.tiles.is_empty() {
        return sum;
    }
    let (home, wx, wy) = splines(p / grid.cell);
    let around = grid.around_one(home).into_iter().flatten();
    for (i, values) in around.enumerate() {
        let weight = wx[i % 3] * wy[i / 3] / 255.0;
        for (sum, value) in sum.iter_mut().zip(values) {
            *sum += value as f32 * weight;
        }
    }
    sum
}

/// Bilinear, from -1 to 1.
pub(crate) fn sample_density(grid: &EditGrid<i8>, p: Vec2) -> f32 {
    let mut sum = 0.0;
    if !grid.tiles.is_empty() {
        bilinear(p / grid.cell, |at, weight| {
            sum += grid.get(at) as f32 / 127.0 * weight
        });
    }
    sum
}

fn bilinear(g: Vec2, mut add: impl FnMut(IVec2, f32)) {
    let home = g.floor();
    let f = g - home;
    let home = home.as_ivec2();
    for (d, weight) in [
        (IVec2::ZERO, (1.0 - f.x) * (1.0 - f.y)),
        (IVec2::X, f.x * (1.0 - f.y)),
        (IVec2::Y, (1.0 - f.x) * f.y),
        (IVec2::ONE, f.x * f.y),
    ] {
        add(home.wrapping_add(d), weight);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_is_sparse_and_shared() {
        let mut grid = EditGrid::<f32>::new(1.0);
        assert_eq!(grid.get(IVec2::new(-70, 5)), 0.0);
        grid.set(IVec2::new(-70, 5), 2.0);
        let before = grid.clone();
        grid.set(IVec2::new(100, 5), 1.0);
        assert_eq!(
            (grid.get(IVec2::new(-70, 5)), before.get(IVec2::new(100, 5))),
            (2.0, 0.0)
        );
        let mut changed = Vec::new();
        before.changes(&grid, &mut changed);
        assert_eq!(changed, [Rect::new(98.0, 3.0, 102.0, 7.0)]);
        assert!(before != grid && grid == grid.clone());
    }

    #[test]
    fn sampling_is_smooth_and_keeps_constants() {
        let mut grid = EditGrid::<f32>::new(2.0);
        for (at, _) in grid.around(Vec2::ZERO, 20.0) {
            grid.set(at, 3.0);
        }
        assert!((grid.sample(Vec2::new(1.3, -4.7)) - 3.0).abs() < 1e-5);
        let step = (0..4000).map(|i| grid.sample(Vec2::new(i as f32 * 0.01, 0.0)));
        let step: Vec<f32> = step.collect();
        assert!(step.windows(2).all(|w| (w[0] - w[1]).abs() < 0.02) && step[3999] == 0.0);
    }

    #[test]
    fn strokes_survive_a_file() {
        let mut grid = EditGrid::<SurfaceWeights>::new(0.5);
        grid.set(IVec2::new(-3, 900), [1, 2, 3, 4, 5]);
        let back = EditGrid::unpack(0.5, &grid.pack()).unwrap();
        assert!(grid == back);
        assert!(EditGrid::<f32>::unpack(0.5, "nonsense!").is_err());
        assert!(EditGrid::<f32>::unpack(0.5, &grid.pack()).is_err());
    }

    #[test]
    fn light_strokes_reach_their_goal() {
        let mut weights = [0; 5];
        for _ in 0..600 {
            weights = blend_surface(weights, Some(Surface::Snow), 0.02);
        }
        assert_eq!(weights, [0, 0, 0, 255, 0]);
        for _ in 0..600 {
            weights = blend_surface(weights, None, 0.02);
        }
        assert_eq!(weights, [0; 5]);
    }
}
