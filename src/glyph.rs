use crate::{motion::Prism, ui::*};
use ratatui::{buffer::Buffer, style::Color};

fn dot(buf: &mut Buffer, x: usize, y: usize, ch: char, fg: u32, bg: u32) {
    if let Some(cell) = buf.cell_mut((x as u16, y as u16)) {
        cell.set_char(ch).set_fg(color(fg)).set_bg(color(bg));
    }
}
const BITS: [[u8; 2]; 4] = [[1, 8], [2, 16], [4, 32], [64, 128]];
fn braille(b: u8) -> char {
    char::from_u32(0x2800 + b as u32).unwrap()
}
fn graph(
    buf: &mut Buffer,
    p: &Chart,
    mode: usize,
    glyph: &str,
    glow: Option<f64>,
    prism: Option<Prism>,
) {
    let Area { x, y, w, h } = p.rect;
    let [a, b] = p.colors;
    let stride = if w >= 43 { 3 } else { 2 };
    let levels = |i: usize| {
        let d = if p.bars {
            p.point(i / (stride * 2), w.div_ceil(stride))
        } else {
            p.point(i, w * 2)
        };
        let px = |v: f64| {
            if v > 0. {
                ((v / p.scale).min(1.) * h as f64 * 4.).round().max(1.) as usize
            } else {
                0
            }
        };
        d.map(|(r, t)| (px(r), px(r + t))).unwrap_or_default()
    };
    for i in 0..w {
        if p.bars && i % stride == stride - 1 {
            continue;
        }
        let light = crate::motion::beam(glow, i as f64 / w as f64, y);
        let [a, b] = prism.map_or([a, b], |p| p.pair(i as f64 / w as f64, y));
        let (a, b) = (mix(a, FG, light * 0.72), mix(b, FG, light * 0.72));
        let pair = [levels(2 * i), levels(2 * i + 1)];
        for j in 0..h {
            let yy = if p.flip { y + j } else { y + h - j - 1 };
            let xx = x + i;
            if j * 4 >= pair[0].1.max(pair[1].1) {
                if !p.bars && j > 0 && j % (h / 3).max(2) == 0 && i % 3 == 0 {
                    dot(
                        buf,
                        xx,
                        yy,
                        if glyph == "ascii" { '.' } else { '·' },
                        RULE,
                        BG,
                    );
                }
                continue;
            }
            if glyph != "braille" {
                let (low, top) = pair[1];
                if top <= j * 4 {
                    continue;
                }
                let second = low < j * 4 + 2 && top > low;
                let idx = (3.9 - 3.8 * j as f64 * 4. / low.max(1) as f64).clamp(0., 3.) as usize;
                let ch = if glyph == "ascii" {
                    if second {
                        '/'
                    } else {
                        ['.', '+', '#', '@'][idx]
                    }
                } else if second {
                    '▒'
                } else if top <= j * 4 + 2 {
                    if p.flip { '▀' } else { '▄' }
                } else {
                    ['░', '▒', '▓', '█'][idx]
                };
                dot(buf, xx, yy, ch, if second { b } else { a }, BG);
                continue;
            }
            let (mut base, mut mask, mut upper) = (0, 0u8, 0u8);
            for (dx, (low, top)) in pair.into_iter().enumerate() {
                let px = i * 2 + dx;
                for dy in 0..4 {
                    let py = j * 4 + dy;
                    let bit = BITS[if p.flip { dy } else { 3 - dy }][dx];
                    if py < low {
                        base += 1;
                        let on = match mode {
                            1 => (px + py) % 2 == 0,
                            2 => (px + 4 - py % 4) % 4 < 2,
                            _ => {
                                (BAYER[py % 4][px % 4] as f64)
                                    < 1. + 15. * (1. - py as f64 / low as f64).powf(1.45)
                            }
                        };
                        if on || py + 1 == low {
                            mask |= bit;
                        }
                    } else if py < top && ((px + 4 - py % 4) % 4 < 2 || py + 1 == top) {
                        upper |= bit;
                    }
                }
            }
            let (bits, fg, bg) = if upper != 0 && base <= 4 {
                (upper, b, mix(BG, a, 0.05 * base as f64))
            } else if base == 8 && mode == 0 {
                (!mask, mix(BG, a, 0.1), a)
            } else if base > 0 {
                (mask | upper, mix(a, FG, 0.19), mix(BG, a, 0.12))
            } else {
                (upper, b, BG)
            };
            dot(
                buf,
                xx,
                yy,
                if bits != 0 { braille(bits) } else { ' ' },
                fg,
                bg,
            )
        }
    }
}
pub fn digit(c: char) -> [usize; 6] {
    match c {
        '0' => [7, 5, 5, 5, 7, 0],
        '1' => [2, 6, 2, 2, 7, 0],
        '2' => [7, 1, 7, 4, 7, 0],
        '3' => [7, 1, 7, 1, 7, 0],
        '4' => [5, 5, 7, 1, 1, 0],
        '5' => [7, 4, 7, 1, 7, 0],
        '6' => [7, 4, 7, 5, 7, 0],
        '7' => [7, 1, 2, 2, 2, 0],
        '8' => [7, 5, 7, 5, 7, 0],
        '9' => [7, 5, 7, 1, 7, 0],
        '.' => [0, 0, 0, 0, 1, 0],
        '%' => [5, 1, 2, 4, 5, 0],
        _ => [0; 6],
    }
}
fn convert(c: Color, depth: &str) -> Color {
    if depth == "plain" {
        return Color::Reset;
    }
    let Color::Rgb(r, g, b) = c else { return c };
    let hi = r.max(g).max(b);
    if depth == "256" {
        let cube = |x: u8| {
            if x < 48 {
                0
            } else {
                ((x as u16 + 5) / 40).clamp(1, 5) as u8
            }
        };
        if hi - r.min(g).min(b) < 26 {
            return Color::Indexed(232 + ((r as u16 + g as u16 + b as u16) / 30).min(23) as u8);
        }
        return Color::Indexed(16 + 36 * cube(r) + 6 * cube(g) + cube(b));
    }
    if depth != "16" {
        return c;
    }
    if hi < 42 {
        Color::Black
    } else if hi - r.min(g).min(b) < 45 {
        if hi >= 202 {
            Color::White
        } else if hi >= 124 {
            Color::Gray
        } else {
            Color::DarkGray
        }
    } else if g == hi {
        Color::LightGreen
    } else if r == hi {
        if g > b {
            Color::LightYellow
        } else {
            Color::LightRed
        }
    } else if r > g {
        Color::LightMagenta
    } else if g > 165 {
        Color::LightCyan
    } else {
        Color::LightBlue
    }
}

