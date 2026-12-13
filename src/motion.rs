//! Interpolate presentation only. Never manufacture samples or poll a data source.
use crate::ui::*;
use std::time::{Duration, Instant};

pub fn ease(t: f64) -> f64 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
pub fn beam(time: Option<f64>, position: f64, seed: usize) -> f64 {
    let Some(time) = time else { return 0. };
    let head = (time / 4.6 + seed as f64 * 0.013).fract() * 1.25 - 0.07;
    let dist = head - position;
    (1. - dist.abs() / if dist < 0. { 0.018 } else { 0.15 })
        .max(0.)
        .powi(2)
}

/// A moving hue field shared by both renderers. Only chart ink and clip
/// midtones use it. Labels, health indicators and warning colors stay stable.
#[derive(Clone, Copy)]
pub struct Prism {
    offset: usize,
    mask: usize,
}
impl Prism {
    pub fn hue(self, phase: f64) -> u32 {
        const RAMP: [u32; 8] = [
            0xff458b, 0xff8837, 0xffea54, 0x49ff99, 0x24e9ff, 0x5483ff, 0xb565ff, 0xff458b,
        ];
        // 1024 colors cover a full turn. Never interpolate again for every lit pixel.
        static LUT: std::sync::LazyLock<[u32; 1024]> = std::sync::LazyLock::new(|| {
            std::array::from_fn(|i| {
                let u = i as f64 * 7. / 1024.;
                let k = u as usize;
                mix(RAMP[k], RAMP[k + 1], ease(u - k as f64))
            })
        });
        LUT[((phase * 1024.) as usize).wrapping_sub(self.offset) & self.mask]
    }
    // Stagger changes between terminal cells instead of sending an RGB escape
    // sequence for every colored cell on every frame. Pixels retain the full ramp.
    pub fn terminal(mut self) -> Self {
        self.mask = 0x3c0;
        self
    }
    pub fn pair(self, x: f64, row: usize) -> [u32; 2] {
        let u = x * 1.3 + row as f64 * 0.071;
        [self.hue(u), self.hue(u + 0.31)]
    }
    pub fn heat(self, x: f64, y: f64, value: u8) -> u32 {
        let strength = value as f64 / 100.;
        let ink = self.hue(x * 1.44 + y * 0.56 + strength * 0.16);
        mix(
            mix(0x141a28, ink, strength.sqrt()),
            FG,
            strength.powi(4) * 0.35,
        )
    }
    pub fn sprite(self, ink: u32, x: f64, y: f64) -> u32 {
        // Keep outlines dark and specular highlights white.
        let peak = (ink >> 16).max((ink >> 8) & 255).max(ink & 255);
        if peak < 28 || ink == FG {
            return ink;
        }
        let wave = self.hue(x * 0.77 + y * 0.84);
        mix(ink, mix(BG, wave, peak as f64 / 255.), 0.72)
    }
}

impl Scene {
    pub fn spectrum(&self) -> Option<Prism> {
        self.prism.then(|| Prism {
            offset: (self.glow.unwrap_or(0.) * 0.72 * 1024.) as usize,
            mask: 1023,
        })
    }
}

