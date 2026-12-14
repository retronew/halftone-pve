use super::*;
use crate::ui::{Art, View};
use std::time::{Duration, Instant};

#[test]
fn percentage_readouts_have_distinct_glyphs_and_blank_padding() {
    let mut masks = std::collections::HashSet::new();
    for ch in "0123456789.%".chars() {
        let rows = glyph::digit(ch);
        assert!(rows.iter().all(|r| *r < 8));
        assert_ne!(rows, [0; 6]);
        assert!(masks.insert(rows), "duplicate glyph for {ch}");
    }
    assert_eq!(glyph::digit(' '), [0; 6]);
}

#[test]
fn moves_between_samples() {
    let dt = Duration::from_secs(1);
    let mut model = Model::demo(dt);
    let view = View {
        motion: 1,
        ..View::default()
    };
    let mut stage = motion::Stage::new(dt);
    let t = Instant::now();
    stage.update(ui::build(120, 40, &model, &view, "pixel"), false, t);
    let point = |s: &ui::Scene, i| {
        s.art
            .iter()
            .find_map(|a| match a {
                Art::Plot(chart) => chart.point(i, 121),
                _ => None,
            })
            .unwrap()
            .0
    };
    let first = stage.frame(t);
    let a = point(&first, 10);
    let b = point(&first, 11);
    model.push(data::demo(121));
    stage.update(ui::build(120, 40, &model, &view, "pixel"), true, t);
    for step in 0..=24 {
        let fraction = step as f64 / 24.;
        let frame = stage.frame(t + dt.mul_f64(fraction));
        assert!((point(&frame, 10) - (a + (b - a) * fraction)).abs() < 1e-9);
    }
    assert!(!stage.active(t + dt));
    assert_eq!(model.points.len(), data::HISTORY);
    assert_eq!(model.current.unwrap().cpu, data::demo(121).cpu);
}

#[test]
fn growing_history_interpolates_without_moving_a_lone_sample_or_stretching_on_resize() {
    let mut m = Model::default();
    let mut sample = Sample::new("lab", "LINUX");
    sample.cpu = Some(0.25);
    m.push(sample.clone());
    let scene = |m: &Model, width| ui::build(width, 42, m, &View::default(), "pixel");
    let cpu_at_right = |frame: &ui::Scene| {
        frame.art.iter().find_map(|a| match a {
            Art::Plot(p) => p.point(10, 11),
            _ => None,
        })
    };
    let first = scene(&m, 152);
    let mut lone = first.clone();
    lone.tween(&first, 0.5);
    assert_eq!(cpu_at_right(&lone), Some((0.25, 0.)));
    sample.cpu = Some(0.75);
    m.push(sample);
    for (width, phase, expected) in [
        (152, 0., 0.25),
        (152, 0.5, 0.5),
        (152, 1., 0.75),
        (80, 0.5, 0.75),
    ] {
        let mut frame = scene(&m, width);
        frame.tween(&first, phase);
        assert_eq!(cpu_at_right(&frame), Some((expected, 0.)));
    }
}

#[test]
fn page_controls_and_transitions() {
    let mut v = View::default();
    for _ in 0..ui::THEME_NAMES.len() {
        v.press('t')
    }
    assert_eq!(v.theme, 0);
    v.press('T');
    assert_eq!(v.theme, 11);
    for key in "aa2r?".chars() {
        v.press(key)
    }
    assert!(v.help && v.rotate && v.motion == 2 && v.screen == 1);
    v.press('>');
    assert_eq!(v.screen, 2);
    assert!(!v.help);
    let t = Instant::now();
    let mut wipe = motion::Wipe::default();
    wipe.begin(&[0; 1024], t);
    let mut pixels = [1; 1024];
    wipe.apply(&mut pixels, 64, t);
    assert_eq!(pixels, [0; 1024]);
    pixels.fill(1);
    wipe.apply(&mut pixels, 64, t + Duration::from_millis(190));
    assert!(pixels.contains(&0) && pixels.contains(&1));
    pixels.fill(1);
    wipe.apply(&mut pixels, 64, t + Duration::from_millis(380));
    assert!(!wipe.active() && !pixels.contains(&0));
}

