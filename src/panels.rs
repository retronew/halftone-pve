//! Detail pages drawn from the same bounded history as the overview.
use super::*;
type Metric = fn(&Point) -> Option<f64>;

impl Scene {
    pub(super) fn loop_panel(&mut self, r: Area, m: &Model, s: &Sample, c: &[u32; 6]) {
        let Area { x, y, w, h } = r;
        let image = if w < 85 || h < 19 {
            r
        } else {
            let gap = if w >= 116 { 5 } else { 3 };
            let rw = (2 * h).min(w * 54 / 100).max(w * 42 / 100);
            let left = w - rw - gap;
            let body = h - 2;
            let first = body * 38 / 100;
            let second = body * 34 / 100;
            let third = body - first - second;
            self.cpu(
                Area {
                    x,
                    y,
                    w: left,
                    h: first,
                },
                s,
                m,
                c,
            );
            self.rule(x, y + first, left);
            self.memory(
                Area {
                    x,
                    y: y + first + 1,
                    w: left,
                    h: second,
                },
                s,
                c,
            );
            self.rule(x, y + first + second + 1, left);
            self.io(
                Area {
                    x,
                    y: y + h - third,
                    w: left,
                    h: third,
                },
                s,
                m,
                [c[2], c[3]],
                false,
            );
            Area {
                x: x + left + gap,
                y,
                w: rw,
                h,
            }
        };
        self.player_slot = Some(image);
    }

    pub fn with_player(mut self, player: Option<&crate::loops::Player>, v: &View) -> Self {
        if let (Some(p), Some(Area { x, y, w, h })) = (player, self.player_slot) {
            let colors = THEMES[v.theme];
            let sprite = p.sprite([colors[0], colors[1]]);
            self.put(x, y, "LOOP", FG);
            self.put(
                x + 6,
                y,
                format!("{:02} / {:02}", sprite.clip + 1, sprite.count),
                colors[0],
            );
            let step = if w >= 2 * sprite.count + 17 + p.title.len() {
                2
            } else {
                1
            };
            let start = x + w - step * sprite.count;
            let room = start.saturating_sub(x + 17);
            if room >= 6 {
                self.put(x + 16, y, clip(&p.title, room), MUTED);
            }
            for i in 0..sprite.count {
                self.art.push(Art::Dot(
                    Area {
                        x: start + i * step,
                        y,
                        w: 1,
                        h: 1,
                    },
                    if i == sprite.clip { colors[0] } else { RULE },
                ));
            }
            self.art.push(Art::Sprite(
                Area {
                    x,
                    y: y + 1,
                    w,
                    h: h - 1,
                },
                sprite,
            ));
        }
        self
    }
    pub(super) fn guide(&mut self, r: Area, v: &View, c: &[u32; 6]) {
        let Area { x, y, w, h } = r;
        let sep = x + w / 2;
        let pad = (h - 15) / 3;
        let y = y + pad;
        self.put(x, y, "CONTROLS", FG);
        self.put(sep, y, "PALETTE", FG);
        self.right(r.end(), y, THEME_NAMES[v.theme], c[0]);
        let dy = if h >= 33 { 2 } else { 1 };
        for (i, (key, label)) in [
            ("1 2 3", "Overview / Compute / Flow"),
            ("Tab <>", "Change view"),
            ("a", "Off / Smooth / Glow"),
            ("r", "Rotate pages / MM:SS"),
            ("t T", "Next / previous palette"),
            ("d", "Dither pattern"),
            ("space", "Pause / resume"),
            ("n", "Next list page"),
            ("s", "Sort by CPU / RAM"),
            ("c", "Guests / CPU threads"),
            ("? h", "Close this guide"),
            ("q", "Exit"),
            ("e", "Local animation pack"),
        ]
        .iter()
        .enumerate()
        {
            let yy = y + 2 + i * dy;
            self.put(x, yy, key, c[0]);
            self.put(x + 8, yy, label, MUTED);
            if i >= THEME_NAMES.len() {
                continue;
            }
            let active = i == v.theme;
            self.put(sep, yy, if active { ">" } else { " " }, c[0]);
            self.put(sep + 2, yy, THEME_NAMES[i], if active { FG } else { MUTED });
            let step = (r.end() - sep - 13) / 6;
            for (k, ink) in THEMES[i].iter().enumerate() {
                self.art.push(Art::Bar(
                    Area {
                        x: sep + 13 + k * step,
                        y: yy,
                        w: step - 1,
                        h: 1,
                    },
                    Some(1.),
                    *ink,
                ));
            }
        }
    }

