use super::*;
use crate::motion::beam;

impl Canvas {
    pub(super) fn heat(&mut self, heat: &Heat, glow: Option<f64>) {
        let Area { x, y, w, h } = self.area(heat.rect);
        let cols = heat.width();
        let pitch = w as f64 / cols;
        let pad = (self.cx / 8.).round().max(1.) as usize;
        let palette: [_; 101] = std::array::from_fn(|i| heat.ink(i as u8));
        for (k, row) in heat.rows.iter().enumerate() {
            let top = y + k * h / heat.rows.len();
            let height = ((k + 1) * h / heat.rows.len() - k * h / heat.rows.len())
                .saturating_sub(pad)
                .max(1);
            let count = cols.ceil() as usize;
            for i in 0..=count {
                let offset = (heat.offset + cols - count as f64) * pitch;
                let a = ((i as f64 - 1.) * pitch + offset).round().max(0.) as usize;
                let b = ((i as f64 * pitch + offset).round() as usize).min(w);
                if b <= a {
                    continue;
                }
                let val = (row.len() + i)
                    .checked_sub(count + 1)
                    .and_then(|j| row.get(j))
                    .copied()
                    .flatten();
                let Some(level) = val else {
                    self.rect(
                        x + a,
                        top,
                        (b - a).saturating_sub(pad).max(1),
                        height,
                        0x131720,
                    );
                    continue;
                };
                let flash = beam(glow, a as f64 / w as f64, y);
                let base = self.prism.map_or(palette[level as usize], |p| {
                    p.heat(
                        a as f64 / w as f64,
                        k as f64 / heat.rows.len() as f64,
                        level,
                    )
                });
                let ink = mix(base, FG, flash * 0.43);
                let width = if b - a > pad { b - a - pad } else { 1 };
                self.rect(x + a, top, width, height, ink);
                if width >= 4 && height >= 5 {
                    let shadow = mix(BG, ink, 0.58);
                    for j in (0..height).step_by(3) {
                        for u in ((j / 3 % 2) * 2..width).step_by(4) {
                            self.set(x + a + u, top + j, shadow)
                        }
                    }
                }
            }
        }
    }

    pub(super) fn plot(&mut self, p: &Chart, mode: usize, glow: Option<f64>) {
        let Area { x, y, w, h } = self.area(p.rect);
        let dot = (self.cx / 5.).round().clamp(1., 6.) as usize;
        let span = h.saturating_sub(2 * dot + 1);
        let [a, b] = p.colors;
        let pitch = (self.cx * 2.5).round() as usize;
        let count = w.div_ceil(pitch).min(p.series.len()).max(1);
        let n = if p.bars { count } else { w };
        let row = |j| if p.flip { y + j } else { y + h - 1 - j };
        let map = |v: f64| (v / p.scale).clamp(0., 1.) * span as f64;
        let levels: Vec<_> = (0..n)
            .map(|i| p.point(i, n).map(|(lo, hi)| (map(lo), map(lo + hi))))
            .collect();
        for j in 0..4 {
            for i in (0..w).step_by(dot * 5) {
                self.rect(
                    x + i,
                    row(j * span / 4).saturating_sub(dot / 2),
                    dot,
                    dot,
                    0x262c39,
                )
            }
        }
        let base = mix(BG, a, 0.13);
        let hatch = mix(BG, b, 0.13);
        for i in 0..w {
            let idx = if p.bars { i * count / w } else { i };
            if p.bars && (i * count) % w / count >= (w / count).min(pitch) * 3 / 4 {
                continue;
            }
            let Some((low, high)) = levels[idx] else {
                continue;
            };
            if high <= 0. {
                continue;
            }
            let shine = beam(glow, i as f64 / w as f64, y);
            let [a, b] = self
                .prism
                .map_or([a, b], |prism| prism.pair(i as f64 / w as f64, p.rect.y));
            let (base, hatch) = if self.prism.is_some() {
                (mix(BG, a, 0.13), mix(BG, b, 0.13))
            } else {
                (base, hatch)
            };
            let bright = mix(a, FG, 0.065 + shine * 0.48);
            let upper = mix(b, FG, shine * 0.48);
            let ridge = mix(if high > low { b } else { a }, FG, 0.22 + shine * 0.76);
            let border = mix(a, FG, 0.23 + shine * 0.58);
            let dx = i / dot;
            let inv = 1. / low.max(1.);
            let top = high.ceil() as usize;
            for j in 0..top {
                let dy = j / dot;
                let ink = if top - j <= dot {
                    ridge
                } else if j as f64 >= low {
                    if (i + 4 * dot - j % (4 * dot)) % (4 * dot) < dot * 2 {
                        upper
                    } else {
                        hatch
                    }
                } else if low - j as f64 <= dot as f64 {
                    border
                } else {
                    let on = match mode {
                        1 => (dx + dy).is_multiple_of(2),
                        2 => (dx + 4 - dy % 4) % 4 < 2,
                        _ => {
                            let t = j as f64 * inv;
                            (BAYER[dy % 4][dx % 4] as f64) < (1. - t * t) * 14. + 1.
                        }
                    };
                    if on { bright } else { base }
                };
                self.set(x + i, row(j), ink);
            }
            // Subpixel ridge and a tapered moving highlight above the data.
            let outside = 0x181c27;
            self.set(
                x + i,
                row(top - 1),
                mix(outside, ridge, (high - top as f64 + 1.) * 0.8 + 0.2),
            );
            if glow.is_some() {
                let halo = (dot * 4).min(h - top);
                for k in 0..halo {
                    let falloff = (1. - k as f64 / halo as f64).powi(2);
                    self.set(
                        x + i,
                        row(top + k),
                        mix(BG, ridge, falloff * (0.14 + shine * 0.7)),
                    )
                }
            }
        }
    }
}

