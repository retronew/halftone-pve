mod api;
mod bench;
mod data;
#[cfg(target_os = "linux")]
mod fb;
mod glyph;
#[cfg(target_os = "linux")]
mod gpu;
#[cfg(target_os = "linux")]
mod local;
mod loops;
mod motion;
mod pixel;
mod rotation;
mod settings;
mod ui;

#[cfg(target_os = "linux")]
use anyhow::Context;
#[cfg(not(target_os = "linux"))]
use anyhow::bail;
use anyhow::{Result, ensure};
use clap::Parser;
use crossterm::{
    cursor,
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    execute,
    terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen},
};
use data::{Model, Sample};
use ratatui::{
    backend::{Backend, CrosstermBackend},
    buffer::Buffer,
};
use std::{
    io::{self, IsTerminal, Write},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Parser, Clone)]
#[command(
    version,
    about = "HALFTONE / Read-only PVE monitor for Linux consoles and SSH"
)]
struct Args {
    /// Use synthetic data only
    #[arg(long, conflicts_with = "url")]
    demo: bool,
    /// PVE base URL, e.g. https://pve.example:8006
    #[arg(long, requires = "node")]
    url: Option<String>,
    #[arg(long, requires = "url")]
    node: Option<String>,
    /// Read user@realm!id=secret from file, otherwise use PVE_TOKEN
    #[arg(long, requires = "url")]
    token_file: Option<PathBuf>,
    /// Trusted PEM root certificate
    #[arg(long, requires = "url")]
    ca: Option<PathBuf>,
    /// Local NIC, repeat to aggregate
    #[arg(long,conflicts_with_all=["demo","url"])]
    iface: Vec<String>,
    /// Local block device without /dev/, repeat to aggregate
    #[arg(long,conflicts_with_all=["demo","url"])]
    disk: Vec<String>,
    /// Disable GPU detection and keep the four original pages
    #[arg(long)]
    no_gpu: bool,
    /// Override the local VM metrics file (default: /run/halftone/gpu.json)
    #[arg(long, value_name = "FILE", conflicts_with_all = ["no_gpu", "url", "demo"])]
    gpu_feed: Option<PathBuf>,
    /// List local GPU models, drivers and available readings without opening the dashboard
    #[arg(long, conflicts_with_all = ["demo", "url", "no_gpu", "probe", "png", "loops", "font_license"])]
    gpu_info: bool,
    /// Seconds, default 1 locally and 10 remotely
    #[arg(long)]
    interval: Option<f64>,
    /// tty runs in the current terminal, fb draws directly on the current Linux VT
    #[arg(long,default_value="tty",value_parser=["tty","fb"])]
    display: String,
    /// Read the current Linux VT mapping without drawing anything
    #[arg(long)]
    probe: bool,
    /// Print the license for the embedded JetBrains Mono font
    #[arg(long)]
    font_license: bool,
    /// Store interactive display preferences in this file
    #[arg(long, value_name = "FILE", conflicts_with = "no_config")]
    config: Option<PathBuf>,
    /// Use built-in defaults and skip reading or writing preferences
    #[arg(long)]
    no_config: bool,
    /// Palette (default arcade)
    #[arg(long,value_parser=ui::THEME_NAMES)]
    theme: Option<String>,
    /// Default smooth for fb and off for terminals
    #[arg(long,value_parser=ui::MOTIONS)]
    motion: Option<String>,
    /// Animation target in frames/sec, default 24 for fb and 12 for tty
    #[arg(long,value_parser=clap::value_parser!(u32).range(5..=60))]
    fps: Option<u32>,
    /// First dashboard page
    #[arg(long,value_parser=ui::VIEWS)]
    view: Option<String>,
    /// Show a countdown and switch pages every N seconds (r toggles, default 30 s)
    #[arg(long,value_parser=clap::value_parser!(u32).range(5..=3600))]
    rotate: Option<u32>,
    /// Disable rotation without forgetting its interval
    #[arg(long, conflicts_with = "rotate")]
    no_rotate: bool,
    /// Start with a local animation pack. Press e to toggle the player.
    #[arg(long)]
    loops: Option<PathBuf>,
    #[arg(long,value_parser=ui::MODES)]
    mode: Option<String>,
    #[arg(long,default_value="auto",value_parser=["auto","ascii","block","braille"])]
    glyphs: String,
    #[arg(long,default_value="auto",value_parser=["auto","16","256","truecolor","plain"])]
    color: String,
    /// Time 500 offscreen frames with --demo (default 2560x1440, 25 fps)
    #[arg(long,requires="demo",conflicts_with_all=["once","png","probe","font_license","display"])]
    benchmark: bool,
    /// Print a single terminal snapshot
    #[arg(long)]
    once: bool,
    /// Save a pixel preview without accessing a display
    #[arg(long)]
    png: Option<PathBuf>,
    /// Snapshot width in cells or PNG pixels
    #[arg(long)]
    width: Option<usize>,
    #[arg(long)]
    height: Option<usize>,
}
impl Args {
    fn style(&self) -> (&str, &str) {
        let term = std::env::var("TERM").unwrap_or_default();
        let vt = cfg!(target_os = "linux") && term == "linux";
        let depth = match self.color.as_str() {
            "auto" if std::env::var_os("NO_COLOR").is_some() || !io::stdout().is_terminal() => {
                "plain"
            }
            "auto" if vt => "16",
            "auto" if term.contains("256") && std::env::var_os("COLORTERM").is_none() => "256",
            "auto" => "truecolor",
            s => s,
        };
        let glyph = match self.glyphs.as_str() {
            "auto" if depth == "plain" => "ascii",
            "auto" if vt => "block",
            "auto" => "braille",
            "braille" if depth == "plain" => "block",
            s => s,
        };
        (glyph, depth)
    }
}
enum Input {
    Demo(usize),
    Remote(Box<api::Remote>),
    #[cfg(target_os = "linux")]
    Local(Box<local::Local>),
}
impl Input {
    fn new(a: &Args, _once: bool) -> Result<Self> {
        if a.demo {
            return Ok(Self::Demo(data::HISTORY));
        }
        if a.url.is_some() {
            return Ok(Self::Remote(Box::new(api::Remote::new(a)?)));
        }
        #[cfg(target_os = "linux")]
        {
            Ok(Self::Local(Box::new(local::Local::new(a, _once))))
        }
        #[cfg(not(target_os = "linux"))]
        {
            bail!("Use --demo or --url https://HOST:8006 --node NAME on this platform")
        }
    }
    fn sample(&mut self) -> Result<Sample> {
        match self {
            Self::Demo(t) => {
                let s = data::demo(*t);
                *t += 1;
                Ok(s)
            }
            Self::Remote(api) => api.sample(),
            #[cfg(target_os = "linux")]
            Self::Local(l) => l.sample(),
        }
    }
}