#[test]
fn four_views_wrap_and_player_arrows_only_move_the_panel() {
    let mut v = View::default();
    for i in [1, 2, 3, 0] {
        v.advance();
        assert_eq!(v.screen, i);
    }
    v.press('<');
    assert_eq!(ui::VIEWS[v.screen], "inventory");
    v.press('n');
    v.press('↓');
    assert_eq!((v.screen, v.page), (3, 1));
    v.player = true;
    v.press(' ');
    for (key, panel) in [('↑', 3), ('↓', 0), ('↓', 1), ('↑', 0)] {
        v.press('n');
        v.press(key);
        assert_eq!((v.panel, v.panel_page), (panel, 0));
        assert_eq!((v.screen, v.page), (3, 1));
        assert!(v.player && v.paused);
    }
    v.press('?');
    v.press('↑');
    assert!(v.help && v.panel == 0);
}

#[test]
fn panels_fit_and_fallback() {
    let dt = Duration::from_secs(1);
    let mut model = Model::demo(dt);
    for source in ["DEMO", "API"] {
        if source == "API" {
            let mut s = data::Sample::new("node", source);
            s.cpu = Some(0.12);
            s.wait = Some(0.02);
            model = Model::default();
            model.push(s);
        }
        for (w, h) in [
            (72, 20),
            (80, 24),
            (96, 28),
            (123, 37),
            (152, 44),
            (196, 58),
        ] {
            for (i, title) in ["MEMORY", "LOAD 1m", "DISK I/O", "STORAGE", "PALETTE"]
                .iter()
                .enumerate()
            {
                for glyph in ["ascii", "block", "braille"] {
                    let view = View {
                        screen: i % ui::GPU,
                        help: i == ui::GPU,
                        motion: 2,
                        ..View::default()
                    };
                    let b =
                        glyph::render(ui::build(w, h, &model, &view, glyph), glyph, "truecolor");
                    let text = b.content.iter().map(|c| c.symbol()).collect::<String>();
                    assert!(text.contains(concat!("HALFTONE v", env!("CARGO_PKG_VERSION"))));
                    assert!(text.contains(title), "{w}x{h} {title}");
                    if glyph == "ascii" {
                        assert!(text.is_ascii())
                    }
                    if i == 1 && source == "API" {
                        assert!(text.contains("HOST HISTORY") && !text.contains("TEMP"))
                    }
                    if i == 3 {
                        assert!(text.contains("GUESTS") && text.contains("DISK I/O"));
                        assert!(text.contains(if source == "API" {
                            "HOST HISTORY"
                        } else {
                            "CPU THREADS"
                        }));
                    }
                }
            }
        }
    }
}

#[test]
fn frame_flags() {
    assert!(Args::try_parse_from(["app", "--view", "inventory"]).is_ok());
    assert!(Args::try_parse_from(["app", "--demo", "--benchmark"]).is_ok());
    assert!(Args::try_parse_from(["app", "--benchmark"]).is_err());
    assert!(Args::try_parse_from(["app", "--demo", "--benchmark", "--display", "fb"]).is_err());
    assert!(Args::try_parse_from(["halftone", "--fps", "61"]).is_err());
    assert!(
        Args::try_parse_from([
            "halftone", "--motion", "glow", "--view", "flow", "--theme", "iris", "--rotate", "5"
        ])
        .is_ok()
    );
    assert!(Args::try_parse_from(["halftone", "--rotate", "0"]).is_err())
}

