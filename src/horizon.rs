//! What is seen beyond the edges of the map: ranges of hills, mountains or islands,
//! painted all around once when the game starts, and lit by the sun of the game.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::art::{Painting, mix, noise, random, smooth};

/// The painting behind the terrain.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Horizon {
    None,
    /// Soft green hills, one behind the other.
    #[default]
    Hills,
    /// Wooded ridges.
    Forest,
    /// High ranges, with snow on their tops.
    Mountains,
    /// The same deep in winter.
    SnowyMountains,
    /// Islands on the sea.
    Islands,
}

impl Horizon {
    pub const ALL: [Self; 6] = [
        Self::None,
        Self::Hills,
        Self::Forest,
        Self::Mountains,
        Self::SnowyMountains,
        Self::Islands,
    ];
    /// How many of them are paintings.
    pub(crate) const PAINTED: usize = Self::ALL.len() - 1;

    /// Which of the paintings of [`TerrainArt`](crate::TerrainArt) it is.
    pub(crate) fn index(self) -> Option<usize> {
        (self as usize).checked_sub(1)
    }
}

const WIDTH: usize = 4096;
const HEIGHT: usize = 256;
/// Rows under the horizon. Mirrored in sky.wesl.
const UNDER: f32 = 40.0;

/// A line of relief. Heights are in pixels, 650 of them for a radian.
struct Range {
    low: f32,
    tall: f32,
    /// Summits around the whole horizon.
    summits: i32,
    /// 0 for round hills, 1 for sharp peaks.
    sharp: f32,
    /// How much of the haze lies before it.
    away: f32,
    /// Height of the last plants, then of the first snow.
    woods: f32,
    snow: f32,
    /// Height of the trees along its top.
    trees: f32,
    /// Part of the horizon with nothing.
    gaps: f32,
}

/// The farthest first.
fn ranges(kind: Horizon) -> Vec<Range> {
    let range = |low, tall, summits, sharp, away| Range {
        low,
        tall,
        summits,
        sharp,
        away,
        woods: 999.0,
        snow: 999.0,
        trees: 0.0,
        gaps: 0.0,
    };
    match kind {
        Horizon::None => Vec::new(),
        Horizon::Hills => vec![
            Range {
                woods: 44.0,
                ..range(26.0, 84.0, 22, 0.6, 0.76)
            },
            range(18.0, 52.0, 27, 0.15, 0.6),
            Range {
                trees: 2.0,
                ..range(6.0, 42.0, 23, 0.0, 0.46)
            },
            Range {
                trees: 4.0,
                ..range(-4.0, 30.0, 31, 0.0, 0.32)
            },
        ],
        Horizon::Forest => vec![
            Range {
                woods: 56.0,
                ..range(28.0, 96.0, 20, 0.6, 0.74)
            },
            Range {
                trees: 3.5,
                ..range(18.0, 62.0, 24, 0.25, 0.58)
            },
            Range {
                trees: 7.0,
                ..range(6.0, 48.0, 21, 0.1, 0.42)
            },
            Range {
                trees: 12.0,
                ..range(-6.0, 32.0, 29, 0.0, 0.28)
            },
        ],
        Horizon::Mountains => vec![
            Range {
                woods: -99.0,
                snow: 74.0,
                ..range(50.0, 160.0, 25, 1.0, 0.68)
            },
            Range {
                woods: -99.0,
                snow: 92.0,
                ..range(20.0, 135.0, 19, 1.0, 0.5)
            },
            Range {
                woods: 58.0,
                trees: 3.0,
                ..range(0.0, 66.0, 25, 0.6, 0.34)
            },
        ],
        Horizon::SnowyMountains => vec![
            Range {
                woods: -99.0,
                snow: 6.0,
                ..range(50.0, 160.0, 25, 1.0, 0.66)
            },
            Range {
                woods: -99.0,
                snow: 14.0,
                ..range(20.0, 135.0, 19, 1.0, 0.48)
            },
            Range {
                woods: 52.0,
                snow: 58.0,
                trees: 5.0,
                ..range(0.0, 54.0, 25, 0.4, 0.34)
            },
        ],
        Horizon::Islands => vec![
            Range {
                gaps: 0.45,
                woods: 34.0,
                ..range(4.0, 80.0, 24, 0.7, 0.68)
            },
            Range {
                gaps: 0.55,
                woods: 20.0,
                trees: 3.0,
                ..range(0.0, 56.0, 18, 0.4, 0.46)
            },
        ],
    }
}

/// Noise around the horizon, repeating after a whole turn.
fn along(turn: f32, count: i32, seed: u32) -> f32 {
    noise(Vec2::new(turn * count as f32, 0.5), count, seed)
}