fn dimensions() -> (usize, usize) {
    let (w, h) = terminal::size().unwrap_or((120, 36));
    if w == 0 || h == 0 {
        (120, 36)
    } else {
        ((w as usize).min(2048), (h as usize).min(512))
    }
}
fn once(a: &Args, mut input: Input, mut m: Model, view: &ui::View) -> Result<()> {
    if !a.demo {
        if a.url.is_none() {
            input.sample()?;
            thread::sleep(Duration::from_millis(350));
        }
        m.push(input.sample()?);
    }
    let mut view = view.clone();
    view.sync_gpus(&m, a.no_gpu);
    ensure!(
        a.view.as_deref() != Some("gpu") || view.gpu_count > 0,
        "No supported PCI GPU detected"
    );
    let view = &view;
    let player = a.loops.as_deref().map(loops::Player::open).transpose()?;
    let snapshot = |w, h, kind| {
        ui::build(w, h, &m, view, kind)
            .with_countdown(a.rotate.unwrap_or_default().into())
            .with_player(player.as_ref(), view)
    };
    if let Some(file) = &a.png {
        let mut canvas = pixel::Canvas::new(a.width.unwrap_or(1920), a.height.unwrap_or(1080))?;
        let (w, h) = canvas.layout();
        canvas.draw(&snapshot(w, h, "pixel"));
        return canvas.png(file);
    }
    let (w, h) = dimensions();
    let (w, h) = (a.width.unwrap_or(w), a.height.unwrap_or(h));
    ensure!(
        (1..=2048).contains(&w) && (1..=512).contains(&h),
        "Invalid snapshot dimensions"
    );
    let (glyph, depth) = a.style();
    let buffer = glyph::render(snapshot(w, h, glyph), glyph, depth);
    let mut out = io::BufWriter::new(io::stdout().lock());
    for row in buffer.content.chunks(w) {
        let mut last = None;
        for cell in row {
            if depth != "plain" && last != Some((cell.fg, cell.bg)) {
                use crossterm::style::{SetBackgroundColor, SetForegroundColor};
                write!(
                    out,
                    "{}{}",
                    SetForegroundColor(cell.fg.into()),
                    SetBackgroundColor(cell.bg.into())
                )?;
                last = Some((cell.fg, cell.bg));
            }
            write!(out, "{}", cell.symbol())?;
        }
        if depth != "plain" {
            write!(out, "\x1b[0m")?
        }
        writeln!(out)?;
    }
    out.flush()?;
    Ok(())
}

