//! Exercise the shipped executable with synthetic data and a disposable settings directory.
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

const EXE: &str = env!("CARGO_BIN_EXE_halftone");

#[cfg(target_os = "linux")]
#[path = "cli/terminal.rs"]
mod terminal;

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "halftone-cli-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn demo() -> Command {
    let mut cmd = Command::new(EXE);
    cmd.args(["--demo", "--no-config"]);
    cmd
}

fn stdout(cmd: &mut Command) -> String {
    let result = cmd.output().unwrap();
    assert!(
        result.status.success(),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap()
}

fn pack(path: &Path) {
    // Two long single-frame clips keep keyboard tests independent of playback speed.
    let mut bytes = b"HTL1\x02\x01\xff\x01\xff".to_vec();
    let mut enc = png::Encoder::new(&mut bytes, 320, 640);
    enc.set_color(png::ColorType::Grayscale);
    enc.set_depth(png::BitDepth::Eight);
    let mut pixels = vec![8; 320 * 640];
    pixels[320 * 320..].fill(26);
    enc.write_header()
        .unwrap()
        .write_image_data(&pixels)
        .unwrap();
    fs::write(path, bytes).unwrap();
}

#[test]
fn redirected_dashboard_has_four_pages_and_a_wrapping_countdown() {
    for (view, heading, next) in [
        ("overview", "MEMORY", "compute"),
        ("compute", "LOAD 1m", "flow"),
        ("flow", "DISK I/O", "inventory"),
        ("inventory", "GUESTS", "overview"),
    ] {
        let page = stdout(demo().args([
            "--view", view, "--rotate", "12", "--width", "152", "--height", "42",
        ]));
        assert!(page.is_ascii() && !page.contains('\x1b'));
        assert_eq!(page.lines().count(), 42);
        assert!(page.lines().all(|line| line.len() == 152));
        assert!(page.contains(heading) && page.contains(&format!("1-4 {view}")));
        assert!(page.contains(&format!("r auto 00:12 > {next}")));
    }
}

#[test]
fn snapshots_ignore_interactive_settings_and_handle_small_terminals() {
    let tmp = Scratch::new();
    let path = tmp.0.join("prefs.json");
    fs::write(&path, b"leave this file alone").unwrap();
    let page = stdout(
        Command::new(EXE)
            .args([
                "--demo", "--once", "--width", "71", "--height", "20", "--config",
            ])
            .arg(&path),
    );
    assert!(page.contains("resize to 72 x 20"));
    assert_eq!(fs::read(&path).unwrap(), b"leave this file alone");
}

#[test]
fn invalid_dimensions_and_sample_intervals_fail_before_rendering() {
    for args in [
        ["--width", "0"],
        ["--height", "513"],
        ["--interval", "0.49"],
        ["--interval", "NaN"],
        ["--interval", "301"],
        ["--display", "fb"],
    ] {
        let r = demo().arg("--once").args(args).output().unwrap();
        assert_eq!(r.status.code(), Some(1), "{args:?}");
        assert!(!r.stderr.is_empty() && r.stdout.is_empty());
    }
}

#[test]
fn player_uses_local_pack_and_reports_invalid_input() {
    let tmp = Scratch::new();
    let file = tmp.0.join("sample.loops");
    let mut cmd = demo();
    cmd.args(["--once", "--width", "152", "--height", "42", "--loops"])
        .arg(&file);
    pack(&file);
    let page = stdout(&mut cmd);
    for key in ["LOOP  01 / 02", "sample", "Up/Dn panel", "<> clip"] {
        assert!(page.contains(key), "{key}");
    }
    fs::write(&file, b"HTL1\x02").unwrap();
    let r = cmd.output().unwrap();
    assert_eq!(r.status.code(), Some(1));
    assert!(r.stdout.is_empty() && !r.stderr.is_empty());
}

#[test]
fn benchmark_runs_the_player_and_counts_rotations_without_a_display() {
    let tmp = Scratch::new();
    let file = tmp.0.join("sample.loops");
    pack(&file);
    let report = stdout(
        demo()
            .args([
                "--benchmark",
                "--width",
                "640",
                "--height",
                "400",
                "--rotate",
                "5",
                "--motion",
                "prism",
                "--fps",
                "25",
                "--loops",
            ])
            .arg(&file),
    );
    // The 500 timed frames span [0, 20s), so the switches are at 5s, 10s and 15s.
    assert!(
        report.contains("640x400 / prism / player / 3 switches"),
        "{report}"
    );
    assert!(report.contains("500 frames / 25 fps target"));
    assert!(report.contains("over 40.00 ms"));
}

#[test]
fn pixel_output_contains_distinct_charts_at_minimum_resolution() {
    let tmp = Scratch::new();
    let file = tmp.0.join("frame.png");
    let render = |view: &str| {
        stdout(
            demo()
                .args(["--width", "640", "--height", "400", "--view", view, "--png"])
                .arg(&file),
        );
        let decoder = png::Decoder::new(std::io::Cursor::new(fs::read(&file).unwrap()));
        let mut reader = decoder.read_info().unwrap();
        let mut data = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut data).unwrap();
        assert_eq!(
            (info.width, info.height, info.color_type),
            (640, 400, png::ColorType::Rgb)
        );
        data
    };
    let inventory = render("inventory");
    for other in ["overview", "flow"] {
        let pixels = render(other);
        let changed = inventory
            .chunks_exact(3)
            .zip(pixels.chunks_exact(3))
            .filter(|(a, b)| a != b)
            .count();
        assert!(changed > 640 * 400 / 20, "inventory looks like {other}");
    }
}