// Reproducible CPU-side rendering test or PNG sequence for a demo video.
// Run with --release and --ignored --nocapture. Set HALFTONE_FRAMES to an existing directory for export.
#[test]
#[ignore]
fn replay() {
    let out = std::env::var_os("HALFTONE_FRAMES").map(PathBuf::from);
    let (width, height) = if out.is_some() {
        (1440, 810)
    } else {
        (2560, 1440)
    };
    let mut canvas = pixel::Canvas::new(width, height).unwrap();
    let (w, h) = canvas.layout();
    let dt = Duration::from_secs(1);
    let mut model = Model::demo(dt);
    let mut stage = motion::Stage::new(dt);
    let mut wipe = motion::Wipe::default();
    let start = Instant::now();
    let base = std::time::SystemTime::now();
    let mut timings = vec![];
    let mut view = View {
        motion: 2,
        theme: 3,
        rotate: true,
        gpu_count: 2,
        ..View::default()
    };
    const FPS: usize = 30;
    const FRAMES: usize = FPS * 5;
    for i in 0..ui::VIEWS.len() * FRAMES {
        let elapsed = Duration::from_secs_f64(i as f64 / FPS as f64);
        let now = start + elapsed;
        let mark = Instant::now();
        if i % FPS == 0 {
            let mut s = data::demo(121 + i / FPS);
            s.at = now;
            s.wall = base + elapsed;
            model.push(s);
            let switch = i % FRAMES == 0;
            if switch {
                view.screen = i / FRAMES;
                view.theme = [3, 8, 9, 1, 2][i / FRAMES];
                if i > 0 {
                    wipe.begin(&canvas.rgb, now)
                }
            }
            stage.update(ui::build(w, h, &model, &view, "pixel"), !switch, now)
        }
        canvas.draw(
            &stage
                .frame(now)
                .with_countdown((5 - (i % FRAMES) / FPS) as u64),
        );
        wipe.apply(&mut canvas.rgb, width, now);
        std::hint::black_box(&canvas.rgb);
        timings.push(mark.elapsed().as_secs_f64() * 1000.);
        if let Some(dir) = &out {
            canvas.png(&dir.join(format!("{i:04}.png"))).unwrap()
        }
        if i % FRAMES == FRAMES - 1 {
            timings.sort_by(f64::total_cmp);
            eprintln!(
                "{} {width}x{height} {FRAMES} frames, median {:.2} ms / p95 {:.2} ms",
                ui::VIEWS[view.screen],
                timings[FRAMES / 2],
                timings[FRAMES * 95 / 100]
            );
            timings.clear()
        }
    }
}

#[test]
fn version_is_visible_on_small_terminals() {
    let mut model = Model::default();
    let title = concat!("HALFTONE v", env!("CARGO_PKG_VERSION"));
    for (w, h) in [(72, 20), (80, 24), (108, 30), (152, 44)] {
        let mut s = data::demo(1);
        s.node = "long-hostname-for-a-terminal-dashboard".into();
        s.uptime = 2222 * 86400;
        model.push(s);
        let frame = ui::build(w, h, &model, &View::default(), "pixel");
        let line = frame
            .buf
            .content
            .chunks(w)
            .map(|row| row.iter().map(|c| c.symbol()).collect::<String>())
            .find(|r| r.contains(title))
            .unwrap();
        assert!(
            line.contains("long-") && line.contains("  UP 2222d") && line.contains("DEMO"),
            "{line}"
        );
    }
}

#[test]
fn countdown_fits_warnings_and_shows_the_next_page() {
    let mut m = Model::demo(Duration::from_secs(1));
    let mut v = View::default();
    let footer = |w: usize, model: &Model, view: &View, seconds| {
        let scene = ui::build(w, 24, model, view, "block").with_countdown(seconds);
        let buf = glyph::render(scene, "block", "16");
        buf.content[23 * w..]
            .iter()
            .map(|c| c.symbol())
            .collect::<String>()
    };
    assert!(footer(144, &m, &v, 30).contains("r rotate"));
    v.press('r');
    for w in [72, 80, 87, 95, 111, 112, 144] {
        let line = footer(w, &m, &v, 3600);
        assert!(
            line.contains("r auto 60:00") && line.contains("q quit"),
            "{line}"
        );
        assert_eq!(line.contains("> compute"), w >= 112);
    }
    v.press('3');
    assert!(footer(144, &m, &v, 7).contains("r auto 00:07 > inventory"));
    v.press('4');
    assert!(footer(144, &m, &v, 7).contains("r auto 00:07 > overview"));
    v.press(' ');
    assert!(footer(72, &m, &v, 7).contains("r hold 00:07"));
    v.press(' ');
    v.press('?');
    assert!(footer(72, &m, &v, 7).contains("r hold 00:07"));
    v.press('?');
    m.error = "long error ".repeat(12);
    let line = footer(72, &m, &v, 7);
    assert!(
        line.contains("long error") && line.contains("q quit") && line.contains("r hold 00:07"),
        "{line}"
    );
}