pub fn render(scene: Scene, glyph: &str, depth: &str) -> Buffer {
    let prism = scene.spectrum().map(Prism::terminal);
    let mut buf = scene.buf;
    let ascii = glyph == "ascii";
    for art in scene.art {
        match art {
            Art::Sprite(r, s) => sprite(&mut buf, r, &s, glyph, prism),
            Art::Plot(p) => graph(&mut buf, &p, scene.mode, glyph, scene.glow, prism),
            Art::Heat(p) => {
                let Area { x, y, w, h } = p.rect;
                let width = p.width();
                let stride = h / p.rows.len();
                for (k, row) in p.rows.iter().enumerate() {
                    for i in 0..w {
                        let end = row.len() as f64 - p.offset;
                        let j = end - width * (w - i - 1) as f64 / w as f64;
                        if j <= 0. {
                            continue;
                        }
                        let start = (j - width / w as f64).floor().max(0.) as usize;
                        let Some(v) = row[start..j.ceil() as usize]
                            .iter()
                            .flatten()
                            .copied()
                            .max()
                        else {
                            continue;
                        };
                        let ink = mix(
                            prism.map_or_else(
                                || p.ink(v),
                                |pr| {
                                    pr.heat(i as f64 / w as f64, k as f64 / p.rows.len() as f64, v)
                                },
                            ),
                            FG,
                            crate::motion::beam(scene.glow, i as f64 / w as f64, y) * 0.42,
                        );
                        let ch = if ascii {
                            ['.', ':', '+', '*', '#', '@']
                        } else {
                            ['░', '░', '▒', '▓', '█', '█']
                        }[(v as usize / 17).min(5)];
                        for dy in 0..stride {
                            dot(
                                &mut buf,
                                x + i,
                                y + k * stride + dy,
                                ch,
                                ink,
                                mix(BG, ink, 0.3),
                            )
                        }
                    }
                }
            }
            Art::Rule(r) => {
                for i in 0..r.w {
                    dot(
                        &mut buf,
                        r.x + i,
                        r.y,
                        if ascii { '-' } else { '─' },
                        RULE,
                        BG,
                    )
                }
            }
            Art::Logo(r, c) => {
                for i in 0..3 {
                    dot(
                        &mut buf,
                        r.x + i,
                        r.y,
                        if ascii { '/' } else { ['░', '▒', '▓'][i] },
                        c,
                        BG,
                    )
                }
            }
            Art::Dot(r, c) => dot(
                &mut buf,
                r.x,
                r.y,
                if glyph == "braille" { '●' } else { '*' },
                c,
                BG,
            ),
            Art::Bar(r, v, c) => {
                let n = (v.unwrap_or(0.) * r.w as f64).round() as usize;
                for i in 0..r.w {
                    let on = i < n;
                    let c = prism
                        .filter(|_| !matches!(c, RED | AMBER))
                        .map_or(c, |p| p.hue(i as f64 / r.w as f64 + r.y as f64 * 0.08));
                    let ch = match (glyph, on) {
                        ("ascii", true) => '#',
                        ("ascii", false) => '-',
                        ("braille", true) => '━',
                        ("braille", false) => '▪',
                        (_, true) => '█',
                        (_, false) => '░',
                    };
                    dot(
                        &mut buf,
                        r.x + i,
                        r.y,
                        ch,
                        if on { c } else { 0x404758 },
                        BG,
                    );
                }
            }
            Art::Number(r, text) => {
                let mut x = r.x;
                for c in text.chars() {
                    let bits = digit(c);
                    let width = if c == '.' { 1 } else { 3 };
                    for row in 0..3 {
                        for col in 0..width {
                            let bit = 1 << (width - col - 1);
                            let idx = usize::from(bits[row * 2] & bit != 0)
                                + 2 * usize::from(bits[row * 2 + 1] & bit != 0);
                            let ch = if ascii {
                                [' ', '^', '_', '#'][idx]
                            } else {
                                [' ', '▀', '▄', '█'][idx]
                            };
                            dot(
                                &mut buf,
                                x + col,
                                r.y + row,
                                ch,
                                if c == '%' { MUTED } else { FG },
                                BG,
                            );
                        }
                    }
                    x += width + 1;
                }
            }
            Art::Ring(r, v, c) => {
                let rad = r.h as f64 * 2.;
                for j in 0..r.h {
                    for i in 0..r.w {
                        let (mut lit, mut dim) = (0u8, 0u8);
                        for dy in 0..4 {
                            for dx in 0..2 {
                                let xx = (i * 2 + dx) as f64 + 0.5 - rad;
                                let yy = (j * 4 + dy) as f64 + 0.5 - rad;
                                let d = xx.hypot(yy) / (rad - 0.5);
                                if !(0.58..=1.).contains(&d) {
                                    continue;
                                }
                                let angle = (xx.atan2(-yy) / std::f64::consts::TAU).rem_euclid(1.);
                                if angle < v {
                                    if !(0.64..=0.92).contains(&d)
                                        || (BAYER[dy][(i * 2 + dx) % 4] as f64) < 6. + 9. * angle
                                    {
                                        lit |= BITS[dy][dx]
                                    }
                                } else if (dx + dy) % 2 == 0 || d > 0.94 {
                                    dim |= BITS[dy][dx]
                                }
                            }
                        }
                        if lit | dim == 0 {
                            continue;
                        }
                        let on = lit != 0;
                        let c = prism.filter(|_| !matches!(c, RED | AMBER)).map_or(c, |p| {
                            let angle = ((i as f64 * 2. + 1. - rad)
                                .atan2(rad - j as f64 * 4. - 2.)
                                / std::f64::consts::TAU)
                                .rem_euclid(1.);
                            p.hue(angle * 1.8)
                        });
                        let ch = match glyph {
                            "ascii" => {
                                if on {
                                    '#'
                                } else {
                                    '.'
                                }
                            }
                            "block" => {
                                if on {
                                    '▓'
                                } else {
                                    '░'
                                }
                            }
                            _ => braille(if on { lit } else { dim }),
                        };
                        dot(
                            &mut buf,
                            r.x + i,
                            r.y + j,
                            ch,
                            if on { c } else { 0x4b5369 },
                            BG,
                        );
                    }
                }
                let val = format!("{:.0}%", 100. * v);
                for (i, ch) in val.chars().enumerate() {
                    dot(
                        &mut buf,
                        r.x + r.h - val.len() / 2 + i,
                        r.y + r.h / 2,
                        ch,
                        FG,
                        BG,
                    )
                }
            }
        }
    }
    for cell in &mut buf.content {
        cell.fg = convert(cell.fg, depth);
        cell.bg = convert(cell.bg, depth);
    }
    buf
}