struct TermGuard {
    alternate: bool,
}
impl TermGuard {
    fn init() -> Result<Self> {
        terminal::enable_raw_mode()?;
        let guard = Self {
            alternate: std::env::var("TERM").unwrap_or_default() != "linux",
        };
        if guard.alternate {
            execute!(io::stdout(), EnterAlternateScreen)?;
        }
        execute!(
            io::stdout(),
            cursor::Hide,
            Clear(ClearType::All),
            cursor::MoveTo(0, 0)
        )?;
        Ok(guard)
    }
}
impl Drop for TermGuard {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), crossterm::style::ResetColor, cursor::Show);
        if self.alternate {
            let _ = execute!(io::stdout(), LeaveAlternateScreen);
        } else {
            let _ = execute!(io::stdout(), Clear(ClearType::All), cursor::MoveTo(0, 0));
        }
        let _ = terminal::disable_raw_mode();
    }
}

fn interactive(
    a: &Args,
    mut input: Input,
    mut m: Model,
    mut prefs: settings::Preferences,
    mut store: settings::Store,
    dt: Duration,
) -> Result<()> {
    ensure!(
        io::stdin().is_terminal() && io::stdout().is_terminal(),
        "Use a terminal or --once"
    );
    let stop = Arc::new(AtomicBool::new(false));
    #[cfg(unix)]
    for sig in [libc::SIGTERM, libc::SIGHUP, libc::SIGINT, libc::SIGQUIT] {
        signal_hook::flag::register(sig, stop.clone())?;
    }
    #[cfg(target_os = "linux")]
    let mut display = if a.display == "fb" {
        Some(fb::Display::new().context("Pixel mode unavailable. Use --display tty")?)
    } else {
        None
    };
    #[cfg(not(target_os = "linux"))]
    ensure!(a.display != "fb", "fbdev requires Linux");
    let mut player = a.loops.as_deref().map(loops::Player::open).transpose()?;
    let mut previous_frame = None;
    let guard = TermGuard::init()?;
    // Drop the graphics guard first so the VT is back in text mode before cleanup.
    #[cfg(target_os = "linux")]
    let mut display = display.take();
    let (tx, rx) = mpsc::sync_channel(2);
    let demo = a.demo;
    thread::spawn(move || {
        if demo {
            thread::sleep(dt);
        }
        loop {
            let now = Instant::now();
            if tx.send(input.sample()).is_err() {
                break;
            }
            thread::sleep(
                dt.saturating_sub(now.elapsed())
                    .max(Duration::from_millis(50)),
            );
        }
    });
    let (glyph, depth) = a.style();
    let mut backend = CrosstermBackend::new(io::BufWriter::new(io::stdout()));
    let mut prev: Option<Buffer> = None;
    let mut frozen = None;
    let mut view = prefs.view.clone();
    let mut save_after = None;
    let fps = prefs.fps;
    let period = Duration::from_secs_f64(1. / fps as f64);
    let mut rotation = rotation::Rotation::new(prefs.seconds);
    let mut panels = rotation::Rotation::new(prefs.seconds);
    let mut last_seconds = None;
    let mut stage = motion::Stage::new(dt);
    let mut wipe = motion::Wipe::default();
    let mut deadline = Instant::now();
    let mut dirty = true;
    let mut reset = true;
    let mut transition = false;
    let mut active = false;
    while !stop.load(Ordering::Relaxed) {
        for msg in rx.try_iter() {
            match msg {
                Ok(s) => m.push(s),
                Err(e) => m.error = data::clean(&e.to_string()),
            }
            if !view.paused {
                dirty = true;
            }
        }
        let now = Instant::now();
        if save_after.is_some_and(|when| now >= when) {
            store.save(&prefs);
            save_after = None;
        }
        view.sync_gpus(frozen.as_ref().unwrap_or(&m), a.no_gpu);
        let running =
            view.rotate && !view.paused && !view.help && m.error.is_empty() && m.current.is_some();
        // Only one timer runs. Entering the player parks the full dashboard in place.
        let page_due = rotation.tick(now, running && !view.player);
        let panel_due = panels.tick(now, running && view.player);
        if page_due || panel_due {
            view.advance();
            transition = true;
            reset = true;
            dirty = true;
        }
        // Never restart chart interpolation just to change the footer, even with a
        // slow API interval or motion disabled.
        let seconds = view.rotate.then(|| {
            if view.player {
                panels.seconds()
            } else {
                rotation.seconds()
            }
        });
        if let Some(p) = player.as_mut() {
            p.tick(now, !view.paused && !view.help && m.current.is_some())
        }
        let clip_frame = player.as_ref().map(loops::Player::frame);
        if dirty
            || seconds != last_seconds
            || (active || clip_frame != previous_frame) && now >= deadline
        {
            let model = frozen.as_ref().unwrap_or(&m);
            let animate = view.motion > 0
                && !view.paused
                && model.error.is_empty()
                && model.current.is_some();
            if !animate {
                wipe = motion::Wipe::default()
            }
            if dirty {
                let (layout, kind) = (dimensions(), glyph);
                #[cfg(target_os = "linux")]
                let (layout, kind) = if let Some(fb) = &display {
                    (fb.canvas.layout(), "pixel")
                } else {
                    (layout, kind)
                };
                let mut scene = ui::build(layout.0, layout.1, model, &view, kind);
                #[cfg(target_os = "linux")]
                if transition
                    && animate
                    && let Some(fb) = &display
                {
                    wipe.begin(&fb.canvas.rgb, now);
                    if view.player && !view.help {
                        wipe.limit(fb.canvas.player_edge(&scene));
                    }
                }
                if !animate || view.help {
                    scene.glow = None
                }
                stage.update(scene, animate && !view.help && !reset && !transition, now);
                reset = false;
                transition = false;
            }
            let scene = stage
                .frame(now)
                .with_countdown(seconds.unwrap_or_default())
                .with_player(player.as_ref(), &view);
            previous_frame = clip_frame;
            last_seconds = seconds;
            if a.display == "tty" {
                let w = scene.buf.area.width as usize;
                let frame = glyph::render(scene, glyph, depth);
                if let Some(ref old) = prev
                    && old.area == frame.area
                {
                    backend.draw(old.diff(&frame).into_iter())?;
                } else {
                    backend.clear()?;
                    backend.draw(
                        frame
                            .content
                            .iter()
                            .enumerate()
                            .map(|(i, cell)| ((i % w) as u16, (i / w) as u16, cell)),
                    )?;
                }
                Backend::flush(&mut backend)?;
                prev = Some(frame);
            } else {
                #[cfg(target_os = "linux")]
                if let Some(fb) = &mut display {
                    fb.canvas.draw(&scene);
                    wipe.apply(&mut fb.canvas.rgb, fb.canvas.w, now);
                    fb.show()?;
                }
            }
            // Skip late frames. Never build a backlog of work after a slow write.
            active =
                animate && (wipe.active() || !view.help && (view.motion >= 2 || stage.active(now)));
            deadline = if now < deadline || now.duration_since(deadline) >= period {
                now + period
            } else {
                deadline + period
            };
            dirty = false;
        }
        let wait = if active || clip_frame != previous_frame {
            deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(50))
        } else if let Some(p) = &player
            && !view.paused
            && !view.help
            && m.current.is_some()
        {
            (now + p.until_change())
                .max(deadline)
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(50))
        } else {
            Duration::from_millis(50)
        };
        if !event::poll(wait)? {
            continue;
        }
        match event::read()? {
            Event::Resize(_, _) => {
                prev = None;
                reset = true;
                dirty = true
            }
            Event::Key(k) if k.kind != KeyEventKind::Release => {
                if view.help && k.code == KeyCode::Esc {
                    view.help = false;
                    dirty = true;
                    transition = true;
                    reset = true;
                    continue;
                }
                if k.code == KeyCode::Esc && !view.player
                    || k.code == KeyCode::Char('q')
                    || (k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c'))
                {
                    break;
                }
                let c = match k.code {
                    KeyCode::Esc => 'e',
                    KeyCode::Char('T') => 'T',
                    KeyCode::Char(c) => c.to_ascii_lowercase(),
                    KeyCode::Tab | KeyCode::Right => '>',
                    KeyCode::BackTab | KeyCode::Left => '<',
                    KeyCode::Up => '↑',
                    KeyCode::Down => '↓',
                    _ => continue,
                };
                if c == '5' && view.gpu_count == 0 || c == 'g' && !view.can_toggle_guest() {
                    continue;
                }
                let old = view.clone();
                view.missing = false;
                if c == 'e' {
                    view.help = false;
                    if view.player {
                        view.player = false;
                    } else {
                        let path = a.loops.clone().or_else(loops::Player::discover);
                        player = path.and_then(|path| loops::Player::open(&path).ok());
                        view.player = player.is_some();
                        view.missing = player.is_none();
                    }
                } else if view.player && matches!(c, '<' | '>') {
                    if view.help {
                        continue;
                    }
                    if let Some(p) = &mut player {
                        p.step(c == '<');
                    }
                    dirty = true;
                    reset = true;
                } else {
                    view.press(c);
                }
                if !view.player {
                    player = None;
                }
                if c == ' ' {
                    frozen = view.paused.then(|| m.clone());
                }
                if matches!(
                    c,
                    't' | 'T' | 'd' | 'a' | 'x' | 'r' | 's' | 'c' | 'g' | '1'..='5' | '<' | '>'
                ) {
                    prefs.remember(&view, c);
                    save_after = Some(Instant::now() + Duration::from_millis(500));
                }
                if old != view {
                    if old.screen != view.screen
                        || old.rotate != view.rotate
                        || view.screen == ui::GPU && view.gpu_count > 1 && old.page != view.page
                    {
                        rotation.reset();
                    }
                    if old.panel != view.panel
                        || old.rotate != view.rotate
                        || view.panel == ui::GPU
                            && view.gpu_count > 1
                            && old.panel_page != view.panel_page
                    {
                        panels.reset();
                    }
                    transition = old.player != view.player
                        || old.panel != view.panel
                        || old.screen != view.screen
                        || old.help != view.help
                        || old.theme != view.theme
                        || old.mode != view.mode;
                    reset = true;
                    dirty = true;
                }
            }
            _ => {}
        }
    }
    #[cfg(target_os = "linux")]
    drop(display);
    drop(guard);
    store.save(&prefs);
    store.report();
    Ok(())
}

