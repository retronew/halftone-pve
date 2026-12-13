//! Software renderer for Linux fbdev and offline preview. Uses an embedded OFL font.
use crate::ui::*;
use anyhow::{Result, ensure};
use fontdue::{Font, FontSettings, Metrics};
use ratatui::style::{Color, Modifier};
use std::{collections::HashMap, fs::File, io::BufWriter, path::Path};

// The ring changes its fill and palette every frame. Its geometry only
// depends on the radius and the fixed pixel pitch of this canvas.
struct RingPixel {
    x: u16,
    y: u16,
    angle: f32,
    rim: bool,
    lit: bool,
    stripe: bool,
    outer: bool,
}
#[derive(Default)]
struct Ring {
    radius: usize,
    pixels: Vec<RingPixel>,
}
impl Ring {
    fn prepare(&mut self, radius: usize, unit: usize) {
        if self.radius == radius {
            return;
        }
        self.radius = radius;
        self.pixels.clear();
        for j in 0..2 * radius {
            for i in 0..2 * radius {
                let dx = i as f64 + 0.5 - radius as f64;
                let dy = j as f64 + 0.5 - radius as f64;
                let d = (dx * dx + dy * dy).sqrt() / radius as f64;
                if !(0.615..=1.).contains(&d) {
                    continue;
                }
                let b = BAYER[(j / unit) % 4][(i / unit) % 4];
                self.pixels.push(RingPixel {
                    x: i as u16,
                    y: j as u16,
                    angle: (dx.atan2(-dy) / std::f64::consts::TAU).rem_euclid(1.) as f32,
                    rim: !(0.63..0.984).contains(&d),
                    lit: b < ((d - 0.615) * 25. + 5.) as usize,
                    stripe: (i + j) % (3 * unit) < unit,
                    outer: d > 0.93,
                });
            }
        }
    }
}

pub struct Canvas {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<u32>,
    fonts: [Font; 2],
    glyphs: HashMap<(char, usize, bool), (Metrics, Vec<u8>)>,
    prism: Option<crate::motion::Prism>,
    ring: Ring,
    cx: f64,
    cy: f64,
    cols: usize,
    rows: usize,
}

