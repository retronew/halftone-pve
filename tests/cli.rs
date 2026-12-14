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
    for row in pixels.chunks_exact_mut(320).take(320) {
        row[..80].fill(0);
        row[240..].fill(32);
    }
    pixels[320 * 320..].fill(26);
    enc.write_header()
        .unwrap()
        .write_image_data(&pixels)
        .unwrap();
    fs::write(path, bytes).unwrap();
}

#[test]
fn remote_startup_distinguishes_configuration_errors_from_connection_failure() {
    let dir = Scratch::new();
    let token = dir.0.join("token");
    let ca = dir.0.join("ca.pem");
    // Port zero cannot designate a running service. Never use the caller's PVE settings.
    let mut cmd = Command::new(EXE);
    cmd.args(["--once", "--url", "https://127.0.0.1:0", "--node", "lab-1"])
        .env_remove("PVE_TOKEN");
    let check = |cmd: &mut Command, expected: &str| {
        let out = cmd.output().unwrap();
        assert_eq!(out.status.code(), Some(1));
        let message = String::from_utf8(out.stderr).unwrap();
        assert!(
            out.stdout.is_empty() && message.contains(expected),
            "{message}"
        );
        assert!(!message.contains("fixture-only"));
    };
    check(&mut cmd, "Set --token-file");
    cmd.arg("--token-file").arg(&token);
    check(&mut cmd, "Cannot read token file");
    fs::write(&token, "fixture-only").unwrap();
    check(&mut cmd, "Expected user@realm");
    fs::write(&token, "test@lab!sample=fixture-only\n").unwrap();
    check(&mut cmd, "HTTPS connection failed");
    cmd.arg("--ca").arg(&ca);
    check(&mut cmd, "Cannot read CA file");
    fs::write(ca, "invalid certificate").unwrap();
    check(&mut cmd, "Invalid PEM certificate");
}

#[cfg(target_os = "linux")]
#[test]
fn local_snapshot_samples_linux_counters_and_marks_absent_devices() {
    // The local source runs pvesh automatically on PVE. Keep this test host-only.
    if Path::new("/usr/bin/pvesh").is_file() {
        return;
    }
    let mut cmd = Command::new(EXE);
    cmd.args(["--once", "--no-config", "--width", "152", "--height", "42"]);
    let page = stdout(&mut cmd);
    for label in ["LINUX", "CPU THREADS", "NETWORK", "/ root"] {
        assert!(page.contains(label), "missing {label}");
    }
    let page = stdout(cmd.args(["--iface", "lo", "--disk", "absent-test-disk", "--no-gpu"]));
    assert!(page.contains("1-4 overview") && !page.contains("hide VM"));
    assert_eq!(page.matches("No matching device").count(), 1);
    assert!(!page.contains("Waiting for counters"));
    assert!(page.contains("peak ") && page.contains("   lo"));
}

#[test]
fn diagnostic_commands_work_without_a_terminal_or_data_source() {
    let probe = stdout(Command::new(EXE).arg("--probe"));
    if cfg!(target_os = "linux") {
        assert!(probe.contains("Use --display tty") && probe.contains("local Linux text console"));
    } else {
        assert!(probe.contains("This OS supports --display tty"));
    }
    let license = stdout(Command::new(EXE).arg("--font-license"));
    assert_eq!(license, include_str!("../assets/OFL.txt"));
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
            "--no-gpu", "--view", view, "--rotate", "12", "--width", "152", "--height", "42",
        ]));
        assert!(page.is_ascii() && !page.contains('\x1b'));
        assert_eq!(page.lines().count(), 42);
        assert!(page.lines().all(|line| line.len() == 152));
        assert!(page.contains(heading) && page.contains(&format!("1-4 {view}")));
        assert!(page.contains(&format!("r auto 00:12 > {next}")));
    }
}

#[test]
fn color_snapshots_use_the_selected_palette_and_reset_every_line() {
    for (color, glyph, prefix) in [
        ("256", "braille", "\x1b[38;5;"),
        ("truecolor", "block", "\x1b[38;2;"),
    ] {
        let page = stdout(demo().env_remove("NO_COLOR").args([
            "--once", "--width", "120", "--height", "32", "--glyphs", glyph, "--color", color,
        ]));
        assert!(page.contains(prefix));
        assert_eq!(page.lines().count(), 32);
        assert!(page.lines().all(|line| line.ends_with("\x1b[0m")));
        let braille = page.contains(|c| ('\u{2800}'..='\u{28ff}').contains(&c));
        assert_eq!(braille, glyph == "braille");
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
    let blocks = stdout(cmd.args([
        "--glyphs", "braille", "--color", "plain", "--motion", "prism",
    ]));
    assert!(blocks.contains('█') && !blocks.contains('\x1b'));
    assert!(!blocks.contains(|c| ('\u{2800}'..='\u{28ff}').contains(&c)));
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

#[test]
fn gpu_snapshots_and_player_use_the_fifth_view_only_with_a_local_source() {
    let mut cmd = demo();
    cmd.args([
        "--view", "gpu", "--width", "152", "--height", "42", "--rotate", "15",
    ]);
    let page = stdout(&mut cmd);
    for key in [
        "1-5 gpu",
        "GPU 1/2",
        "VRAM",
        "POWER",
        "TEMP",
        "r auto 00:15 > gpu 2/2",
    ] {
        assert!(page.contains(key), "{key}");
    }
    let tmp = Scratch::new();
    let path = tmp.0.join("sample.loops");
    pack(&path);
    let player = stdout(cmd.arg("--loops").arg(path));
    assert!(player.contains("1-5 gpu") && player.contains("LOOP  01 / 02"));
    assert!(player.contains("r auto 00:15 > gpu 2/2"));
    assert!(
        !demo()
            .args(["--no-gpu", "--view", "gpu"])
            .output()
            .unwrap()
            .status
            .success()
    );
    assert!(
        !Command::new(EXE)
            .args([
                "--url",
                "https://example.invalid",
                "--node",
                "demo",
                "--view",
                "gpu"
            ])
            .output()
            .unwrap()
            .status
            .success()
    );
}

#[test]
fn gpu_info_is_read_only_and_independent_of_pve_access() {
    let r = Command::new(EXE).arg("--gpu-info").output().unwrap();
    if cfg!(target_os = "linux") {
        assert!(r.status.success() && !r.stdout.is_empty());
    } else {
        assert!(String::from_utf8_lossy(&r.stderr).contains("Linux host"));
    }
}
