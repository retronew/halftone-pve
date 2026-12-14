//! The same GPU view fits the full dashboard and the left side of the player.
use super::*;

fn reading(n: Option<f64>, unit: &str) -> String {
    n.map_or_else(|| "--".into(), |x| format!("{x:.0}{unit}"))
}
fn status(g: &Gpu, hidden: bool) -> &str {
    if hidden && g.passthrough() {
        "VFIO / HIDDEN"
    } else if g.guest {
        "VFIO / GUEST"
    } else if g.passthrough() {
        "PASSTHROUGH"
    } else {
        &g.driver
    }
}
fn history(m: &Model, card: &Gpu, metric: fn(GpuMetrics) -> Option<f64>) -> Vec<Pair> {
    m.points
        .iter()
        .map(|p| {
            let (_, s) = p.gpus.iter().find(|(id, _)| id == &card.pci)?;
            Some((metric(*s)?, 0.))
        })
        .collect()
}

impl Scene {
    fn gpu_plot(&mut self, rect: Area, series: Vec<Pair>, scale: f64, ink: u32, bars: bool) {
        if series.iter().any(Option::is_some) {
            self.art.push(Art::Plot(Chart {
                rect,
                series,
                scale,
                colors: [ink, ink],
                bars,
                prior: None,
                scroll: (0., 0.),
                flip: false,
            }));
        } else {
            self.put(rect.x, rect.y + rect.h / 2, "No readings", FAINT);
        }
    }