#[test]
fn outage_keeps_the_dashboard_visible_and_recovery_resumes_rotation() {
    let view = View {
        rotate: true,
        ..View::default()
    };
    let text = |model: &Model| {
        let scene = ui::build(152, 42, model, &view, "ascii").with_countdown(8);
        let frame = glyph::render(scene, "ascii", "plain");
        frame.content.iter().map(|c| c.symbol()).collect::<String>()
    };
    let mut m = Model::default();
    assert!(text(&m).contains("Connecting..."));
    m.error = "offline".into();
    assert!(text(&m).contains("offline  /  retrying"));

    let mut sample = Sample::new("lab", "API");
    sample.swap = Some((0., 0.));
    sample.inv = data::parse_inventory(
        &serde_json::json!([
            {"type":"storage","node":"lab","storage":"backup","status":"unknown"},
            {"type":"lxc","node":"lab","vmid":12,"name":"db","status":"paused"},
            {"type":"qemu","node":"lab","vmid":13,"name":"web","status":"running"}
        ]),
        "lab",
    )
    .unwrap();
    m.push(sample.clone());
    let first = text(&m);
    for label in [
        "Waiting for counters",
        "paused",
        "backup",
        "unknown",
        "SWAP off",
        "r auto 00:08",
    ] {
        assert!(first.contains(label), "missing {label}");
    }
    m.error = "node unavailable".into();
    let stale = text(&m);
    for label in ["STALE", "node unavailable", "backup", "web", "r hold 00:08"] {
        assert!(stale.contains(label), "missing {label}");
    }
    sample.net = Some((data::M, 0.));
    m.push(sample);
    let recovered = text(&m);
    assert!(recovered.contains("r auto 00:08") && recovered.contains("1 MiB/s"));
    assert!(!recovered.contains("STALE") && !recovered.contains("node unavailable"));
}

#[test]
fn cpu_history_tracks_core_ids_and_keeps_missing_samples_distinct_from_zero() {
    let mut m = Model::default();
    let mut s = Sample::new("host", "LINUX");
    s.cores = vec![("2".into(), Some(0.5))];
    s.load = vec![0.];
    m.push(s.clone());
    s.cores.clear();
    s.load.clear();
    m.push(s.clone());
    s.cores = vec![("0".into(), Some(0.95)), ("2".into(), Some(0.))];
    s.load = vec![1.];
    m.push(s);
    let mut canvas = pixel::Canvas::new(960, 540).unwrap();
    let (w, h) = canvas.layout();
    let mut v = View {
        screen: 1,
        ..View::default()
    };
    let scene = ui::build(w, h, &m, &v, "pixel");
    let heat = scene
        .art
        .iter()
        .find_map(|a| match a {
            Art::Heat(h) => Some(h),
            _ => None,
        })
        .unwrap();
    assert_eq!(heat.rows[0], [None, None, Some(95)]);
    assert_eq!(heat.rows[1], [Some(50), None, Some(0)]);
    let load = scene
        .art
        .iter()
        .find_map(|a| match a {
            Art::Plot(p) => Some(p),
            _ => None,
        })
        .unwrap();
    assert_eq!(load.point(0, 5), Some((0., 0.)));
    assert_eq!(load.point(2, 5), None);
    assert_eq!(load.point(4, 5), Some((1., 0.)));
    canvas.draw(&scene);
    assert!(canvas.rgb.contains(&heat.ink(95)));
    v.press('4');
    let scene = ui::build(w, h, &m, &v, "ascii");
    let text = scene
        .buf
        .content
        .iter()
        .map(|c| c.symbol())
        .collect::<String>();
    assert!(text.contains("CPU THREADS") && text.contains("No storage pools visible"));
}

#[test]
fn compact_player_falls_back_when_temperature_and_pools_are_unavailable() {
    let mut m = Model::default();
    let mut sample = Sample::new("lab", "LINUX");
    sample.ram = Some((1., 4.));
    m.push(sample);
    let mut view = View {
        player: true,
        panel: 1,
        ..View::default()
    };
    for labels in [
        ["HOST HISTORY", "RAM  25.0%"],
        ["NETWORK", "DISK I/O"],
        ["GUESTS", "DISK I/O"],
    ] {
        let scene = ui::build(80, 24, &m, &view, "ascii");
        let frame = glyph::render(scene, "ascii", "plain");
        let text = frame.content.iter().map(|c| c.symbol()).collect::<String>();
        for label in labels {
            assert!(text.contains(label), "missing {label}");
        }
        view.advance();
    }
}

