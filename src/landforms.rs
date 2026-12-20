//! Shapes of the ground: the generated relief, and the landforms placed by hand on it.
//!
//! Everything here is a function of a position. Unlike a simulated erosion, any part can
//! be computed alone, which is what makes editing a large terrain immediate.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    data::smoothstep,
    noise::{fbm, noise, noise_slope},
};

/// A kind of [`Landform`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LandformKind {
    /// A smooth bump.
    #[default]
    Hill,
    /// Ridges and gullies rising to a peak.
    Mountain,
    /// Flat on top, with cliffs all around. With a negative height, a canyon.
    Plateau,
    /// A bowl with soft shores, for a lake or a bay. Its height is a depth.
    Basin,
}

impl LandformKind {
    pub const ALL: [Self; 4] = [Self::Hill, Self::Mountain, Self::Plateau, Self::Basin];
}

/// A shape placed on the terrain. It can be moved or removed at any time: what is above,
/// such as the roads and the plants, follows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Landform {
    pub kind: LandformKind,
    /// On the XZ plane.
    pub center: Vec2,
    pub radius: f32,
    pub height: f32,
    /// From 0, a perfect shape, to 1, a very broken one.
    pub roughness: f32,
    /// Length over width.
    pub stretch: f32,
    /// Direction of the length, in radians.
    pub rotation: f32,
    /// Each seed gives another shape.
    pub seed: u32,
}

impl Default for Landform {
    fn default() -> Self {
        Self::new(LandformKind::Hill, Vec2::ZERO)
    }
}

impl Landform {
    pub fn new(kind: LandformKind, center: Vec2) -> Self {
        let (radius, height, roughness) = match kind {
            LandformKind::Hill => (35.0, 9.0, 0.3),
            LandformKind::Mountain => (110.0, 70.0, 0.6),
            LandformKind::Plateau => (40.0, 16.0, 0.5),
            LandformKind::Basin => (35.0, 8.0, 0.4),
        };
        Self {
            kind,
            center,
            radius,
            height,
            roughness,
            stretch: 1.0,
            rotation: 0.0,
            seed: 1,
        }
    }

    /// Outside of this rectangle, the landform changes nothing.
    pub(crate) fn area(&self) -> Rect {
        let reach = self.radius * self.stretch.clamp(0.1, 10.0).max(1.0) * 1.35;
        Rect::from_center_half_size(self.center, Vec2::splat(reach.max(0.1)))
    }

    /// The ground at `p` once the landform is there.
    pub(crate) fn apply(&self, p: Vec2, ground: f32) -> f32 {
        let radius = self.radius.max(0.1);
        let local = Vec2::from_angle(-self.rotation).rotate(p - self.center) / radius;
        let q = local / Vec2::new(self.stretch.clamp(0.1, 10.0), 1.0);
        if q.length_squared() > 1.8 {
            return ground;
        }
        let rough = self.roughness.clamp(0.0, 1.0);
        let seed = self.seed ^ 0x1A4D;
        // An uneven outline.
        let d = q.length() * (1.0 + fbm(local * 1.7, 3, seed) * rough * 0.55);
        if d >= 1.0 {
            return ground;
        }
        match self.kind {
            LandformKind::Hill => ground + self.height * smoothstep(1.0, 0.0, d),
            LandformKind::Basin => ground - self.height.abs() * smoothstep(1.0, 0.25, d),
            LandformKind::Mountain => {
                let slope = (1.0 - d).powf(1.35) * smoothstep(1.0, 0.8, d);
                // Ridges run down from the peak, and fade at its foot.
                let ridges = eroded_ridges(local * 2.2, 6, seed ^ 0x77);
                let carved = 1.0 + (ridges - 0.55) * rough * 1.1;
                ground + self.height * slope * carved
            }
            LandformKind::Plateau => {
                // Cliffs take the same room whatever the size: about 1 m for 2 m of height.
                let wall = (self.height.abs() * 0.5 / radius).clamp(0.02, 0.6);
                let t = ((1.0 - d) / wall).min(1.0);
                // Two ledges break the cliff.
                let ledges = (t * 3.0).floor() + smoothstep(0.25, 0.75, (t * 3.0).fract());
                let t = t.lerp(ledges / 3.0, rough * 0.8);
                ground + self.height * t
            }
        }
    }
}