    pub(super) fn graphics(&mut self, r: Area, m: &Model, s: &Sample, v: &View, c: &[u32; 6]) {
        let Area { x, y, w, h } = r;
        let count = s.gpus.len();
        let index = v.page % count;
        let card = &s.gpus[index];
        let state = status(card, v.hide_guest_gpu);
        let metrics = card.metrics;
        let end = r.end();
        let wide = w >= 68;
        let title = format!("GPU {}/{}", index + 1, count);
        let label = if wide {
            format!("{}   {state}", card.pci)
        } else {
            state.to_owned()
        };
        self.put(x, y, &title, c[0]);
        self.put(
            x + title.len() + 2,
            y,
            clip(&card.name, w.saturating_sub(title.len() + label.len() + 3)),
            FG,
        );
        self.right(
            end,
            y,
            &label,
            if card.passthrough() { AMBER } else { MINT },
        );
        let mut top = y + 1;
        if count > 1 {
            let next = &s.gpus[(index + 1) % count];
            let next_state = status(next, v.hide_guest_gpu);
            self.put(x, top, "n", FG);
            self.put(
                x + 2,
                top,
                clip(&next.name, w.saturating_sub(next_state.len() + 3)),
                MUTED,
            );
            self.right(
                end,
                top,
                next_state,
                if next.passthrough() { AMBER } else { MUTED },
            );
            top += 1;
        }
        self.rule(x, top, w);
        top += 1;
        if card.passthrough() && (v.hide_guest_gpu || !card.guest) {
            self.put(x, top + 1, "VFIO / PASSTHROUGH", AMBER);
            self.put(x, top + 3, clip(&card.name, w), FG);
            self.tag(x, top + 4, "PCI", &card.pci, c[0]);
            if v.hide_guest_gpu {
                self.put(x, top + 6, "VM readings hidden.", MUTED);
                self.put(x, top + 7, "g  Show VM readings", c[0]);
            } else {
                self.put(x, top + 6, "Waiting for fresh VM readings.", MUTED);
                self.put(x, top + 7, "Check collector or --gpu-feed.", MUTED);
            }
            if count > 1 {
                self.put(x, y + h - 1, "n  Switch GPU", c[1]);
            }
            return;
        }
        let load = history(m, card, |v| v.load);
        let power = history(m, card, |v| v.watts);
        let temp = history(m, card, |v| v.temp);
        let fan = if metrics.fan_rpm.is_some() {
            reading(metrics.fan_rpm, " RPM")
        } else {
            reading(metrics.fan_pct, "%")
        };
        let core = reading(metrics.core_mhz, " MHz");
        let mem = reading(metrics.memory_mhz, " MHz");
        let watts = reading(metrics.watts, " W");
        let limit = reading(metrics.limit, " W");
        let thermal = reading(metrics.temp, " C");
        let usage = reading(metrics.load, "%");
        let enc = reading(metrics.encode, "%");
        let dec = reading(metrics.decode, "%");
        let vram = metrics.memory.and_then(ratio);
        let bottom = y + h;
        if !wide {
            self.tag(x, top, "GPU", &usage, c[0]);
            self.right(end, top, format!("TEMP  {thermal}"), c[4]);
            let rows = bottom - top - 8;
            self.gpu_plot(
                Area {
                    x,
                    y: top + 1,
                    w,
                    h: rows,
                },
                load,
                100.,
                c[0],
                false,
            );
            self.put(x, bottom - 7, "VRAM", FG);
            self.right(end, bottom - 7, clip(&pair(metrics.memory), w - 5), c[2]);
            self.bar(x, bottom - 6, w, vram, c[2]);
            for (row, key, val, other) in [
                (4, "POWER", watts, format!("FAN  {fan}")),
                (3, "CORE", core, format!("MEM  {mem}")),
                (1, "ENC", enc, format!("DEC  {dec}")),
            ] {
                self.tag(
                    x,
                    bottom - row,
                    key,
                    clip(&val, w / 2 - key.len() - 1),
                    c[3],
                );
                self.right(end, bottom - row, clip(&other, w / 2), MUTED);
            }
            return;
        }

        let gap = if w >= 110 { 5 } else { 3 };
        let left = (w - gap) * 55 / 100;
        let right = w - gap - left;
        let rx = x + left + gap;
        let body = bottom - top - 3;
        let high = body * 55 / 100;
        let mid = top + high;
        let low = body - high - 1;
        let big = high >= 9 && left >= 48 && metrics.load.is_some();
        let off = if big { 21 } else { 0 };
        if big {
            self.art.push(Art::Number(
                Area {
                    x,
                    y: top,
                    w: 20,
                    h: 3,
                },
                usage,
            ));
        } else {
            self.right(x + left, top, &usage, c[0]);
        }
        self.put(x + off, top, "GPU LOAD", FG);
        if big {
            self.right(x + left, top, "0 - 100%", FAINT);
            self.tag(x + off, top + 1, "CORE", &core, c[0]);
            if left >= 59 {
                self.right(
                    x + left,
                    top + 1,
                    format!("PEAK  {}", reading(peak(&load), "%")),
                    MUTED,
                );
            }
        }
        let head = if big { 3 } else { 1 };
        self.gpu_plot(
            Area {
                x,
                y: top + head,
                w: left,
                h: high - head,
            },
            load,
            100.,
            c[0],
            false,
        );
        self.put(rx, top, "VRAM", FG);
        self.right(end, top, clip(&pair(metrics.memory), right - 6), MUTED);
        let ring = (high.saturating_sub(1)).min(13).min((right - 20) / 2);
        if ring >= 7
            && let (Some(v), Some((used, total))) = (vram, metrics.memory)
        {
            let y = top + 1 + (high - 1 - ring) / 2;
            self.art.push(Art::Ring(
                Area {
                    x: rx,
                    y,
                    w: 2 * ring,
                    h: ring,
                },
                v,
                if v >= 0.9 { AMBER } else { c[1] },
            ));
            let xx = rx + 2 * ring + 3;
            for (i, (k, value)) in [
                ("USED", size(used, false)),
                ("FREE", size(total - used, false)),
                ("CLOCK", mem.clone()),
            ]
            .into_iter()
            .enumerate()
            {
                self.put(xx, y + 1 + i * 2, k, MUTED);
                self.right(end, y + 1 + i * 2, value, if i == 0 { c[1] } else { FG });
            }
        } else {
            self.bar(rx, top + 1, right, vram, c[1]);
            self.tag(rx, top + 3, "USED", pct(vram), c[1]);
            self.right(end, top + 3, mem.clone(), MUTED);
        }
        self.rule(x, mid, left);
        self.rule(rx, mid, right);
        let y = mid + 1;
        self.put(x, y, "POWER", FG);
        self.right(
            x + left,
            y,
            if metrics.limit.is_some() {
                format!("{watts} / {limit}")
            } else {
                watts
            },
            c[5],
        );
        let max = peak(&power)
            .unwrap_or_default()
            .max(metrics.limit.unwrap_or_default())
            .max(1.);
        self.gpu_plot(
            Area {
                x,
                y: y + 1,
                w: left,
                h: low - 1,
            },
            power,
            max,
            c[5],
            true,
        );
        self.put(rx, y, "TEMP", FG);
        self.right(
            end,
            y,
            &thermal,
            if metrics.temp.is_some_and(|v| v >= 85.) {
                AMBER
            } else {
                c[4]
            },
        );
        let max = peak(&temp).unwrap_or_default().max(100.);
        self.gpu_plot(
            Area {
                x: rx,
                y: y + 1,
                w: right,
                h: low - 1,
            },
            temp,
            max,
            c[4],
            false,
        );
        self.rule(x, bottom - 3, w);
        let labels = [
            ("CORE", core),
            ("MEM", mem),
            ("FAN", fan),
            ("ENC", enc),
            ("DEC", dec),
        ];
        let n = if w < 96 { 3 } else { 5 };
        for (i, (key, val)) in labels.iter().take(n).enumerate() {
            self.tag(x + i * w / n, bottom - 2, key, val, c[(i + 2) % 6]);
        }
        if n == 3 {
            self.tag(x, bottom - 1, "ENC", &labels[3].1, c[3]);
            self.tag(x + w / 3, bottom - 1, "DEC", &labels[4].1, c[4]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{glyph, pixel};
    use std::time::Duration;

    fn text(scene: Scene) -> String {
        glyph::render(scene, "ascii", "plain")
            .content
            .iter()
            .map(|c| c.symbol())
            .collect()
    }
    #[test]
    fn graphics_page_handles_partial_readings_and_a_vfio_companion() {
        let mut sample = Sample::new("local", "LINUX");
        sample.gpus = vec![
            Gpu {
                name: "AMD Radeon".into(),
                driver: "amdgpu".into(),
                pci: "a".into(),
                metrics: GpuMetrics {
                    load: Some(0.),
                    fan_rpm: Some(990.),
                    temp: Some(87.),
                    ..Default::default()
                },
                guest: false,
            },
            Gpu {
                name: "NVIDIA RTX PRO 6000".into(),
                driver: "vfio-pci".into(),
                pci: "b".into(),
                ..Default::default()
            },
        ];
        let mut m = Model::default();
        m.push(sample.clone());
        let mut v = View::default();
        v.sync_gpus(&m, false);
        v.press('5');
        for (w, h) in [
            (72, 20),
            (80, 24),
            (96, 28),
            (122, 39),
            (152, 42),
            (224, 62),
        ] {
            for player in [false, true] {
                v.player = player;
                v.press('5');
                let a = build(w, h, &m, &v, "ascii");
                let slot = a.player_slot;
                let live = text(a);
                for key in [
                    "GPU 1/2",
                    "AMD Radeon",
                    "PASSTHROUGH",
                    "VRAM",
                    "990 RPM",
                    "87 C",
                ] {
                    assert!(live.contains(key), "{w}x{h} player={player} missing {key}");
                }
                v.press('n');
                let b = build(w, h, &m, &v, "ascii");
                assert!(b.player_slot == slot);
                let assigned = text(b);
                for key in [
                    "GPU 2/2",
                    "NVIDIA RTX PRO 6000",
                    "VFIO / PASSTHROUGH",
                    "--gpu-feed",
                ] {
                    assert!(assigned.contains(key), "{key}");
                }
                assert!(!assigned.contains("990 RPM"));
            }
        }
        sample.gpus[1].guest = true;
        sample.gpus[1].metrics.load = Some(35.);
        sample.gpus.reverse();
        m.push(sample);
        let gpu = &m.current.as_ref().unwrap().gpus[0];
        assert_eq!(history(&m, gpu, |s| s.load), [None, Some((35., 0.))]);
        v.player = false;
        v.press('5');
        let guest = text(build(100, 26, &m, &v, "ascii"));
        assert!(guest.contains("VFIO / GUEST") && guest.contains("35%"));
        assert!(!guest.contains("--gpu-feed"));
    }
    #[test]
    fn five_views_rotate_both_ways_and_saved_gpu_view_falls_back_without_devices() {
        let mut m = Model::demo(Duration::from_secs(1));
        let mut v = View::default();
        v.sync_gpus(&m, false);
        for stop in [(1, 0), (2, 0), (3, 0), (GPU, 0), (GPU, 1), (0, 0)] {
            v.advance();
            assert_eq!((v.screen, v.page), stop);
        }
        v.press('<');
        assert_eq!(v.screen, GPU);
        v.player = true;
        v.press('↑');
        assert_eq!(v.panel, GPU);
        v.advance();
        assert_eq!((v.panel, v.panel_page), (GPU, 1));
        assert_eq!((v.screen, v.page), (GPU, 0));
        v.advance();
        assert_eq!((v.screen, v.panel), (GPU, 0));
        v.press('5');
        v.press('?');
        assert!(text(build(120, 36, &m, &v, "ascii")).contains("Left panel (or 1-5)"));
        v.player = false;
        assert!(text(build(120, 36, &m, &v, "ascii")).contains("Home CPU Flow Guests GPU"));
        v.press('?');
        v.sync_gpus(&m, true);
        assert_eq!((v.screen, v.panel), (0, 0));
        v.press('5');
        assert_eq!(v.screen, 0);
        v.sync_gpus(&m, false);
        v.press('5');
        m.push(Sample::new("remote", "API"));
        v.sync_gpus(&m, false);
        assert_eq!(v.screen, 0);
        assert!(text(build(152, 42, &m, &v, "ascii")).contains("1-4 overview"));
    }
    #[test]
    fn countdown_matches_each_card_then_overview_on_both_surfaces() {
        let mut m = Model::demo(Duration::from_secs(1));
        let cards = &mut m.current.as_mut().unwrap().gpus;
        cards.push(Gpu {
            pci: "third".into(),
            ..Default::default()
        });
        let mut v = View {
            rotate: true,
            hide_guest_gpu: true,
            ..View::default()
        };
        v.sync_gpus(&m, false);
        for player in [false, true] {
            v.player = player;
            v.press('4');
            v.press('n');
            for (hint, title) in [
                ("> gpu 1/3", "GPU 1/3"),
                ("> gpu 2/3", "GPU 2/3"),
                ("> gpu 3/3", "GPU 3/3"),
                ("> overview", "1-5 overview"),
            ] {
                assert!(
                    text(build(112, 42, &m, &v, "ascii")).contains(hint),
                    "{hint}"
                );
                v.advance();
                assert!(
                    text(build(152, 42, &m, &v, "ascii")).contains(title),
                    "{title}"
                );
            }
            v.press('5');
            for _ in 0..3 {
                v.press('n');
            }
            assert!(text(build(152, 42, &m, &v, "ascii")).contains("> gpu 2/3"));
            v.advance();
            assert_eq!(v.active(), (GPU, 1));
            v.press(if player { '↓' } else { '>' });
            assert_eq!(v.active(), (0, 0));
        }
    }

    #[test]
    fn changing_card_count_keeps_rotation_in_range_and_no_gpu_skips_it() {
        let mut m = Model::demo(Duration::from_secs(1));
        let mut v = View {
            rotate: true,
            ..View::default()
        };
        v.sync_gpus(&m, false);
        v.press('5');
        v.advance();
        m.current.as_mut().unwrap().gpus.truncate(1);
        v.sync_gpus(&m, false);
        let last = text(build(152, 42, &m, &v, "ascii"));
        assert!(last.contains("GPU 1/1") && last.contains("> overview"));
        v.advance();
        assert_eq!(v.active(), (0, 0));
        v.press('4');
        assert!(text(build(152, 42, &m, &v, "ascii")).contains("> gpu"));
        v.sync_gpus(&m, true);
        assert!(text(build(152, 42, &m, &v, "ascii")).contains("> overview"));
        v.advance();
        assert_eq!(v.active(), (0, 0));
    }

    #[test]
    fn guest_toggle_only_masks_passthrough_metrics_and_keeps_the_player_in_place() {
        let m = Model::demo(Duration::from_secs(1));
        let mut v = View::default();
        v.sync_gpus(&m, false);
        v.press('g');
        assert!(!v.hide_guest_gpu);
        v.press('5');
        v.press('?');
        v.press('g');
        assert!(!v.hide_guest_gpu);
        for (w, h) in [(72, 20), (100, 39), (152, 40), (152, 42)] {
            let help = text(build(w, h, &m, &v, "ascii"));
            assert!(help.contains("toggle VM readings"), "{w}x{h}");
        }
        v.press('?');
        for (w, h) in [(72, 20), (96, 28), (152, 42)] {
            for player in [false, true] {
                v.player = player;
                v.press('5');
                let before = build(w, h, &m, &v, "pixel");
                let slot = before.player_slot;
                let visible = text(before);
                assert!(visible.contains("VFIO / GUEST") && visible.contains("g hide VM"));
                v.press('g');
                let hidden = build(w, h, &m, &v, "pixel");
                assert!(slot == hidden.player_slot);
                assert!(
                    !hidden
                        .art
                        .iter()
                        .any(|a| matches!(a, Art::Plot(_) | Art::Ring(..) | Art::Number(..)))
                );
                let hidden = text(hidden);
                assert!(hidden.contains("VFIO / HIDDEN") && hidden.contains("g show VM"));
                assert!(hidden.contains("VM readings hidden.") && !hidden.contains("VRAM"));
                v.press('n');
                let host = text(build(w, h, &m, &v, "ascii"));
                assert!(
                    host.contains("AMD Radeon")
                        && host.contains("VRAM")
                        && host.contains("VFIO / HIDDEN")
                );
                v.press('n');
                v.press('g');
                assert_eq!(visible, text(build(w, h, &m, &v, "pixel")));
            }
        }
    }

    #[test]
    fn native_only_cards_have_no_guest_toggle() {
        let mut m = Model::demo(Duration::from_secs(1));
        m.current.as_mut().unwrap().gpus.remove(0);
        let mut v = View::default();
        v.sync_gpus(&m, false);
        v.press('5');
        v.press('g');
        assert!(!v.hide_guest_gpu);
        let host = text(build(152, 42, &m, &v, "ascii"));
        assert!(host.contains("AMD Radeon") && !host.contains("hide VM"));
        v.press('?');
        assert!(!text(build(152, 42, &m, &v, "ascii")).contains("toggle VM readings"));
    }

    #[test]
    fn vram_ring_and_load_curves_render_in_pixel_and_text_modes() {
        let mut m = Model::demo(Duration::from_secs(1));
        let mut v = View {
            gpu_count: 2,
            screen: GPU,
            ..View::default()
        };
        let mut canvas = pixel::Canvas::new(1280, 720).unwrap();
        let (w, h) = canvas.layout();
        let first = build(w, h, &m, &v, "pixel");
        assert!(
            first
                .art
                .iter()
                .any(|a| matches!(a,Art::Ring(_,f,_) if *f>0. && *f<1.))
        );
        assert_eq!(
            first
                .art
                .iter()
                .filter(|a| matches!(a, Art::Plot(_)))
                .count(),
            3
        );
        canvas.draw(&first);
        let frame = canvas.rgb.clone();
        v.press('n');
        let second = build(w, h, &m, &v, "pixel");
        canvas.draw(&second);
        assert!(
            frame
                .iter()
                .zip(&canvas.rgb)
                .filter(|(a, b)| a != b)
                .count()
                > 10000
        );
        let mut s = Sample::new("host", "LINUX");
        s.gpus.push(Gpu {
            metrics: GpuMetrics {
                memory: Some((99., 100.)),
                ..Default::default()
            },
            ..Default::default()
        });
        m.push(s);
        let scene = build(w, h, &m, &v, "block");
        assert!(
            scene
                .art
                .iter()
                .any(|a| matches!(a, Art::Ring(_, _, AMBER)))
        );
        assert!(text(scene).contains("No readings"));
    }
}