impl Canvas {
    pub(super) fn sprite(&mut self, area: Area, s: &crate::loops::Sprite, mode: usize) {
        use crate::loops::SIDE;
        let side = area.w.min(area.h);
        let x = area.x + (area.w - side) / 2;
        let y = area.y + area.h - side;
        let palette = s.palette();
        let grid = (side / 210).clamp(2, 6);
        let accent = s.colors[0];
        let mut spark = [0u32; 64];
        for (i, c) in spark.iter_mut().enumerate() {
            *c = mix(BG, accent, (64 - i) as f64 / 190.);
        }
        for j in (0..side).step_by(grid) {
            let dy = 2. * (j as f64 / side as f64) - 1.;
            for i in (0..side).step_by(grid) {
                let dx = 2. * (i as f64 / side as f64) - 1.;
                let sx = (i + grid / 2).min(side - 1) * SIDE / side;
                let sy = (j + grid / 2).min(side - 1) * SIDE / side;
                let v = s.at(sx, sy);
                let u = i / grid;
                let t = j / grid;
                let bayer = BAYER[t % 4][u % 4];
                let ink = if v == 0 {
                    let d = dx * dx + dy * dy;
                    if d > 1. || !(u + t).is_multiple_of(3) || bayer > 9 {
                        continue;
                    }
                    spark[((d * 63.) as usize).min(63)]
                } else {
                    let k = match mode {
                        1 => {
                            if (u + t).is_multiple_of(2) {
                                4
                            } else {
                                12
                            }
                        }
                        2 => ((u + 4 - t % 4) % 4) * 4 + 2,
                        _ => bayer,
                    };
                    palette[v as usize][k]
                };
                let ink = self.prism.map_or(ink, |p| {
                    p.sprite(ink, i as f64 / side as f64, j as f64 / side as f64)
                });
                let size = if v == 0 || mode == 1 { grid - 1 } else { grid };
                self.rect(x + i, y + j, size.min(side - i), size.min(side - j), ink);
            }
        }
        let stroke = (grid / 2).max(1);
        for (cx, cy) in [
            (x, y),
            (x + side - 1, y),
            (x, y + side - 1),
            (x + side - 1, y + side - 1),
        ] {
            let len = side / 29;
            let ink = mix(BG, accent, 0.62);
            self.rect(
                if cx == x { x } else { x + side - len },
                if cy == y { y } else { y + side - stroke },
                len,
                stroke,
                ink,
            );
            self.rect(
                if cx == x { x } else { x + side - stroke },
                if cy == y { y } else { y + side - len },
                stroke,
                len,
                ink,
            );
        }
    }
}
