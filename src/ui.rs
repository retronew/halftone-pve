//! The TTY and pixel backends share layout, values, scales and keyboard state.
use crate::data::*;
use chrono::{DateTime, Local};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
};

const VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));
pub const BG: u32 = 0x0b0c10;
pub const FG: u32 = 0xf0f3fc;
pub const MUTED: u32 = 0x98a1b6;
pub const FAINT: u32 = 0x717d94;
pub const RULE: u32 = 0x303541;
pub const MINT: u32 = 0x55e8a8;
pub const AMBER: u32 = 0xffbc68;
pub const RED: u32 = 0xff757e;
pub const THEMES: [[u32; 6]; 12] = [
    [0x399aff, 0xa17aff, 0x48dfb2, 0x54b6ff, 0xff9962, 0xff719a],
    [0x1adeb4, 0x62aaff, 0x7dbaff, 0xa87fff, 0xedce69, 0x63e5ac],
    [0xff9953, 0xff6580, 0xf7c568, 0xec764e, 0xf27691, 0xd298ff],
    [0x45efff, 0xff4fa6, 0xb18cff, 0x48dafe, 0xffbd57, 0xff5397],
    [0x7ff590, 0x3bcd77, 0xafff7e, 0x49cfa3, 0xbee78d, 0x6fd89e],
    [0xff9fb5, 0xc398ff, 0xfed5cd, 0xc8a0ec, 0xff7694, 0xfcc89b],
    [0xa2dbff, 0x6d89ff, 0x80ecfc, 0xd7ddff, 0x839df7, 0x70caea],
    [0xffd260, 0xff795c, 0xfdec9a, 0xff9368, 0xffb347, 0xf46c4e],
    [0xb7ff45, 0x4dded5, 0xbaff5c, 0x558bfe, 0xf5e552, 0xcb85ff],
    [0xccacff, 0x8469ff, 0xf694ea, 0xfdbde4, 0x8da5ff, 0x79efe1],
    [0xf5f5f5, 0x9ca5b7, 0xd6dde5, 0x818ea1, 0xf8f8f8, 0xa1acbb],
    [0xff565d, 0xff9769, 0xe992a7, 0xff5e6e, 0xffcac2, 0xff565d],
];
pub const THEME_NAMES: [&str; 12] = [
    "arcade", "lagoon", "ember", "neon", "phosphor", "sakura", "glacier", "amber", "acid", "iris",
    "mono", "crimson",
];
pub const VIEWS: [&str; 5] = ["overview", "compute", "flow", "inventory", "gpu"];
pub const GPU: usize = VIEWS.len() - 1;
pub const MOTIONS: [&str; 4] = ["off", "smooth", "glow", "prism"];
pub const PRISM: usize = 3;
pub const MODES: [&str; 3] = ["gradient", "dots", "hatch"];
pub const BAYER: [[usize; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
pub fn color(c: u32) -> Color {
    Color::Rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}
pub fn mix(a: u32, b: u32, t: f64) -> u32 {
    let f = |shift: u32| {
        let x = ((a >> shift) & 255) as f64;
        let y = ((b >> shift) & 255) as f64;
        ((x + (y - x) * t.clamp(0., 1.)).round() as u32) << shift
    };
    f(16) | f(8) | f(0)
}
#[derive(Default, Clone, PartialEq)]
pub struct View {
    pub gpu_count: usize,
    pub vfio: bool,
    pub hide_guest_gpu: bool,
    pub screen: usize,
    pub motion: usize,
    pub rotate: bool,
    pub player: bool,
    pub panel: usize,
    pub panel_page: usize,
    pub prior_motion: Option<usize>,
    pub missing: bool,
    pub help: bool,
    pub theme: usize,
    pub mode: usize,
    pub mem_sort: bool,
    pub page: usize,
    pub cores: bool,
    pub paused: bool,
}
impl View {
    pub fn sync_gpus(&mut self, model: &Model, disabled: bool) {
        if let Some(s) = &model.current {
            self.gpu_count = if disabled { 0 } else { s.gpus.len() };
            self.vfio = self.gpu_count > 0 && s.gpus.iter().any(Gpu::passthrough);
            if self.gpu_count == 0 {
                if self.screen == GPU {
                    self.screen = 0;
                    self.page = 0;
                }
                if self.panel == GPU {
                    self.panel = 0;
                    self.panel_page = 0;
                }
            }
        }
    }
    fn count(&self) -> usize {
        if self.gpu_count > 0 { VIEWS.len() } else { GPU }
    }
    fn active(&self) -> (usize, usize) {
        if self.player {
            (self.panel, self.panel_page)
        } else {
            (self.screen, self.page)
        }
    }
    fn active_mut(&mut self) -> (&mut usize, &mut usize) {
        if self.player {
            (&mut self.panel, &mut self.panel_page)
        } else {
            (&mut self.screen, &mut self.page)
        }
    }
    pub fn can_toggle_guest(&self) -> bool {
        self.vfio && !self.help && self.active().0 == GPU
    }
    fn guest_action(&self) -> &'static str {
        if self.hide_guest_gpu {
            "show VM"
        } else {
            "hide VM"
        }
    }
    fn keys(&self) -> &'static str {
        if self.gpu_count > 0 { "1-5" } else { "1-4" }
    }
    // Only timed rotation visits each card. Arrows still navigate whole views.
    fn next_stop(&self) -> (usize, usize) {
        let (screen, page) = self.active();
        if screen == GPU && self.gpu_count > 1 {
            let next = page % self.gpu_count + 1;
            if next < self.gpu_count {
                return (GPU, next);
            }
        }
        ((screen + 1) % self.count(), 0)
    }
    pub fn advance(&mut self) {
        let next = self.next_stop();
        let (screen, page) = self.active_mut();
        (*screen, *page) = next;
    }
    pub fn press(&mut self, c: char) {
        match c {
            ' ' => self.paused = !self.paused,
            't' => self.theme = (self.theme + 1) % THEMES.len(),
            'T' => self.theme = (self.theme + THEMES.len() - 1) % THEMES.len(),
            'a' => {
                self.prior_motion = Some(self.motion);
                self.motion = (self.motion + 1) % MOTIONS.len();
            }
            'x' => {
                if self.motion == PRISM {
                    self.motion = self.prior_motion.take().unwrap_or(2);
                } else {
                    self.prior_motion = Some(self.motion);
                    self.motion = PRISM;
                }
            }
            'r' => self.rotate = !self.rotate,
            'g' if self.can_toggle_guest() => self.hide_guest_gpu = !self.hide_guest_gpu,
            'h' | '?' => self.help = !self.help,
            '↑' | '↓' if !self.player || self.help => {}
            '5' if self.gpu_count == 0 => {}
            '1'..='5' | '>' | '<' | '↑' | '↓' => {
                let count = self.count();
                let (index, page) = self.active_mut();
                *index = match c {
                    '>' | '↓' => (*index + 1) % count,
                    '<' | '↑' => (*index + count - 1) % count,
                    _ => c as usize - '1' as usize,
                };
                *page = 0;
                self.help = false;
            }
            'd' => self.mode = (self.mode + 1) % 3,
            's' => {
                self.mem_sort = !self.mem_sort;
                self.panel_page = 0;
                self.page = 0
            }
            'c' => {
                self.cores = !self.cores;
                self.panel_page = 0;
                self.page = 0
            }
            'n' if self.player => self.panel_page = self.panel_page.wrapping_add(1),
            'n' => self.page = self.page.wrapping_add(1),
            _ => {}
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Area {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}
impl Area {
    pub fn end(self) -> usize {
        self.x + self.w
    }
}
#[derive(Clone)]
pub struct Chart {
    // Fraction of an extra sample to the left/right while scrolling.
    pub scroll: (f64, f64),
    pub flip: bool,
    pub rect: Area,
    pub series: Vec<Pair>,
    pub scale: f64,
    pub colors: [u32; 2],
    pub bars: bool,
    pub prior: Option<(Vec<Pair>, f64)>,
}
impl Chart {
    pub fn point(&self, i: usize, n: usize) -> Pair {
        let len = self.series.len();
        if len == 0 || len == 1 && i + 1 < n {
            return None;
        }
        if self.bars {
            let bucket = |data: &[Pair]| {
                let len = data.len();
                data[(i * len / n)..((i + 1) * len / n)]
                    .iter()
                    .flatten()
                    .copied()
                    .max_by(|a, b| (a.0 + a.1).total_cmp(&(b.0 + b.1)))
            };
            let value = bucket(&self.series);
            if let Some((prev, t)) = &self.prior
                && let (Some((a, b)), Some((c, d))) = (bucket(prev), value)
            {
                return Some((a + (c - a) * t, b + (d - b) * t));
            }
            return value;
        }
        let (start, tail) = self.scroll;
        let f = (start + i as f64 * ((len - 1) as f64 - start - tail) / (n - 1).max(1) as f64)
            .clamp(0., (len - 1) as f64);
        let j = f as usize;
        let t = f - j as f64;
        match (self.series[j], self.series[(j + 1).min(len - 1)]) {
            (Some(a), Some(b)) => Some((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)),
            (a, b) => {
                if t < 0.5 {
                    a
                } else {
                    b
                }
            }
        }
    }
}
#[derive(Clone)]
pub struct Heat {
    pub rect: Area,
    pub rows: Vec<Vec<Option<u8>>>,
    pub colors: [u32; 3],
    pub offset: f64,
}
#[derive(Clone)]
pub enum Art {
    Sprite(Area, crate::loops::Sprite),
    Heat(Heat),
    Plot(Chart),
    Ring(Area, f64, u32),
    Bar(Area, Option<f64>, u32),
    Number(Area, String),
    Logo(Area, u32),
    Rule(Area),
    Dot(Area, u32),
}
#[derive(Clone)]
pub struct Scene {
    pub(crate) player_slot: Option<Area>,
    timer_slot: Option<(usize, usize)>,
    pub glow: Option<f64>,
    pub prism: bool,
    pub buf: Buffer,
    pub art: Vec<Art>,
    pub mode: usize,
}
impl Scene {
    pub fn with_countdown(mut self, seconds: u64) -> Self {
        if let Some((x, y)) = self.timer_slot {
            self.put(x, y, format!("{:02}:{:02}", seconds / 60, seconds % 60), FG);
        }
        self
    }
    fn put(&mut self, x: usize, y: usize, v: impl AsRef<str>, c: u32) {
        let s = v.as_ref();
        if x >= self.buf.area.width as usize || y >= self.buf.area.height as usize {
            return;
        }
        let mut style = Style::default().fg(color(c)).bg(color(BG));
        if c == FG {
            style = style.add_modifier(Modifier::BOLD)
        }
        self.buf.set_string(x as u16, y as u16, s, style);
    }
    fn right(&mut self, x: usize, y: usize, v: impl AsRef<str>, c: u32) {
        let s = v.as_ref();
        self.put(x.saturating_sub(s.len()), y, s, c)
    }
    fn rule(&mut self, x: usize, y: usize, w: usize) {
        self.art.push(Art::Rule(Area { x, y, w, h: 1 }));
    }
    fn bar(&mut self, x: usize, y: usize, w: usize, val: Option<f64>, c: u32) {
        let ink = match val {
            Some(x) if x >= 0.95 => RED,
            Some(x) if x >= 0.85 => AMBER,
            _ => c,
        };
        self.art.push(Art::Bar(Area { x, y, w, h: 1 }, val, ink));
    }
    fn tag(&mut self, x: usize, y: usize, head: &str, val: impl AsRef<str>, c: u32) {
        self.put(x, y, head, c);
        self.put(x + head.len() + 1, y, val, FG);
    }
}
fn clip(s: &str, n: usize) -> String {
    if s.len() <= n {
        s.to_owned()
    } else {
        s.chars().take(n.saturating_sub(1)).chain(['~']).collect()
    }
}
pub fn pct(v: Option<f64>) -> String {
    v.map(|x| format!("{:.1}%", x * 100.))
        .unwrap_or_else(|| "--".into())
}
fn size(v: f64, rate: bool) -> String {
    let (d, unit) = [(T, "TiB"), (G, "GiB"), (M, "MiB"), (1024., "KiB")]
        .into_iter()
        .find(|(d, _)| v >= *d)
        .unwrap_or((1., "B"));
    let a = v / d;
    let precision = usize::from(a < 100. && a.fract() > 0.01);
    format!("{a:.precision$} {unit}{}", if rate { "/s" } else { "" })
}
fn pair(v: Pair) -> String {
    v.map(|(a, b)| format!("{} / {}", size(a, false), size(b, false)))
        .unwrap_or_else(|| "--".into())
}
fn pages<T>(list: &[T], i: usize, n: usize) -> (&[T], String) {
    let n = n.max(1);
    let count = list.len().div_ceil(n).max(1);
    let p = i % count;
    (
        &list[p * n..((p + 1) * n).min(list.len())],
        if count > 1 {
            format!("  {}/{count}", p + 1)
        } else {
            String::new()
        },
    )
}
fn peak(data: &[Pair]) -> Option<f64> {
    data.iter().flatten().map(|(a, b)| a + b).reduce(f64::max)
}

impl Scene {
    fn cpu(&mut self, r: Area, s: &Sample, m: &Model, c: &[u32; 6]) {
        let Area { x, y, w, h } = r;
        let data: Vec<_> = m.points.iter().map(|p| p.cpu).collect();
        let scale = [0.1, 0.25, 0.5, 1.]
            .into_iter()
            .find(|v| *v >= peak(&data).unwrap_or(0.))
            .unwrap_or(1.);
        let span =
            s.at.saturating_duration_since(m.points.front().map_or(s.at, |p| p.at))
                .as_secs_f64()
                .round() as u64;
        let period = if span >= 120 {
            format!("{}m {:02}s", span / 60, span % 60)
        } else {
            format!("{span}s")
        };
        let axis = format!("scale {:.0}%", scale * 100.);
        let hw = format!(
            "{} threads{}",
            s.threads,
            s.temp.map(|t| format!("   {t:.0} C")).unwrap_or_default()
        );
        let load = s
            .load
            .iter()
            .map(|v| format!("{v:.2}"))
            .collect::<Vec<_>>()
            .join("  ");
        let remote = s.source == "API";
        let split = s.split();
        let big = h >= 10 && w >= 59 && s.cpu.is_some();
        let off = if big { 21 } else { 0 };
        if big {
            self.art.push(Art::Number(
                Area { x, y, w: 20, h: 3 },
                pct(s.cpu.map(|v| v.min(1.))),
            ));
            self.put(x + off, y, "CPU", FG);
            self.put(x + off + 6, y, hw, MUTED);
            self.right(r.end(), y, period, MUTED);
            self.right(r.end(), y + 2, &axis, MUTED);
        } else {
            self.tag(x, y, "CPU", pct(s.cpu), c[0]);
            self.right(r.end(), y, hw, MUTED);
            self.right(
                r.end(),
                y + 1,
                if w >= 47 {
                    format!("{axis}   {period}")
                } else {
                    period
                },
                MUTED,
            );
        }
        self.tag(
            x + off,
            y + 1,
            if remote { "BUSY" } else { "USER" },
            pct(split.map(|v| v.0)),
            c[0],
        );
        self.tag(
            x + off + 14,
            y + 1,
            if remote { "WAIT" } else { "SYS" },
            pct(if remote { s.wait } else { s.sys }),
            c[1],
        );
        if !remote && big {
            self.tag(x + off + 27, y + 1, "WAIT", pct(s.wait), MUTED);
        }
        let lines = if h >= 8 {
            self.put(
                x + off,
                y + 2,
                clip(
                    &format!("LOAD   {load}"),
                    w - off - if big { 11 } else { 0 },
                ),
                MUTED,
            );
            3
        } else {
            2
        };
        self.art.push(Art::Plot(Chart {
            prior: None,
            scroll: (0., 0.),
            flip: false,
            rect: Area {
                x,
                y: y + lines,
                w,
                h: h - lines,
            },
            series: data,
            scale,
            colors: [c[0], c[1]],
            bars: false,
        }));
    }
    fn memory(&mut self, r: Area, s: &Sample, c: &[u32; 6]) {
        let Area { x, y, w, h } = r;
        let v = s.ram.and_then(ratio);
        let swap = s.swap.and_then(ratio);
        let ink = if v.unwrap_or(0.) >= 0.9 { AMBER } else { c[1] };
        self.put(x, y, "MEMORY", FG);
        self.right(r.end(), y, pair(s.ram), MUTED);
        let ring = ((h - 2).min((w - 22) / 2).min(15) - 1) | 1;
        let sv = if matches!(s.swap, Some((_, 0.))) {
            "off".into()
        } else {
            pct(swap)
        };
        if ring >= 7
            && let (Some(usage), Some((u, t))) = (v, s.ram)
        {
            self.art.push(Art::Ring(
                Area {
                    x,
                    y: y + 1 + (h - 1 - ring) / 2,
                    w: 2 * ring,
                    h: ring,
                },
                usage,
                ink,
            ));
            let xx = x + ring * 2 + 3;
            let yy = y + 1 + (h - 8) / 2;
            for (j, (name, val, col)) in [
                ("Used", size(u, false), ink),
                ("Left", size((t - u).max(0.), false), FG),
                ("Swap", sv, c[2]),
            ]
            .into_iter()
            .enumerate()
            {
                self.put(xx, yy + j * 2, name, MUTED);
                self.right(r.end(), yy + j * 2, val, col);
            }
            self.bar(xx, yy + 5, r.end() - xx, swap, c[2]);
            if h >= 10 {
                self.right(r.end(), yy + 6, pair(s.swap), MUTED)
            }
        } else {
            let yy = y + if h >= 8 { 2 } else { 1 };
            let yy2 = yy + (h - 1) / 2;
            self.tag(x, yy, "RAM", pct(v), ink);
            self.bar(x, yy + 1, w, v, ink);
            self.tag(x, yy2, "SWAP", sv, c[2]);
            self.bar(x, yy2 + 1, w, swap, c[2]);
            if w >= 34 {
                self.right(r.end(), yy2, pair(s.swap), MUTED)
            }
        }
    }
    fn io(&mut self, r: Area, s: &Sample, m: &Model, colors: [u32; 2], disk: bool) {
        let Area { x, y, w, h } = r;
        let (name, dev, labels, values) = if disk {
            ("DISK I/O", &s.drive, ["R", "W"], s.disk)
        } else {
            ("NETWORK", &s.nic, ["RX", "TX"], s.net)
        };
        self.put(x, y, name, FG);
        let data: Vec<_> = m
            .points
            .iter()
            .map(|p| if disk { p.disk } else { p.net })
            .collect();
        let max = peak(&data);
        let tag = max
            .map(|v| format!("peak {}   {dev}", size(v, true)))
            .unwrap_or_default();
        self.right(
            r.end(),
            y,
            if !tag.is_empty() && tag.len() + 12 <= w {
                tag
            } else {
                clip(dev, w - 12)
            },
            MUTED,
        );
        for i in 0..2 {
            let mut value = values
                .map(|p| size(if i == 0 { p.0 } else { p.1 }, true))
                .unwrap_or_else(|| "--".into());
            if value.len() + labels[i].len() + 2 > w / 2 {
                value = value.replace(' ', "").replace("iB/s", "/s");
            }
            self.tag(x + i * (w / 2), y + 1, labels[i], value, colors[i]);
        }
        if let Some(max) = max {
            self.art.push(Art::Plot(Chart {
                prior: None,
                scroll: (0., 0.),
                flip: false,
                rect: Area {
                    x,
                    y: y + 2,
                    w,
                    h: h - 2,
                },
                series: data,
                scale: (max * 1.06).max(1.),
                colors,
                bars: disk,
            }));
        } else {
            let note = if dev == "N/A" {
                "No matching device"
            } else if s.source == "API" && !s.inv.guests.iter().any(Guest::running) {
                "No running guests visible"
            } else {
                "Waiting for counters"
            };
            self.put(x, y + 2 + (h - 2) / 2, note, FAINT);
        }
    }
    fn guests(&mut self, r: Area, s: &Sample, v: &View, c: &[u32; 6]) {
        let Area { x, y, w, h } = r;
        if (v.cores || s.inv.guests.is_empty()) && !s.cores.is_empty() {
            let cols = (w / 13).max(2);
            let step = w / cols;
            let (cores, page) = pages(&s.cores, v.page, (h - 1) * cols);
            self.put(x, y, format!("CPU THREADS{page}"), FG);
            for (i, (name, val)) in cores.iter().enumerate() {
                let xx = x + i % cols * step;
                let yy = y + 1 + i / cols;
                self.put(xx, yy, format!("{name:>3}"), MUTED);
                self.bar(xx + 4, yy, step - 5, *val, c[0]);
            }
            return;
        }
        let mut guests: Vec<_> = s.inv.guests.iter().collect();
        let by = |g: &Guest| if v.mem_sort { g.mem } else { g.cpu }.unwrap_or(0.);
        guests.sort_by(|a, b| {
            b.running()
                .cmp(&a.running())
                .then_with(|| by(b).total_cmp(&by(a)))
                .then_with(|| a.id.cmp(&b.id))
        });
        let n = guests.len();
        let running = guests.iter().filter(|g| g.running()).count();
        let vm = guests.iter().filter(|g| g.kind == "VM").count();
        let (items, page) = pages(&guests, v.page, h - 2);
        self.put(x, y, format!("GUESTS{page}"), FG);
        let brief = format!("{running}/{n} running");
        self.right(
            r.end(),
            y,
            if w >= 54 && n > 0 {
                format!("{vm} VM   {} LXC    {brief}", n - vm)
            } else {
                brief
            },
            MUTED,
        );
        if n == 0 {
            self.put(x, y + 2, "No guests visible on this node", MUTED);
            return;
        }
        let wide = w >= 58;
        let cpu = r.end() - if wide { 23 } else { 11 };
        let mem = r.end() - if wide { 9 } else { 0 };
        let bar = if w >= 64 { (w - 58).min(14) } else { 0 };
        let name = x + if w >= 47 { 14 } else { 8 };
        self.put(
            x,
            y + 1,
            if w >= 47 { "  ID     TYPE" } else { "  ID" },
            FAINT,
        );
        self.put(name, y + 1, "NAME", FAINT);
        self.right(cpu, y + 1, if v.mem_sort { "CPU" } else { "CPU v" }, MUTED);
        self.right(mem, y + 1, if v.mem_sort { "RAM v" } else { "RAM" }, MUTED);
        if wide {
            self.right(r.end(), y + 1, "STATE", FAINT)
        }
        for (i, g) in items.iter().enumerate() {
            let yy = y + 2 + i;
            let on = g.running();
            let ink = if on {
                MINT
            } else if g.status == "stopped" {
                FAINT
            } else {
                AMBER
            };
            self.art.push(Art::Dot(
                Area {
                    x,
                    y: yy,
                    w: 1,
                    h: 1,
                },
                ink,
            ));
            self.put(
                x + 2,
                yy,
                clip(&g.id.to_string(), if w >= 47 { 6 } else { 5 }),
                MUTED,
            );
            if w >= 47 {
                self.put(x + 9, yy, g.kind, if g.kind == "VM" { c[0] } else { c[1] })
            }
            self.put(
                name,
                yy,
                clip(&g.name, cpu - name - 8 - bar),
                if on { FG } else { FAINT },
            );
            if on && bar > 0 {
                self.bar(cpu - 7 - bar, yy, bar, g.cpu, c[0]);
            }
            self.right(cpu, yy, if on { pct(g.cpu) } else { "--".into() }, FG);
            self.right(
                mem,
                yy,
                if on {
                    g.mem.map(|v| size(v, false)).unwrap_or_else(|| "--".into())
                } else {
                    "--".into()
                },
                FG,
            );
            if wide {
                self.right(r.end(), yy, clip(&g.status, 7), ink)
            }
        }
    }
    fn storage(&mut self, r: Area, s: &Sample, v: &View, c: &[u32; 6]) {
        let Area { x, y, w, h } = r;
        let step = if h >= 7 { 2 } else { 1 };
        let (items, page) = pages(&s.inv.pools, v.page, (h - 1) / step);
        let details = step == 2 && w >= 38;
        self.put(x, y, format!("STORAGE{page}"), FG);
        self.right(
            r.end(),
            y,
            if details { "USED / TOTAL" } else { "USED" },
            MUTED,
        );
        for (i, pool) in items.iter().enumerate() {
            let yy = y + 1 + i * step;
            let ink = c[[1, 0, 2, 4][i % 4]];
            let value = pool.ratio();
            self.put(
                x,
                yy,
                clip(&pool.name, if details { w - 28 } else { w / 3 }),
                FG,
            );
            if step == 2 {
                if details && value.is_some() {
                    self.right(r.end() - 7, yy, pair(pool.bytes), MUTED)
                }
                self.bar(x, yy + 1, w, value, ink);
            } else {
                self.bar(x + w / 3 + 1, yy, w - w / 3 - 12, value, ink)
            }
            let text = if pool.status != "available" {
                clip(&pool.status, 10)
            } else {
                value
                    .map(|x| format!("{:.0}%", x * 100.))
                    .unwrap_or_else(|| "--".into())
            };
            self.right(
                r.end(),
                yy,
                text,
                if value.unwrap_or(1.) >= 0.85 {
                    AMBER
                } else {
                    ink
                },
            );
        }
    }
}

pub fn build(w: usize, h: usize, m: &Model, v: &View, backend: &str) -> Scene {
    let mut ui = Scene {
        timer_slot: None,
        player_slot: None,
        glow: (v.motion >= 2 && !v.help).then_some(1.6),
        prism: v.motion == PRISM && !v.help,
        buf: Buffer::empty(Rect::new(0, 0, w as u16, h as u16)),
        art: vec![],
        mode: v.mode,
    };
    ui.buf
        .set_style(ui.buf.area, Style::default().bg(color(BG)).fg(color(FG)));
    if w < 72 || h < 20 {
        ui.put(
            0,
            0,
            format!("HALFTONE {VERSION}  /  resize to 72 x 20 or larger  /  q quit"),
            AMBER,
        );
        return ui;
    }
    let Some(s) = m.current.as_ref() else {
        ui.put(
            1,
            1,
            if m.error.is_empty() {
                format!("HALFTONE {VERSION}  /  Connecting...   q quit")
            } else {
                format!("HALFTONE {VERSION}  /  {}  /  retrying   q quit", m.error)
            },
            AMBER,
        );
        return ui;
    };
    let c = &THEMES[v.theme];
    let roomy = usize::from(h >= 36 && w >= 100);
    let top = roomy;
    let x = if w >= 126 {
        3
    } else if w >= 96 {
        2
    } else {
        1
    };
    let end = w - x;
    let gap = if w >= 114 {
        5
    } else if w >= 85 {
        3
    } else {
        2
    };
    let left = ((w - 2 * x - gap) * 58 + 50) / 100;
    let rx = x + left + gap;
    let right = end - rx;
    ui.art.push(Art::Logo(
        Area {
            x,
            y: top,
            w: 3,
            h: 1,
        },
        c[0],
    ));
    ui.put(x + 4, top, "HALFTONE", FG);
    ui.put(x + 13, top, VERSION, MUTED);
    let node_x = x + 18 + VERSION.len();
    ui.put(node_x - 3, top, "/", FAINT);
    let uptime = format!(
        "UP {}d {:02}h {:02}m",
        s.uptime / 86400,
        s.uptime / 3600 % 24,
        s.uptime / 60 % 60
    );
    let node_space = (end - 22).saturating_sub(uptime.len() + node_x + 2);
    let node = clip(&s.node, node_space.min(26));
    ui.put(node_x, top, &node, c[0]);
    if w >= 108 && node.len() + 12 <= node_space {
        ui.put(
            node_x + node.len() + 2,
            top,
            if s.source == "LINUX" {
                "LINUX"
            } else {
                "PROXMOX VE"
            },
            MUTED,
        );
    }
    let clock: DateTime<Local> = s.wall.into();
    ui.right(end, top, clock.format("%H:%M:%S").to_string(), FG);
    let (status, ink) = if !m.error.is_empty() {
        ("STALE", RED)
    } else if v.paused {
        ("PAUSED", AMBER)
    } else if s.source == "DEMO" {
        ("DEMO", AMBER)
    } else {
        (s.source, MINT)
    };
    ui.right(end - 11, top, status, ink);
    ui.art.push(Art::Dot(
        Area {
            x: end - 13 - status.len(),
            y: top,
            w: 1,
            h: 1,
        },
        ink,
    ));
    ui.right(end - 22, top, uptime, MUTED);
    ui.rule(x, top + 1, end - x);
    let y = top + 2 + roomy;
    let footer = h - 2 - roomy;
    let pad = usize::from(h >= 39);
    let full = Area {
        x,
        y,
        w: end - x,
        h: footer - y,
    };
    if v.help {
        ui.guide(full, v, c);
    } else if v.player {
        ui.loop_panel(full, m, s, v, c);
    } else if v.screen == 1 {
        ui.compute(full, m, s, v, c);
    } else if v.screen == 2 {
        ui.flow(full, m, s, c);
    } else if v.screen == 3 {
        ui.inventory(full, m, s, v, c);
    } else if v.screen == GPU && !s.gpus.is_empty() {
        ui.graphics(full, m, s, v, c);
    } else {
        let body = footer - y - 2 - 4 * pad;
        let hi = (body * 39 + 50) / 100;
        let mid = (body * 30 + 50) / 100;
        let bottom = body - hi - mid;
        let panels = |y, h| {
            [
                Area { x, y, w: left, h },
                Area {
                    x: rx,
                    y,
                    w: right,
                    h,
                },
            ]
        };
        let [a, b] = panels(y, hi);
        ui.cpu(a, s, m, c);
        ui.memory(b, s, c);
        let cut = y + hi + pad;
        ui.rule(x, cut, left);
        ui.rule(rx, cut, right);
        let [a, b] = panels(cut + 1 + pad, mid);
        ui.io(a, s, m, [c[2], c[3]], false);
        ui.io(b, s, m, [c[4], c[5]], true);
        let cut = a.y + mid + pad;
        ui.rule(x, cut, left);
        ui.rule(rx, cut, right);
        let [a, b] = panels(cut + 1 + pad, bottom);
        ui.guests(a, s, v, c);
        ui.storage(b, s, v, c);
    }
    ui.rule(x, footer, end - x);
    // Reserve the right edge before laying out the other hints or a warning.
    let end = if v.rotate {
        let held = v.help || v.paused || !m.error.is_empty();
        let next = if w >= 112 {
            let (screen, page) = v.next_stop();
            if screen == GPU && v.gpu_count > 1 {
                format!(" > gpu {}/{}", page + 1, v.gpu_count)
            } else {
                format!(" > {}", VIEWS[screen])
            }
        } else {
            String::new()
        };
        let start = end - next.len() - 12;
        ui.put(start, footer + 1, "r", FG);
        ui.put(
            start + 2,
            footer + 1,
            if held { "hold" } else { "auto" },
            if held { AMBER } else { c[0] },
        );
        ui.timer_slot = Some((start + 7, footer + 1));
        ui.put(start + 12, footer + 1, next, c[0]);
        start - 3
    } else {
        end
    };
    let warn = if v.missing {
        "Need one valid .loops file or --loops PATH"
    } else if !m.error.is_empty() {
        &m.error
    } else {
        &s.inv.warning
    };
    if !warn.is_empty() && !v.help {
        ui.put(x, footer + 1, clip(warn, end - x - 8), AMBER);
        ui.right(end, footer + 1, "q quit", MUTED);
    } else {
        if v.player && !v.help {
            let mut pos = x;
            for (key, label) in [
                (v.keys(), VIEWS[v.panel]),
                ("n", if v.panel == GPU { "GPU" } else { "next" }),
                ("g", v.guest_action()),
                ("Up/Dn", "panel"),
                ("<>", "clip"),
                ("e", "back"),
                ("r", "rotate"),
                ("x", if v.motion == PRISM { "PRISM" } else { "prism" }),
                ("space", if v.paused { "play" } else { "pause" }),
                ("t", "theme"),
                ("a", MOTIONS[v.motion]),
                ("q", "quit"),
            ] {
                if key == "r" && v.rotate
                    || key == "g" && !v.can_toggle_guest()
                    || key == "n"
                        && !(matches!(v.panel, 1 | 3) || v.panel == GPU && s.gpus.len() > 1)
                    || key == "a" && v.motion == PRISM
                {
                    continue;
                }
                let len = key.len() + label.len() + 1;
                if pos + len > end {
                    break;
                }
                ui.put(pos, footer + 1, key, FG);
                ui.put(
                    pos + key.len() + 1,
                    footer + 1,
                    label,
                    if key == v.keys() || key == "x" && v.motion == PRISM {
                        c[0]
                    } else {
                        MUTED
                    },
                );
                pos += len + 2;
            }
            if pos + THEME_NAMES[v.theme].len() <= end {
                ui.right(end, footer + 1, THEME_NAMES[v.theme], c[0]);
            }
            return ui;
        }
        let mut tag = THEME_NAMES[v.theme].to_string();
        if w >= 95 {
            tag.push_str(" / ");
            tag.push_str(if matches!(backend, "block" | "ascii") {
                backend
            } else {
                MODES[v.mode]
            });
        }
        if v.rotate && w < 87 {
            tag.clear()
        }
        let mut pos = x;
        for (key, label) in [
            (v.keys(), if v.help { "back" } else { VIEWS[v.screen] }),
            ("n", if v.screen == GPU { "GPU" } else { "next" }),
            ("g", v.guest_action()),
            ("a", MOTIONS[v.motion]),
            ("t", "theme"),
            ("?", "keys"),
            ("q", "quit"),
            ("r", "rotate"),
            ("space", if v.paused { "resume" } else { "pause" }),
            ("x", "prism"),
            ("d", "dither"),
            ("s", "sort"),
            ("c", if v.cores { "guests" } else { "cores" }),
        ] {
            if key == "r" && v.rotate
                || key == "g" && !v.can_toggle_guest()
                || key == "c" && (s.inv.guests.is_empty() || s.cores.is_empty())
                || matches!(key, "s" | "c") && !matches!(v.screen, 0 | 3)
                || key == "n" && (v.screen == 2 || v.screen == GPU && s.gpus.len() < 2)
                || key == "d" && matches!(backend, "block" | "ascii")
            {
                continue;
            }
            if pos + key.len() + label.len() + 2 > end - tag.len() {
                break;
            }
            ui.put(pos, footer + 1, key, FG);
            ui.put(
                pos + key.len() + 1,
                footer + 1,
                label,
                if key == "a" || key == v.keys() {
                    c[0]
                } else {
                    MUTED
                },
            );
            pos += key.len() + label.len() + if w < 95 { 3 } else { 4 };
        }
        ui.right(end, footer + 1, tag, MUTED);
    }
    ui
}
#[path = "graphics.rs"]
mod graphics;
#[path = "panels.rs"]
mod panels;

impl Heat {
    pub fn width(&self) -> f64 {
        (self.rows[0].len() as f64 - self.offset).clamp(12., HISTORY as f64)
    }
    pub fn ink(&self, level: u8) -> u32 {
        let t = level as f64 / 100.;
        let [a, b, c] = self.colors;
        if t < 0.32 {
            mix(0x1b2330, a, (t / 0.32).sqrt() * 0.85)
        } else if t < 0.65 {
            mix(mix(BG, a, 0.85), b, (t - 0.32) / 0.33)
        } else {
            mix(b, c, (t - 0.65) / 0.35)
        }
    }
}
