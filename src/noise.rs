//! Small seeded gradient noise, so the crate needs no extra dependency.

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

/// Gradient noise, roughly in `-1..1`.
pub fn noise(p: Vec2, seed: u32) -> f32 {
    let cell = p.floor();
    let f = p - cell;
    let c = cell.as_ivec2();
    let corner = |dx: i32, dy: i32| {
        let o = IVec2::new(dx, dy);
        let angle =
            random(c.x.wrapping_add(dx), c.y.wrapping_add(dy), seed) * std::f32::consts::TAU;
        Vec2::from_angle(angle).dot(f - o.as_vec2())
    };
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let bottom = corner(0, 0) + (corner(1, 0) - corner(0, 0)) * u.x;
    let top = corner(0, 1) + (corner(1, 1) - corner(0, 1)) * u.x;
    (bottom + (top - bottom) * u.y) * 1.5
}

/// [`noise`] and its slope along both axes.
pub(crate) fn noise_slope(p: Vec2, seed: u32) -> (f32, Vec2) {
    let cell = p.floor();
    let f = p - cell;
    let c = cell.as_ivec2();
    // Slope of each corner, and its height at `p`.
    let corner = |dx: i32, dy: i32| {
        let angle =
            random(c.x.wrapping_add(dx), c.y.wrapping_add(dy), seed) * std::f32::consts::TAU;
        let slope = Vec2::from_angle(angle);
        (slope, slope.dot(f - IVec2::new(dx, dy).as_vec2()))
    };
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let du = f * f * (f * (f - 2.0) + 1.0) * 30.0;
    let [(ga, a), (gb, b), (gc, c), (gd, d)] =
        [corner(0, 0), corner(1, 0), corner(0, 1), corner(1, 1)];
    let twist = a - b - c + d;
    let value = a + (b - a) * u.x + (c - a) * u.y + twist * u.x * u.y;
    let slope = ga
        + (gb - ga) * u.x
        + (gc - ga) * u.y
        + (ga - gb - gc + gd) * u.x * u.y
        + du * (Vec2::new(u.y, u.x) * twist + Vec2::new(b - a, c - a));
    (value * 1.5, slope * 1.5)
}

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