impl Scene {
    pub fn tween(&mut self, prev: &Scene, phase: f64) {
        if self.buf.area != prev.buf.area || phase >= 1. {
            return;
        }
        let t = ease(phase * 1.8);
        for (art, old) in self.art.iter_mut().zip(&prev.art) {
            match (art, old) {
                (Art::Plot(p), Art::Plot(q))
                    if p.rect == q.rect && p.flip == q.flip && p.colors == q.colors =>
                {
                    p.scale = q.scale + (p.scale - q.scale) * t;
                    let n = p.series.len();
                    if n < 2 {
                        continue;
                    }
                    if p.bars {
                        if t < 1. {
                            p.prior = Some((q.series.clone(), t));
                        }
                    } else if n == q.series.len() {
                        p.series.insert(0, q.series[0]);
                        p.scroll = (phase, 1. - phase);
                    } else if n == q.series.len() + 1 {
                        p.scroll = (0., 1. - phase);
                    }
                }
                (Art::Heat(p), Art::Heat(q))
                    if p.rect == q.rect && p.rows.len() == q.rows.len() =>
                {
                    for (row, old) in p.rows.iter_mut().zip(&q.rows) {
                        if row.len() == old.len() && !old.is_empty() {
                            row.insert(0, old[0]);
                        }
                    }
                    p.offset = 1. - phase;
                }
                (Art::Ring(a, v, c), Art::Ring(b, u, d))
                | (Art::Bar(a, Some(v), c), Art::Bar(b, Some(u), d))
                    if a == b && c == d =>
                {
                    *v = u + (*v - u) * t;
                }
                _ => {}
            }
        }
    }
}

pub struct Stage {
    base: Option<Scene>,
    from: Option<Scene>,
    epoch: Instant,
    stamp: Instant,
    span: f64,
}
impl Stage {
    pub fn new(dt: Duration) -> Self {
        let now = Instant::now();
        Self {
            base: None,
            from: None,
            epoch: now,
            stamp: now,
            span: dt.as_secs_f64().min(2.),
        }
    }
    pub fn update(&mut self, next: Scene, animate: bool, now: Instant) {
        let old = self.base.replace(next);
        self.from = old.filter(|_| animate);
        self.stamp = now;
    }
    pub fn active(&self, now: Instant) -> bool {
        self.from.is_some() && now.duration_since(self.stamp).as_secs_f64() <= self.span
    }
    pub fn frame(&mut self, now: Instant) -> Scene {
        let mut scene = self.base.as_ref().expect("stage initialized").clone();
        if let Some(old) = &self.from {
            let f = now.duration_since(self.stamp).as_secs_f64() / self.span;
            if f >= 1. {
                self.from = None
            } else {
                scene.tween(old, f)
            }
        }
        if scene.glow.is_some() {
            scene.glow = Some(now.duration_since(self.epoch).as_secs_f64());
        }
        scene
    }
}

// Static when motion is off. A single snapshot is kept only during a view change.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
#[derive(Default)]
pub struct Wipe {
    start: Option<Instant>,
    old: Vec<u32>,
    limit: Option<usize>,
}
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
impl Wipe {
    pub fn begin(&mut self, rgb: &[u32], now: Instant) {
        self.old.clear();
        self.old.extend_from_slice(rgb);
        self.start = Some(now);
        self.limit = None;
    }
    pub fn limit(&mut self, right: usize) {
        self.limit = Some(right);
    }
    pub fn active(&self) -> bool {
        self.start.is_some()
    }
    pub fn apply(&mut self, rgb: &mut [u32], w: usize, now: Instant) {
        let Some(t0) = self.start else { return };
        let t = now.duration_since(t0).as_secs_f64() / 0.38;
        if t >= 1. || self.old.len() != rgb.len() {
            *self = Self::default();
            return;
        }
        let right = self.limit.unwrap_or(w).min(w);
        let step = (right / 370).max(2);
        let head = ease(t) * 1.28;
        let h = rgb.len() / w;
        for (y, (out, old)) in rgb
            .chunks_exact_mut(w)
            .zip(self.old.chunks_exact(w))
            .enumerate()
        {
            let w = right;
            let pos = (head - 0.12 * y as f64 / h as f64) * w as f64;
            let r = pos.clamp(0., w as f64) as usize;
            out[r..right].copy_from_slice(&old[r..right]);
            let l = (pos - 0.16 * w as f64).max(0.) as usize;
            for x in l..r {
                if (x as f64) + 0.01 * (BAYER[y / step % 4][x / step % 4] + 1) as f64 * w as f64
                    > pos
                {
                    out[x] = old[x]
                }
            }
        }
    }
}
