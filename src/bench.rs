//! Repeatable CPU-side timings, including layout, transitions and clip rendering.
//! No live data, terminal writes, display access, or user preference changes.
use crate::{Args, Model, data, loops, motion, pixel, rotation, settings, ui};
use anyhow::Result;
use std::time::{Duration, Instant};

pub fn run(args: &Args, interval: Duration) -> Result<()> {
    const WARMUP: usize = 25;
    const FRAMES: usize = 500;
    let (width, height) = (args.width.unwrap_or(2560), args.height.unwrap_or(1440));
    let mut canvas = pixel::Canvas::new(width, height)?;
    let (w, h) = canvas.layout();
    let (prefs, _) = settings::Store::load(args, true);
    let mut view = prefs.view;
    let fps = args.fps.unwrap_or(25);
    let mut player = args.loops.as_deref().map(loops::Player::open).transpose()?;
    let mut model = Model::demo(interval);
    view.sync_gpus(&model, args.no_gpu);
    let mut stage = motion::Stage::new(interval);
    let mut wipe = motion::Wipe::default();
    let mut clock = rotation::Rotation::new(prefs.seconds);
    let start = Instant::now();
    let mut sample_due = start + interval;
    let mut sample = data::HISTORY;
    let mut switches = 0;
    let mut timings = Vec::with_capacity(FRAMES);
    for i in 0..WARMUP + FRAMES {
        let now = start + Duration::from_secs_f64(i as f64 / fps as f64);
        let mark = Instant::now();
        let refresh = now >= sample_due;
        if refresh {
            let mut s = data::demo(sample);
            s.at = now;
            model.push(s);
            sample += 1;
            sample_due += interval;
        }
        let change = clock.tick(now, view.rotate && i >= WARMUP);
        if change {
            view.advance();
            switches += 1;
        }
        if let Some(p) = player.as_mut() {
            p.tick(now, true);
        }
        if i == 0 || refresh || change {
            let scene = ui::build(w, h, &model, &view, "pixel");
            if change && view.motion > 0 {
                wipe.begin(&canvas.rgb, now);
                if view.player {
                    wipe.limit(canvas.player_edge(&scene));
                }
            }
            stage.update(scene, view.motion > 0 && !change, now);
        }
        let scene = stage
            .frame(now)
            .with_countdown(clock.seconds())
            .with_player(player.as_ref(), &view);
        canvas.draw(&scene);
        wipe.apply(&mut canvas.rgb, width, now);
        std::hint::black_box(&canvas.rgb);
        if i >= WARMUP {
            timings.push(mark.elapsed().as_secs_f64() * 1000.);
        }
    }
    let budget = 1000. / fps as f64;
    timings.sort_by(f64::total_cmp);
    let percentile = |p: usize| timings[(FRAMES * p).div_ceil(100) - 1];
    let over = timings.iter().filter(|&&ms| ms > budget).count();
    println!(
        "HALFTONE v{} / offline render / {width}x{height} / {} / {} / {switches} switches",
        env!("CARGO_PKG_VERSION"),
        ui::MOTIONS[view.motion],
        if view.player { "player" } else { "dashboard" }
    );
    println!(
        "{FRAMES} frames / {fps} fps target / mean {:.2} ms / p50 {:.2} / p95 {:.2} / p99 {:.2} / max {:.2} / over {:.2} ms {over}",
        timings.iter().sum::<f64>() / FRAMES as f64,
        percentile(50),
        percentile(95),
        percentile(99),
        percentile(100),
        budget
    );
    Ok(())
}