impl Range {
    /// Height of the relief, without the trees.
    fn top(&self, turn: f32, seed: u32) -> f32 {
        let mut height = 0.0;
        let (mut weight, mut total) = (1.0, 0.0);
        for octave in 0..6 {
            let n = along(turn, self.summits << octave, seed + octave);
            // Peaks where the noise crosses its middle.
            let peak = 1.0 - (2.0 * n - 1.0).abs() * 1.6;
            height += mix(n, peak.max(0.0), self.sharp) * weight;
            total += weight;
            weight *= mix(0.22, 0.46, self.sharp);
        }
        // Some summits are far higher than others.
        let giant = mix(0.55, 1.15, along(turn, self.summits / 2, seed + 20));
        let height = self.low + height / total * self.tall * giant * 1.25;
        // The highest ones stay in the painting.
        let height = if height > 150.0 {
            150.0 + 55.0 * ((height - 150.0) / 55.0).tanh()
        } else {
            height
        };
        if self.gaps == 0.0 {
            return height;
        }
        let land = along(turn, self.summits, seed + 30);
        (height + 6.0) * smooth(self.gaps, self.gaps + 0.3, land) - 6.0
    }

    /// Pointed trees, side by side.
    fn tree(&self, x: f32, seed: u32) -> f32 {
        let wide = (self.trees * 0.6).max(2.0);
        let count = (WIDTH as f32 / wide).round();
        let at = x / WIDTH as f32 * count;
        let mut top = 0.0_f32;
        for k in -1..=1 {
            let cell = (at.floor() as i32 + k).rem_euclid(count as i32);
            let center = at.floor() + k as f32 + mix(0.2, 0.8, random(cell, 0, seed));
            let size = mix(0.45, 1.0, random(cell, 1, seed));
            top = top.max(size * (1.0 - (at - center).abs() / 0.9));
        }
        top * self.trees
    }
}

/// The whole horizon, seamless sideways. r: how much it leans to the right, g: what it is
/// made of, from plants to rock to snow, b: how far it is, a: opacity. Multiplied by a.
pub(crate) fn painting(kind: Horizon) -> Painting {
    let mut texels = vec![[0.0_f32; 4]; WIDTH * HEIGHT];
    for (k, range) in ranges(kind).iter().enumerate() {
        let seed = 900 + kind as u32 * 100 + k as u32 * 40;
        let tops: Vec<f32> = (0..WIDTH)
            .map(|x| range.top((x as f32 + 0.5) / WIDTH as f32, seed))
            .collect();
        // Slope over a few pixels, then over the whole side of a mountain.
        let slope = |x: f32, reach: usize| {
            let x = x.rem_euclid(WIDTH as f32) as usize;
            let (a, b) = (tops[(x + WIDTH - reach) % WIDTH], tops[(x + reach) % WIDTH]);
            (a - b) / (2 * reach) as f32
        };
        for x in 0..WIDTH {
            let turn = x as f32 / WIDTH as f32;
            let crest = tops[x];
            let top = crest
                + if range.trees > 0.0 {
                    range.tree(x as f32, seed + 35)
                } else {
                    0.0
                };
            for y in 0..HEIGHT {
                let up = HEIGHT as f32 - UNDER - (y as f32 + 0.5);
                let cover = ((top - up) / 2.5 + 0.5).clamp(0.0, 1.0);
                if cover <= 0.0 {
                    continue;
                }
                let down = (crest - up).max(0.0);
                // Spurs wander as they come down from the summits.
                let wander = (noise(Vec2::new(turn * 200.0, up / 24.0 + 40.0), 200, seed + 36)
                    - 0.5)
                    * down.min(60.0)
                    * 0.9;
                let at = x as f32 + wander;
                let spurs = noise(
                    Vec2::new((at / WIDTH as f32).rem_euclid(1.0) * 320.0, up / 70.0 + 9.0),
                    320,
                    seed + 37,
                ) - 0.5;
                let near_top = smooth(70.0, 0.0, down);
                let lean = slope(at, 4) * near_top * 0.5
                    + slope(at, 22) * 0.9
                    + spurs * mix(1.1, 1.6, range.sharp) * smooth(0.0, 30.0, down);
                let ragged =
                    (noise(Vec2::new(turn * 500.0, up / 7.0 + 60.0), 500, seed + 38) - 0.5) * 22.0
                        + lean * 9.0;
                let rock = smooth(-3.0, 3.0, up + ragged - range.woods);
                let snow = smooth(-3.0, 3.0, up + ragged * 1.3 - range.snow);
                let matter = (rock * 0.5).max(snow);
                // Mist gathers in the valleys.
                let away = mix(
                    range.away,
                    1.0,
                    smooth(crest.max(30.0) * 0.8, -12.0, up) * 0.35,
                );
                let texel = &mut texels[y * WIDTH + x];
                for (to, v) in texel.iter_mut().zip([lean * 0.5 + 0.5, matter, away, 1.0]) {
                    *to = mix(*to, v.clamp(0.0, 1.0), cover);
                }
            }
        }
    }
    Painting::new(WIDTH, texels, 8, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horizons_have_no_seam() {
        for kind in Horizon::ALL {
            let painting = painting(kind);
            let Some(_) = kind.index() else {
                assert!(painting.levels[0].iter().all(|t| t[3] == 0.0));
                continue;
            };
            let opaque = |x: usize| {
                (0..HEIGHT)
                    .filter(|y| painting.levels[0][y * WIDTH + x][3] > 0.5)
                    .count()
            };
            assert!(opaque(0).abs_diff(opaque(WIDTH - 1)) < 12, "{kind:?}");
            // Nothing is cut at the top.
            assert!(
                painting.levels[0][..WIDTH].iter().all(|t| t[3] < 0.5),
                "{kind:?}"
            );
        }
    }
}