#[test]
fn player_panels_rotate_without_changing_dashboard_or_clip_slot() {
    let m = Model::demo(Duration::from_secs(1));
    for (w, h) in [
        (72, 20),
        (80, 24),
        (96, 28),
        (118, 38),
        (144, 42),
        (152, 44),
        (196, 58),
    ] {
        let mut v = View {
            player: true,
            rotate: true,
            motion: ui::PRISM,
            screen: 2,
            page: 3,
            ..View::default()
        };
        let slot = ui::build(w, h, &m, &v, "pixel").player_slot.unwrap();
        for (i, label) in ["MEMORY", "CPU THREADS", "DISK I/O", "STORAGE"]
            .iter()
            .enumerate()
        {
            let scene = ui::build(w, h, &m, &v, "ascii").with_countdown(12);
            let r = scene.player_slot.unwrap();
            assert_eq!((r.x, r.y, r.w, r.h), (slot.x, slot.y, slot.w, slot.h));
            let frame = glyph::render(scene, "ascii", "truecolor");
            let text = frame
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>();
            assert!(text.contains(label), "{w}x{h} {label}");
            assert!(text.contains("r auto 00:12"));
            if w >= 112 {
                assert!(text.contains(&format!("> {}", ui::VIEWS[(i + 1) % ui::GPU])));
            }
            assert!(v.player && v.screen == 2 && v.page == 3 && v.panel == i);
            v.advance();
        }
        assert_eq!(v.panel, 0);
        v.press('4');
        assert!(v.player && v.panel == 3 && v.screen == 2);
        v.press('n');
        assert_eq!((v.panel_page, v.page), (1, 3));
        v.press(' ');
        let scene = ui::build(w, h, &m, &v, "ascii").with_countdown(7);
        let text = scene
            .buf
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(text.contains("r hold 00:07"));
    }
}

#[test]
fn left_wipe_does_not_replace_video_pixels() {
    let now = Instant::now();
    let mut wipe = motion::Wipe::default();
    wipe.begin(&[0; 1024], now);
    wipe.limit(29);
    for dt in [0, 120, 240, 380] {
        let mut pixels = [1; 1024];
        wipe.apply(&mut pixels, 64, now + Duration::from_millis(dt));
        assert!(
            pixels
                .chunks_exact(64)
                .all(|row| row[29..].iter().all(|&p| p == 1))
        );
        if dt == 0 {
            assert_eq!(pixels[28], 0);
        }
    }
}

#[test]
fn prism_animates_without_new_metrics_and_preserves_labels() {
    let m = Model::demo(Duration::from_secs(1));
    let mut v = View {
        motion: 1,
        ..Default::default()
    };
    v.press('x');
    assert_eq!(v.motion, ui::PRISM);
    let mut stage = motion::Stage::new(Duration::from_secs(1));
    let t = Instant::now();
    stage.update(ui::build(144, 40, &m, &v, "braille"), false, t);
    let mut canvas = pixel::Canvas::new(960, 540).unwrap();
    let a = stage.frame(t);
    let b = stage.frame(t + Duration::from_millis(240));
    assert_eq!(a.buf, b.buf);
    canvas.draw(&a);
    let first = canvas.rgb.clone();
    canvas.draw(&b);
    assert!(
        first
            .iter()
            .zip(&canvas.rgb)
            .filter(|(a, b)| a != b)
            .count()
            > 10000
    );
    let a = glyph::render(a, "braille", "truecolor");
    let b = glyph::render(b, "braille", "truecolor");
    assert!(
        a.content
            .iter()
            .zip(&b.content)
            .filter(|(a, b)| a.fg != b.fg)
            .count()
            > 100
    );
    v.press('x');
    assert_eq!(v.motion, 1);
    v.press('a');
    v.press('a');
    assert_eq!(v.motion, ui::PRISM);
    v.press('a');
    assert_eq!(v.motion, 0);
    assert!(Args::try_parse_from(["app", "--motion", "prism"]).is_ok());
}
