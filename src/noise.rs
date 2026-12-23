//! Small seeded gradient noise, so the crate needs no extra dependency.

use std::{cell::Cell, f32::consts::TAU};

use bevy::math::{IVec2, Vec2};

pub(crate) fn hash(x: i32, y: i32, seed: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (y as u32).wrapping_mul(0x85EB_CA77)
        ^ seed.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

/// Uniform value in `0..1`.
pub(crate) fn random(x: i32, y: i32, seed: u32) -> f32 {
    (hash(x, y, seed) >> 8) as f32 / (1u32 << 24) as f32
}

/// The corners of a cell of the noise.
const CORNERS: [IVec2; 4] = [IVec2::ZERO, IVec2::X, IVec2::Y, IVec2::ONE];

/// Which way the noise rises at each of the [`CORNERS`] of a cell.
fn slopes(cell: IVec2, seed: u32) -> [Vec2; 4] {
    type Known = Cell<Option<(IVec2, u32, [Vec2; 4])>>;
    thread_local! {
        // What takes time is their sines, and the next point is mostly in the same cell.
        static LAST: [Known; 64] = const { [const { Cell::new(None) }; 64] };
    }
    let key = cell.x as u32 ^ (cell.y as u32).wrapping_mul(5) ^ seed.wrapping_mul(11);
    LAST.with(|last| {
        let last = &last[key as usize % last.len()];
        if let Some((at, of, slopes)) = last.get()
            && at == cell
            && of == seed
        {
            return slopes;
        }
        let slopes = CORNERS.map(|corner| {
            let at = cell.wrapping_add(corner);
            Vec2::from_angle(random(at.x, at.y, seed) * TAU)
        });
        last.set(Some((cell, seed, slopes)));
        slopes
    })
}

/// Gradient noise, roughly in `-1..1`.
pub fn noise(p: Vec2, seed: u32) -> f32 {
    let cell = p.floor();
    let f = p - cell;
    let slopes = slopes(cell.as_ivec2(), seed);
    let corner = |i: usize| slopes[i].dot(f - CORNERS[i].as_vec2());
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let bottom = corner(0) + (corner(1) - corner(0)) * u.x;
    let top = corner(2) + (corner(3) - corner(2)) * u.x;
    (bottom + (top - bottom) * u.y) * 1.5
}

/// [`noise`] and its slope along both axes.
pub(crate) fn noise_slope(p: Vec2, seed: u32) -> (f32, Vec2) {
    let cell = p.floor();
    let f = p - cell;
    let slopes = slopes(cell.as_ivec2(), seed);
    // Slope of each corner, and its height at `p`.
    let corner = |i: usize| (slopes[i], slopes[i].dot(f - CORNERS[i].as_vec2()));
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let du = f * f * (f * (f - 2.0) + 1.0) * 30.0;
    let [(ga, a), (gb, b), (gc, c), (gd, d)] = [corner(0), corner(1), corner(2), corner(3)];
    let twist = a - b - c + d;
    let value = a + (b - a) * u.x + (c - a) * u.y + twist * u.x * u.y;
    let slope = ga
        + (gb - ga) * u.x
        + (gc - ga) * u.y
        + (ga - gb - gc + gd) * u.x * u.y
        + du * (Vec2::new(u.y, u.x) * twist + Vec2::new(b - a, c - a));
    (value * 1.5, slope * 1.5)
}

/// No noise is further from 0: the slopes are of length 1, and the corners half a diagonal
/// away at most from the middle of a cell, where they add up.
pub(crate) const NOISE_MOST: f32 = 1.07;

/// Several octaves of [`noise`], roughly in `-1..1`.
pub fn fbm(p: Vec2, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amplitude, mut total, mut q) = (0.0, 1.0, 0.0, p);
    for octave in 0..octaves.max(1) {
        sum += noise(q, seed.wrapping_add(octave)) * amplitude;
        total += amplitude;
        amplitude *= 0.5;
        q = q * 2.03 + Vec2::splat(17.3);
    }
    sum / total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slope_matches_the_noise() {
        for i in 0..200 {
            let p = Vec2::new(i as f32 * 0.37 - 30.0, i as f32 * 0.213 + 5.0);
            let (value, slope) = noise_slope(p, 7);
            assert!((value - noise(p, 7)).abs() < 1e-4);
            let e = 0.01;
            let x = (noise(p + Vec2::X * e, 7) - noise(p - Vec2::X * e, 7)) / (2.0 * e);
            let y = (noise(p + Vec2::Y * e, 7) - noise(p - Vec2::Y * e, 7)) / (2.0 * e);
            assert!(slope.distance(Vec2::new(x, y)) < 0.02, "{slope} {x} {y}");
        }
    }
}