    pub(super) fn compute(&mut self, r: Area, m: &Model, s: &Sample, v: &View, c: &[u32; 6]) {
        let Area { x, y, w, h } = r;
        let gap = if w >= 100 { 5 } else { 3 };
        let left = w * 61 / 100;
        let rx = x + left + gap;
        let rw = r.end() - rx;
        let mut rows = vec![];
        let max_rows = h - 3;
        let (cores, page) = pages(&s.cores, v.page, max_rows);
        let remote = cores.is_empty();
        let count = if remote && s.source == "API" {
            4
        } else if remote {
            5
        } else {
            cores.len()
        };
        let dy = ((h - 2) / count).clamp(1, 4);
        let yy = y + 2 + (h - 2 - dy * count) / 2;
        self.put(
            x,
            y,
            if remote {
                "HOST HISTORY".to_owned()
            } else {
                format!("CPU THREADS{page}")
            },
            FG,
        );
        self.right(
            x + left,
            y,
            format!("{} pts   0 - 100%", m.points.len()),
            MUTED,
        );
        if remote {
            // The PVE status endpoint does not expose individual cores.
            let fields: [(&str, Metric); 5] = [
                ("CPU", |p| p.cpu.map(|v| v.0)),
                ("WAIT", |p| p.wait),
                ("RAM", |p| p.ram),
                ("SWAP", |p| p.swap),
                ("SYS", |p| p.cpu.map(|v| v.1)),
            ];
            for (i, (name, get)) in fields.iter().enumerate() {
                let yy = yy + i * dy + dy / 2;
                if *name == "SYS" && s.source == "API" {
                    break;
                }
                self.put(x, yy, name, MUTED);
                let values: Vec<_> = m
                    .points
                    .iter()
                    .map(|p| get(p).map(|v| (v * 100.).round().clamp(0., 100.) as u8))
                    .collect();
                self.right(x + left, yy, pct(m.points.back().and_then(get)), FG);
                rows.push(values);
            }
        } else {
            let start = v.page % s.cores.len().div_ceil(max_rows) * max_rows;
            for (i, (name, value)) in cores.iter().enumerate() {
                let yy = yy + i * dy + dy / 2;
                self.put(x, yy, format!("{:>4}", clip(name, 4)), MUTED);
                self.right(
                    x + left,
                    yy,
                    pct(*value),
                    if value.unwrap_or(0.) >= 0.9 {
                        AMBER
                    } else {
                        FG
                    },
                );
                rows.push(
                    m.points
                        .iter()
                        .map(|p| {
                            p.cores
                                .get(start + i)
                                .filter(|(id, _)| id == name)
                                .or_else(|| p.cores.iter().find(|(id, _)| id == name))
                                .and_then(|(_, v)| *v)
                        })
                        .collect(),
                );
            }
        }
        self.art.push(Art::Heat(Heat {
            rect: Area {
                x: x + 6,
                y: yy,
                w: left - 14,
                h: dy * rows.len(),
            },
            rows,
            colors: [c[0], c[2], c[4]],
            offset: 0.,
        }));
        let temp = s.temp.is_some();
        for i in 0..3 {
            let yy = y + h * i / 3;
            let height = h * (i + 1) / 3 - h * i / 3;
            let (name, val, ink, get): (&str, String, u32, Metric) = match i {
                0 => (
                    "LOAD 1m",
                    s.load
                        .first()
                        .map_or("--".to_string(), |v| format!("{v:.2}")),
                    c[0],
                    |p| p.load,
                ),
                1 => ("I/O WAIT", pct(s.wait), c[1], |p| p.wait),
                _ if temp => ("TEMP", format!("{:.1} C", s.temp.unwrap()), c[4], |p| {
                    p.temp
                }),
                _ => ("MEMORY", pct(s.ram.and_then(ratio)), c[2], |p| p.ram),
            };
            self.put(rx, yy, name, FG);
            self.right(r.end(), yy, val, ink);
            let series: Vec<_> = m.points.iter().map(|p| get(p).map(|v| (v, 0.))).collect();
            let max = peak(&series);
            let scale = match i {
                0 => (max.unwrap_or(0.) * 1.12).max(1.),
                1 => (max.unwrap_or(0.) * 1.12).clamp(0.02, 1.),
                _ if temp => (max.unwrap_or(0.) * 1.12).max(85.),
                _ => 1.,
            };
            let head = if height >= 7 {
                self.put(
                    rx,
                    yy + 1,
                    match i {
                        0 => match s.load.as_slice() {
                            [_, five, fifteen, ..] => {
                                clip(&format!("5m {five:.2}   15m {fifteen:.2}"), rw)
                            }
                            _ => "".into(),
                        },
                        1 => format!("scale {}", pct(Some(scale))),
                        _ if temp => format!("scale {scale:.0} C"),
                        _ => pair(s.ram),
                    },
                    MUTED,
                );
                2
            } else {
                1
            };
            if max.is_some() {
                self.art.push(Art::Plot(Chart {
                    rect: Area {
                        x: rx,
                        y: yy + head,
                        w: rw,
                        h: height - head - usize::from(i != 2),
                    },
                    series,
                    scale,
                    colors: [ink, ink],
                    bars: false,
                    prior: None,
                    scroll: (0., 0.),
                    flip: false,
                }));
            } else {
                self.put(rx, yy + head, "No readings", FAINT)
            }
            if i < 2 {
                self.rule(rx, yy + height - 1, rw)
            }
        }
    }