/// Ridged noise from 0 to 1, calmer on its slopes: each octave fades where the previous
/// ones are steep, as if the gullies had been washed out (after the derivative-damped
/// noise of Inigo Quilez).
pub(crate) fn eroded_ridges(p: Vec2, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut total, mut amplitude) = (0.0, 0.0, 1.0);
    let (mut slope, mut q) = (Vec2::ZERO, p);
    let turn = Vec2::from_angle(0.64);
    for octave in 0..octaves {
        let (n, gradient) = noise_slope(q, seed.wrapping_add(octave));
        slope += gradient * 0.6;
        let ridge = 1.0 - n.abs().min(1.0);
        sum += ridge * ridge * amplitude / (1.0 + slope.length_squared() * 0.35);
        total += amplitude;
        amplitude *= 0.5;
        q = turn.rotate(q) * 2.03 + 17.3;
    }
    sum / total
}

/// Mountain ranges and their valleys.
pub(crate) fn mountains(p: Vec2, amplitude: f32, wavelength: f32, seed: u32) -> f32 {
    let q = p / wavelength.max(0.01);
    // Where the ranges are.
    let range = smoothstep(-0.4, 0.2, fbm(q * 0.7, 2, seed ^ 0x3A11));
    let ridges = eroded_ridges(q + fbm(q * 1.3, 2, seed ^ 0x51) * 0.25, 7, seed ^ 0x9001);
    amplitude * (range * (0.12 + 1.35 * ridges * ridges) + 0.05 * fbm(q * 3.0, 3, seed))
}

/// Islands surrounded by water: 0 is the level of the sea. The border is always under it.
pub(crate) fn islands(p: Vec2, size: Vec2, amplitude: f32, wavelength: f32, seed: u32) -> f32 {
    let q = p / wavelength.max(0.01);
    let border = (size * 0.5 - p.abs()).min_element() / size.min_element();
    let border = smoothstep(0.02, 0.28, border + noise(q * 1.7, seed ^ 0xB0) * 0.05);
    let land = fbm(q, 5, seed) + 0.12;
    let land = (land + 1.0) * border - 1.0;
    // Gentle near the shore, on both sides.
    amplitude
        * if land > 0.0 {
            land.powf(1.3) * 1.6
        } else {
            -(-land).powf(1.1)
        }
}

/// Cuts slopes into steps of `step` metres with steep sides. `amount` is from 0 to 1.
pub(crate) fn terraces(p: Vec2, height: f32, step: f32, amount: f32, seed: u32) -> f32 {
    let step = step.max(0.5);
    let shift = noise(p / (step * 6.0), seed ^ 0x7E44) * 0.45;
    let level = height / step + shift;
    let cut = level.floor() + smoothstep(0.38, 0.62, level - level.floor());
    // Not everywhere: cliffs come and go along a slope.
    let here = smoothstep(-0.25, 0.1, fbm(p / (step * 9.0), 2, seed ^ 0xC1F));
    height.lerp((cut - shift) * step, amount.clamp(0.0, 1.0) * here)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn landforms_stay_in_their_area() {
        for kind in LandformKind::ALL {
            let shape = Landform {
                stretch: 2.5,
                rotation: 0.7,
                roughness: 1.0,
                ..Landform::new(kind, Vec2::new(12.0, -40.0))
            };
            let area = shape.area();
            let (mut inside, mut previous) = (false, 5.0);
            for i in 0..200_000 {
                let p = area.center()
                    + Vec2::new((i % 500) as f32 - 250.0, (i / 500) as f32 - 200.0) * 2.0;
                let h = shape.apply(p, 5.0);
                assert!(h.is_finite());
                if !area.contains(p) {
                    assert_eq!(h, 5.0, "{kind:?} {p}");
                }
                inside |= (h - 5.0).abs() > shape.height * 0.5;
                previous = h;
            }
            assert!(inside && previous == 5.0);
        }
    }

    #[test]
    fn islands_are_surrounded() {
        let size = Vec2::new(400.0, 300.0);
        for i in -20..=20 {
            let t = i as f32 / 40.0;
            for p in [Vec2::new(t, 0.5), Vec2::new(0.5, t), Vec2::new(t, -0.5)] {
                assert!(islands(p * size, size, 20.0, 120.0, 3) < -1.0);
            }
        }
        let land = (0..2500).filter(|i| {
            let p = Vec2::new((i % 50) as f32 - 25.0, (i / 50) as f32 - 25.0) / 50.0 * size;
            islands(p, size, 20.0, 120.0, 3) > 0.0
        });
        assert!(land.count() > 250);
    }
}