fn run() -> Result<()> {
    let args = Args::parse();
    if args.gpu_info {
        #[cfg(target_os = "linux")]
        {
            gpu::report(args.gpu_feed);
            return Ok(());
        }
        #[cfg(not(target_os = "linux"))]
        bail!("GPU detection requires the Linux host");
    }
    ensure!(
        args.view.as_deref() != Some("gpu") || (!args.no_gpu && args.url.is_none()),
        "GPU view requires local GPU detection or --demo"
    );
    if args.font_license {
        print!("{}", include_str!("../assets/OFL.txt"));
        return Ok(());
    }
    if args.probe {
        #[cfg(target_os = "linux")]
        fb::probe();
        #[cfg(not(target_os = "linux"))]
        println!("Run --probe on the local Linux console. This OS supports --display tty.");
        return Ok(());
    }
    let secs = args
        .interval
        .unwrap_or(if args.url.is_some() { 10. } else { 1. });
    ensure!(
        (0.5..=300.).contains(&secs),
        "--interval range is 0.5 to 300 seconds"
    );
    let dt = Duration::from_secs_f64(secs);
    if args.benchmark {
        return bench::run(&args, dt);
    }
    let snap = args.once || args.png.is_some() || !io::stdout().is_terminal();
    ensure!(
        args.display != "fb" || !snap,
        "Use --display fb from a foreground console, without --once or --png"
    );
    ensure!(
        snap || (args.width.is_none() && args.height.is_none()),
        "Use --width/--height with --once or --png"
    );
    let source = Input::new(&args, snap)?;
    let model = if args.demo {
        Model::demo(dt)
    } else {
        Model::default()
    };
    let (prefs, store) = settings::Store::load(&args, snap);
    if snap {
        once(&args, source, model, &prefs.view)
    } else {
        interactive(&args, source, model, prefs, store, dt)
    }
}
fn main() {
    if let Err(e) = run() {
        eprintln!("HALFTONE / {e:#}");
        std::process::exit(1)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layouts() {
        let m = Model::demo(Duration::from_secs(1));
        for (w, h) in [
            (40, 12),
            (72, 20),
            (80, 24),
            (96, 32),
            (106, 36),
            (122, 39),
            (144, 46),
            (196, 56),
            (240, 72),
        ] {
            for glyph in ["braille", "block", "ascii"] {
                let b = glyph::render(
                    ui::build(w, h, &m, &ui::View::default(), glyph),
                    glyph,
                    "truecolor",
                );
                let text = b.content.iter().map(|c| c.symbol()).collect::<String>();
                if w >= 72 {
                    for name in [
                        "DEMO",
                        "MEMORY",
                        "CPU",
                        "DISK I/O",
                        "NETWORK",
                        "STORAGE",
                        "GUESTS",
                        "render-01",
                    ] {
                        assert!(text.contains(name), "{w}x{h} {glyph} missing {name}");
                    }
                }
                assert_eq!(b.content.len(), w * h);
                if glyph == "ascii" {
                    assert!(text.is_ascii());
                }
            }
        }
    }
    #[test]
    fn history() {
        let mut m = Model::demo(Duration::from_secs(1));
        m.push(data::demo(121));
        assert_eq!(m.points.len(), 121);
        let mut v = ui::View::default();
        for c in "tdsn ".chars() {
            v.press(c)
        }
        assert!(v.paused && v.mem_sort && v.theme == 1 && v.page == 1 && v.mode == 1);
    }
}
#[cfg(test)]
mod motion_tests;