impl Canvas {
    pub fn new(w: usize, h: usize) -> Result<Self> {
        ensure!(
            (640..=8192).contains(&w) && (400..=8192).contains(&h) && w * h <= 34000000,
            "Unsupported display size {w}x{h}"
        );
        let fonts = [
            &include_bytes!("../assets/JetBrainsMono-Regular.ttf")[..],
            &include_bytes!("../assets/JetBrainsMono-Bold.ttf")[..],
        ]
        .map(|b| Font::from_bytes(b, FontSettings::default()).expect("embedded font"));
        let unit = (w as f64 / 152.).min(h as f64 / 82.).max(7.);
        let cols = (w as f64 / unit).round() as usize;
        let rows = (h as f64 / (unit * 1.93)).round() as usize;
        Ok(Self {
            w,
            h,
            fonts,
            glyphs: HashMap::new(),
            rgb: vec![BG; w * h],
            prism: None,
            ring: Ring::default(),
            cx: w as f64 / cols as f64,
            cy: h as f64 / rows as f64,
            cols,
            rows,
        })
    }
    pub fn layout(&self) -> (usize, usize) {
        (self.cols, self.rows)
    }
    pub fn player_edge(&self, scene: &Scene) -> usize {
        scene.player_slot.map_or(self.w, |slot| self.area(slot).x)
    }
    fn area(&self, r: Area) -> Area {
        let sx = |x: usize| (x as f64 * self.cx).round() as usize;
        let sy = |y: usize| (y as f64 * self.cy).round() as usize;
        Area {
            x: sx(r.x),
            y: sy(r.y),
            w: sx(r.x + r.w) - sx(r.x),
            h: sy(r.y + r.h) - sy(r.y),
        }
    }
    fn set(&mut self, x: usize, y: usize, c: u32) {
        if x < self.w && y < self.h {
            self.rgb[y * self.w + x] = c;
        }
    }
    fn rect(&mut self, x: usize, y: usize, w: usize, h: usize, c: u32) {
        if x >= self.w {
            return;
        }
        for j in y..(y + h).min(self.h) {
            self.rgb[j * self.w + x..j * self.w + (x + w).min(self.w)].fill(c);
        }
    }
    fn letter(&mut self, ch: char, x: f64, cy: f64, size: usize, bold: bool, c: u32) {
        let (m, alpha) = self
            .glyphs
            .entry((ch, size, bold))
            .or_insert_with(|| self.fonts[bold as usize].rasterize(ch, size as f32));
        let left = (x - m.advance_width as f64 * 0.5).round() as isize + m.xmin as isize;
        let top = (cy + size as f64 * 0.36).round() as isize - m.ymin as isize - m.height as isize;
        for j in 0..m.height {
            let yy = (top + j as isize) as usize;
            if yy >= self.h {
                continue;
            }
            for i in 0..m.width {
                let xx = (left + i as isize) as usize;
                if xx >= self.w {
                    continue;
                }
                let a = alpha[j * m.width + i];
                if a != 0 {
                    let p = &mut self.rgb[yy * self.w + xx];
                    *p = if a == 255 {
                        c
                    } else {
                        mix(*p, c, a as f64 / 255.)
                    };
                }
            }
        }
    }
    fn ring(&mut self, r: Area, v: f64, c: u32, glow: Option<f64>) {
        let center_x = r.x + r.w / 2;
        let center_y = r.y + r.h / 2;
        let radius = r.w.min(r.h) / 2 - 2;
        let unit = (self.cx / 4.).round().max(1.) as usize;
        self.ring.prepare(radius, unit);
        let prism = self.prism.filter(|_| !matches!(c, RED | AMBER));
        let head = glow.map(|time| (time / 3.8).fract());
        for px in &self.ring.pixels {
            let a = px.angle as f64;
            let c = prism.map_or(c, |p| p.hue(a * 1.8));
            let mut ink = if a < v {
                if px.rim {
                    mix(c, FG, 0.12)
                } else if px.lit {
                    mix(c, FG, 0.15 * a)
                } else {
                    mix(BG, c, 0.10)
                }
            } else if px.stripe {
                0x4b5269
            } else {
                0x171b27
            };
            if px.outer
                && let Some(head) = head
            {
                let tail = if head < a { head + 1. - a } else { head - a };
                if tail < 0.18 {
                    ink = mix(ink, mix(c, FG, 0.84), (1. - tail / 0.18).powi(2));
                }
            }
            let x = center_x - radius + px.x as usize;
            let y = center_y - radius + px.y as usize;
            self.rgb[y * self.w + x] = ink;
        }
        let text = format!("{:.0}%", v * 100.);
        let size = (radius as f64 * 0.37).round() as usize;
        let step = size as f64 * 0.60;
        for (k, ch) in text.chars().enumerate() {
            self.letter(
                ch,
                center_x as f64 + (k as f64 + 0.5 - text.len() as f64 * 0.5) * step,
                center_y as f64,
                size,
                true,
                FG,
            );
        }
    }
    pub fn draw(&mut self, scene: &Scene) {
        self.prism = scene.spectrum();
        self.rgb.fill(BG);
        let font_size = (self.cx * 1.58).round() as usize;
        for (idx, cell) in scene.buf.content.iter().enumerate() {
            let Some(ch) = cell.symbol().chars().next() else {
                continue;
            };
            if ch == ' ' {
                continue;
            }
            let c = match cell.fg {
                Color::Rgb(r, g, b) => u32::from_be_bytes([0, r, g, b]),
                _ => FG,
            };
            self.letter(
                ch,
                (idx % self.cols) as f64 * self.cx + self.cx / 2.,
                (idx / self.cols) as f64 * self.cy + self.cy / 2.,
                font_size,
                cell.modifier.contains(Modifier::BOLD),
                c,
            );
        }
        for art in &scene.art {
            match art {
                Art::Sprite(r, s) => self.sprite(self.area(*r), s, scene.mode),
                Art::Rule(r) => {
                    let a = self.area(*r);
                    self.rect(
                        a.x,
                        a.y + a.h / 2,
                        a.w,
                        (self.cy / 22.).round().max(1.) as usize,
                        RULE,
                    );
                }
                Art::Heat(p) => self.heat(p, scene.glow),
                Art::Plot(chart) => self.plot(chart, scene.mode, scene.glow),
                Art::Ring(r, val, c) => self.ring(self.area(*r), *val, *c, scene.glow),
                Art::Number(r, text) => {
                    let a = self.area(*r);
                    let step = (a.h / 6).min(a.w / 20);
                    let mut x = a.x;
                    for ch in text.chars() {
                        let digits = crate::glyph::digit(ch);
                        let w = if ch == '.' { 1 } else { 3 };
                        for (row, bits) in digits.iter().enumerate() {
                            for col in 0..w {
                                if bits & (1 << (w - 1 - col)) != 0 {
                                    self.rect(
                                        x + col * step,
                                        a.y + row * step + step / 2,
                                        step,
                                        step,
                                        if ch == '%' { MUTED } else { FG },
                                    );
                                }
                            }
                        }
                        x += (w + 1) * step;
                    }
                }
                Art::Bar(r, val, c) => {
                    let a = self.area(*r);
                    let h = (a.h / 4).max(2);
                    let y = a.y + (a.h - h) / 2;
                    let split = (a.w as f64 * val.unwrap_or(0.).clamp(0., 1.)).round() as usize;
                    let dots = (self.cx * 0.7).round() as usize;
                    for i in 0..a.w {
                        if i < split {
                            let ink = self
                                .prism
                                .filter(|_| !matches!(*c, RED | AMBER))
                                .map_or(*c, |p| p.hue(i as f64 / a.w as f64 + r.y as f64 * 0.08));
                            self.rect(
                                a.x + i,
                                y,
                                1,
                                h,
                                mix(BG, ink, 0.52 + 0.48 * i as f64 / split as f64),
                            );
                        } else if i % dots < dots / 2 {
                            self.rect(a.x + i, y, 1, h, 0x333b4d);
                        }
                    }
                }
                Art::Dot(r, c) => {
                    let a = self.area(*r);
                    let radius = a.w as f64 * 0.40;
                    for j in 0..a.h {
                        for i in 0..a.w {
                            if (i as f64 - a.w as f64 / 2.).hypot(j as f64 - a.h as f64 / 2.)
                                <= radius
                            {
                                self.set(a.x + i, a.y + j, *c);
                            }
                        }
                    }
                }
                Art::Logo(r, c) => {
                    let a = self.area(*r);
                    let unit = (self.cx / 5.).round().max(1.) as usize;
                    for j in a.h / 6..a.h * 5 / 6 {
                        for i in 0..a.w {
                            if BAYER[j / unit % 4][i / unit % 4] < i * 16 / a.w + 2 {
                                self.set(a.x + i, a.y + j, *c);
                            }
                        }
                    }
                }
            }
        }
    }
    pub fn png(&self, path: &Path) -> Result<()> {
        let mut encoder = png::Encoder::new(
            BufWriter::new(File::create(path)?),
            self.w as u32,
            self.h as u32,
        );
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut data = Vec::with_capacity(self.rgb.len() * 3);
        for px in &self.rgb {
            data.extend_from_slice(&px.to_be_bytes()[1..]);
        }
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&data)?;
        writer.finish()?;
        Ok(())
    }
}

#[path = "plots.rs"]
mod plots;