    pub(super) fn flow(&mut self, r: Area, m: &Model, s: &Sample, c: &[u32; 6]) {
        let Area { x, y, w, h } = r;
        let gap = if w >= 100 { 5 } else { 3 };
        let left = w * 65 / 100;
        let rx = x + left + gap;
        let rw = r.end() - rx;
        for k in 0..2 {
            let yy = y + (h / 2 + 1) * k;
            let hh = if k == 0 { h / 2 } else { h - h / 2 - 1 };
            let (name, dev, labels, inks) = if k == 0 {
                ("NETWORK", &s.nic, ["RX", "TX"], [c[2], c[3]])
            } else {
                ("DISK I/O", &s.drive, ["READ", "WRITE"], [c[4], c[5]])
            };
            self.put(x, yy, name, FG);
            self.put(x + 11, yy, clip(dev, left - 15), MUTED);
            let data: Vec<_> = m
                .points
                .iter()
                .map(|p| if k == 0 { p.net } else { p.disk })
                .collect();
            let Some(max) = data
                .iter()
                .flatten()
                .map(|(a, b)| a.max(*b))
                .reduce(f64::max)
            else {
                self.put(x, yy + hh / 2, "No rate samples", FAINT);
                continue;
            };
            let scale = (max * 1.06).max(1.);
            let half = (hh - 1) / 2;
            if left >= 65 {
                self.right(x + left, yy, format!("+/- {}", size(scale, true)), FAINT)
            }
            for side in 0..2 {
                let pick = |(a, b): (f64, f64)| if side == 0 { a } else { b };
                let values: Vec<_> = data
                    .iter()
                    .copied()
                    .map(|p| p.map(|v| (pick(v), 0.)))
                    .collect();
                let last = values.last().copied().flatten().map(|v| v.0);
                let n = values.iter().flatten().count();
                let avg = values.iter().flatten().map(|p| p.0).sum::<f64>() / n as f64;
                let peak = peak(&values).unwrap_or(0.);
                let iy = yy + side * (hh / 2);
                let ink = inks[side];
                let label =
                    |v: Option<f64>| v.map(|f| size(f, true)).unwrap_or_else(|| "--".into());
                self.put(rx, iy, labels[side], ink);
                self.right(r.end(), iy, label(last), FG);
                self.art.push(Art::Bar(
                    Area {
                        x: rx,
                        y: iy + 1,
                        w: rw,
                        h: 1,
                    },
                    last.map(|t| t / scale),
                    ink,
                ));
                self.put(rx, iy + 2, "PEAK", FAINT);
                self.right(r.end(), iy + 2, label(Some(peak)), MUTED);
                if hh / 2 >= 4 {
                    self.put(rx, iy + 3, "MEAN", FAINT);
                    self.right(r.end(), iy + 3, label(Some(avg)), MUTED);
                }
                // Same bin boundaries in each direction so RX and TX can be compared.
                if hh / 2 >= 7 && n >= 2 {
                    let mut sorted: Vec<_> = values.iter().flatten().map(|p| p.0).collect();
                    sorted.sort_by(f64::total_cmp);
                    self.put(rx, iy + 4, "P95", FAINT);
                    self.right(
                        r.end(),
                        iy + 4,
                        label(Some(sorted[(n * 95).div_ceil(100) - 1])),
                        MUTED,
                    );
                    let bins = (rw / 3).clamp(6, 14);
                    let mut freq = vec![0.; bins];
                    for t in sorted {
                        freq[((t / scale * bins as f64) as usize).min(bins - 1)] += 1.;
                    }
                    let max = freq.iter().copied().fold(1., f64::max);
                    self.art.push(Art::Plot(Chart {
                        rect: Area {
                            x: rx,
                            y: iy + 5,
                            w: rw,
                            h: hh / 2 - 6,
                        },
                        series: freq.into_iter().map(|a| Some((a, 0.))).collect(),
                        scale: max,
                        colors: [ink, ink],
                        bars: true,
                        prior: None,
                        scroll: (0., 0.),
                        flip: false,
                    }));
                    self.put(rx, iy + hh / 2 - 1, "0", FAINT);
                    self.put(rx + rw / 2 - 5, iy + hh / 2 - 1, "HISTOGRAM", FAINT);
                    self.right(r.end(), iy + hh / 2 - 1, "scale", FAINT);
                }
                self.art.push(Art::Plot(Chart {
                    rect: Area {
                        x,
                        y: yy + 1 + side * half,
                        w: left,
                        h: half,
                    },
                    series: values,
                    scale,
                    colors: [ink, ink],
                    bars: false,
                    prior: None,
                    scroll: (0., 0.),
                    flip: side == 1,
                }));
            }
            if k == 0 {
                self.rule(x, y + h / 2, w)
            }
        }
    }
}