fn sprite(buf: &mut Buffer, r: Area, s: &crate::loops::Sprite, glyph: &str, prism: Option<Prism>) {
    use crate::loops::SIDE;
    let h = r.h.min(r.w / 2);
    let w = 2 * h;
    let x = r.x + (r.w - w) / 2;
    let y = r.y + r.h - h;
    let palette = s.palette();
    for j in 0..h {
        for i in 0..w {
            let mut bits = 0u8;
            let mut sum = 0;
            let mut used = 0;
            for (dy, line) in BITS.iter().enumerate() {
                for (dx, bit) in line.iter().enumerate() {
                    let xx = i * 2 + dx;
                    let yy = j * 4 + dy;
                    let value =
                        s.at((2 * xx + 1) * SIDE / (4 * w), (2 * yy + 1) * SIDE / (8 * h)) as usize;
                    if value == 0 {
                        continue;
                    }
                    sum += value;
                    used += 1;
                    if value > 2 * BAYER[yy % 4][xx % 4] + 1 {
                        bits |= bit
                    }
                }
            }
            if used == 0 {
                continue;
            }
            let level = (sum / used).min(34);
            let fg = palette[level.max(7)][12];
            let fg = prism.map_or(fg, |p| {
                p.sprite(fg, i as f64 / w as f64, j as f64 / h as f64)
            });
            let bg = mix(BG, fg, used as f64 * 0.024);
            let k = (sum / 32).min(7);
            let ch = match glyph {
                "braille" => braille(bits),
                "ascii" => [' ', '.', ':', '+', '*', '#', '%', '@'][k],
                _ => [' ', '░', '░', '▒', '▒', '▓', '▓', '█'][k],
            };
            dot(buf, x + i, y + j, ch, fg, bg)
        }
    }
}
