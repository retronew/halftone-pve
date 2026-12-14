//! Linux PCI inventory and read-only sensors. Never change a device's driver.
use crate::data::{Gpu, GpuMetrics, M, Pair, clean, num};
use serde_json::Value;
use std::{
    fs,
    io::Read,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

fn read(p: impl AsRef<Path>) -> String {
    fs::read_to_string(p).unwrap_or_default().trim().to_owned()
}
fn value(s: &str) -> Option<f64> {
    s.trim()
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n >= 0.)
}
fn percent(n: Option<f64>) -> Option<f64> {
    n.filter(|x| *x <= 100.)
}
fn memory(used: Option<f64>, total: Option<f64>, unit: f64) -> Pair {
    used.zip(total)
        .filter(|(u, t)| *t > 0. && u <= t && (t * unit).is_finite())
        .map(|(u, t)| (u * unit, t * unit))
}

// Both programs have a small, finite output. Stop slow helpers and bound the pipe.
fn output(path: &str, args: &[&str]) -> Option<String> {
    let mut child = Command::new(path)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let pipe = child.stdout.take()?;
    let reader = thread::spawn(move || {
        let mut data = String::new();
        pipe.take(512 * 1024).read_to_string(&mut data).ok()?;
        Some(data)
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return reader.join().ok()?,
            Ok(Some(_)) => return None,
            Ok(None) if start.elapsed() < Duration::from_secs(2) => {
                thread::sleep(Duration::from_millis(20))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

fn pci_name(list: &str, pci: &str, vendor: &str, id: &str) -> String {
    let Some(name) = list
        .lines()
        .find_map(|l| l.strip_prefix(pci)?.split_once(": ").map(|v| v.1))
    else {
        return format!("{vendor} {id}");
    };
    let name = name.split(" (rev ").next().unwrap_or(name);
    let name = name
        .replace("NVIDIA Corporation ", "NVIDIA ")
        .replace("Advanced Micro Devices, Inc. [AMD/ATI] ", "AMD ")
        .replace("Intel Corporation ", "Intel ");
    if let Some((_, model)) = name.split_once('[')
        && let Some(model) = model.strip_suffix(']')
        && !model.contains('[')
    {
        return clean(&format!("{vendor} {model}"));
    }
    clean(&name)
}
fn discover(root: &Path, names: &str) -> Vec<Gpu> {
    let mut gpus = vec![];
    for d in fs::read_dir(root).into_iter().flatten().flatten() {
        let path = d.path();
        if !read(path.join("class")).starts_with("0x03") {
            continue;
        }
        let vendor = match read(path.join("vendor")).as_str() {
            "0x10de" => "NVIDIA",
            "0x1002" => "AMD",
            "0x8086" => "Intel",
            _ => continue,
        };
        let pci = d.file_name().to_string_lossy().into_owned();
        let driver = fs::read_link(path.join("driver"))
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "unbound".into());
        let name = pci_name(names, &pci, vendor, &read(path.join("device")));
        gpus.push(Gpu {
            pci,
            name,
            driver,
            ..Default::default()
        });
    }
    // Prefer directly monitored cards. Ordering must not jump with changing utilization.
    gpus.sort_by(|a, b| {
        (a.passthrough(), a.driver == "unbound", &a.pci).cmp(&(
            b.passthrough(),
            b.driver == "unbound",
            &b.pci,
        ))
    });
    gpus
}

fn sysfs(path: &Path) -> GpuMetrics {
    let get = |attr: &str| value(&read(path.join(attr)));
    let mut m = GpuMetrics {
        load: percent(get("gpu_busy_percent")),
        memory: memory(get("mem_info_vram_used"), get("mem_info_vram_total"), 1.),
        core_mhz: get("tile0/gt0/freq0/act_freq").or_else(|| get("tile0/gt0/freq0/cur_freq")),
        ..Default::default()
    };
    if m.core_mhz.is_none() {
        for card in fs::read_dir(path.join("drm"))
            .into_iter()
            .flatten()
            .flatten()
        {
            if card.file_name().to_string_lossy().starts_with("card") {
                m.core_mhz = [
                    "gt/gt0/rps_act_freq_mhz",
                    "gt_act_freq_mhz",
                    "gt_cur_freq_mhz",
                ]
                .iter()
                .find_map(|f| value(&read(card.path().join(f))));
                if m.core_mhz.is_some() {
                    break;
                }
            }
        }
    }
    for hw in fs::read_dir(path.join("hwmon"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let get = |attr: &str| value(&read(hw.path().join(attr)));
        m.temp = m
            .temp
            .or_else(|| get("temp1_input").map(|x| x / 1000.).filter(|t| *t < 200.));
        m.watts = m.watts.or_else(|| {
            get("power1_average")
                .or_else(|| get("power1_input"))
                .map(|v| v / 1e6)
        });
        m.limit = m
            .limit
            .or_else(|| get("power1_cap").filter(|v| *v > 0.).map(|v| v / 1e6));
        m.fan_rpm = m.fan_rpm.or_else(|| get("fan1_input"));
        m.core_mhz = m.core_mhz.or_else(|| get("freq1_input").map(|v| v / 1e6));
        m.memory_mhz = m.memory_mhz.or_else(|| get("freq2_input").map(|v| v / 1e6));
    }
    m
}

const FIELDS: &str = "pci.bus_id,name,utilization.gpu,memory.used,memory.total,temperature.gpu,power.draw,power.limit,clocks.current.graphics,clocks.current.memory,fan.speed";
fn nvidia(csv: &str, cards: &mut [Gpu]) {
    for row in csv.lines() {
        let f: Vec<_> = row.split(',').map(str::trim).collect();
        if !matches!(f.len(), 11 | 13) {
            continue;
        }
        // nvidia-smi uses eight domain digits. Linux sysfs uses at least four.
        let Some((domain, slot)) = f[0].split_once(':') else {
            continue;
        };
        let Ok(domain) = u32::from_str_radix(domain, 16) else {
            continue;
        };
        let bus = format!("{domain:04x}:{slot}");
        let Some(gpu) = cards
            .iter_mut()
            .find(|g| g.driver == "nvidia" && g.pci.eq_ignore_ascii_case(&bus))
        else {
            continue;
        };
        let n = |i: usize| f.get(i).and_then(|s| value(s));
        if !f[1].is_empty() {
            gpu.name = clean(f[1]);
        }
        gpu.metrics = GpuMetrics {
            load: percent(n(2)),
            memory: memory(n(3), n(4), M),
            temp: n(5),
            watts: n(6),
            limit: n(7).filter(|v| *v > 0.),
            core_mhz: n(8),
            memory_mhz: n(9),
            fan_pct: percent(n(10)),
            encode: percent(n(11)),
            decode: percent(n(12)),
            ..Default::default()
        };
    }
}

// The host administrator supplies this optional snapshot. No network listener or guest access.
fn guest_feed(path: &Path, cards: &mut [Gpu]) -> Option<()> {
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)
        .ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file()
        || meta.len() > 65536
        || meta.modified().ok()?.elapsed().ok()? > Duration::from_secs(10)
    {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(65537).read_to_end(&mut bytes).ok()?;
    if bytes.len() > 65536 {
        return None;
    }
    let rows: Value = serde_json::from_slice(&bytes).ok()?;
    for row in rows.as_array()? {
        let Some(g) = cards
            .iter_mut()
            .find(|g| g.passthrough() && row["pci"].as_str() == Some(&g.pci))
        else {
            continue;
        };
        let n = |field: &str| num(&row[field]).filter(|v| *v < 1e9);
        let metrics = GpuMetrics {
            load: percent(n("util_pct")),
            memory: memory(n("used_mib"), n("total_mib"), M),
            temp: n("temp_c").filter(|x| *x < 200.),
            watts: n("watts"),
            limit: n("limit_w").filter(|x| *x > 0.),
            core_mhz: n("core_mhz"),
            memory_mhz: n("mem_mhz"),
            fan_pct: percent(n("fan_pct")),
            fan_rpm: n("fan_rpm"),
            encode: percent(n("enc_pct")),
            decode: percent(n("dec_pct")),
        };
        if metrics != GpuMetrics::default() {
            g.metrics = metrics;
            g.guest = true;
        }
    }
    Some(())
}

struct Probe {
    root: PathBuf,
    smi: fn(&str, &[&str]) -> Option<String>,
    basic: bool,
}
impl Probe {
    fn sample(&mut self, cards: &[Gpu], feed: Option<&Path>) -> Vec<Gpu> {
        let mut out = cards.to_vec();
        for gpu in &mut out {
            if !gpu.passthrough() && gpu.driver != "unbound" && gpu.driver != "nvidia" {
                gpu.metrics = sysfs(&self.root.join(&gpu.pci));
            }
        }
        if cards.iter().any(|g| g.driver == "nvidia") {
            let query = |extra: &str| {
                (self.smi)(
                    "/usr/bin/nvidia-smi",
                    &[
                        &format!("--query-gpu={FIELDS}{extra}"),
                        "--format=csv,noheader,nounits",
                    ],
                )
            };
            let csv = if self.basic {
                query("")
            } else {
                query(",utilization.encoder,utilization.decoder").or_else(|| {
                    self.basic = true;
                    query("")
                })
            };
            if let Some(csv) = csv {
                nvidia(&csv, &mut out);
            }
        }
        if let Some(path) = feed
            && cards.iter().any(Gpu::passthrough)
        {
            guest_feed(path, &mut out);
        }
        out
    }
}

type Cache = Arc<Mutex<Option<(Instant, Vec<Gpu>)>>>;
// One background sampler, independent of both display FPS and host counter collection.
#[derive(Default)]
pub struct Monitor {
    cards: Vec<Gpu>,
    latest: Cache,
}
impl Monitor {
    fn feed_path(explicit: Option<PathBuf>) -> PathBuf {
        explicit.unwrap_or_else(|| "/run/halftone/gpu.json".into())
    }
    pub fn new(feed: Option<PathBuf>, once: bool) -> Self {
        let names = output("/usr/bin/lspci", &["-D"]).unwrap_or_default();
        let probe = Probe {
            root: "/sys/bus/pci/devices".into(),
            smi: output,
            basic: false,
        };
        // Keep the path even if a collector hasn't started yet. Reopen it on each sample.
        Self::start(probe, &names, Some(Self::feed_path(feed)), once)
    }
    fn start(mut probe: Probe, names: &str, feed: Option<PathBuf>, once: bool) -> Self {
        let cards = discover(&probe.root, names);
        if once || cards.is_empty() {
            return Self {
                cards: probe.sample(&cards, feed.as_deref()),
                ..Default::default()
            };
        }
        let latest = Arc::new(Mutex::new(None));
        let sink = Arc::downgrade(&latest);
        let inventory = cards.clone();
        thread::spawn(move || {
            loop {
                let start = Instant::now();
                let sample = probe.sample(&inventory, feed.as_deref());
                let Some(cache) = sink.upgrade() else { break };
                *cache.lock().unwrap() = Some((Instant::now(), sample));
                drop(cache);
                thread::sleep(
                    Duration::from_secs(1)
                        .saturating_sub(start.elapsed())
                        .max(Duration::from_millis(100)),
                );
                if sink.strong_count() == 0 {
                    break;
                }
            }
        });
        Self { cards, latest }
    }

    pub fn snapshot(&self) -> Vec<Gpu> {
        let cache = self.latest.lock().unwrap();
        if let Some((at, sample)) = cache.as_ref()
            && at.elapsed() < Duration::from_secs(5)
        {
            return sample.clone();
        }
        self.cards.clone()
    }
}
pub fn report(feed: Option<PathBuf>) {
    let cards = Monitor::new(feed, true).cards;
    print!("{}", describe(&cards));
}
fn describe(cards: &[Gpu]) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    if cards.is_empty() {
        return "No supported PCI GPU detected\n".into();
    }
    for g in cards {
        writeln!(out, "{}  {}  [{}]", g.pci, g.name, g.driver).unwrap();
        if g.passthrough() && !g.guest {
            out.push_str("  PASSTHROUGH / metrics require guest feed\n");
        } else if g.metrics == GpuMetrics::default() {
            out.push_str("  No telemetry available\n");
        } else {
            if g.guest {
                out.push_str("  PASSTHROUGH / guest feed\n");
            }
            let m = g.metrics;
            for (name, v, unit) in [
                ("GPU", m.load, "%"),
                ("VRAM used", m.memory.map(|p| p.0 / M), "MiB"),
                ("VRAM total", m.memory.map(|p| p.1 / M), "MiB"),
                ("Temperature", m.temp, "C"),
                ("Power", m.watts, "W"),
                ("Limit", m.limit, "W"),
                ("Core", m.core_mhz, "MHz"),
                ("Memory clock", m.memory_mhz, "MHz"),
                ("Fan", m.fan_pct, "%"),
                ("Fan", m.fan_rpm, "RPM"),
                ("Encoder", m.encode, "%"),
                ("Decoder", m.decode, "%"),
            ] {
                if let Some(v) = v {
                    writeln!(out, "  {name:<15} {v:.1} {unit}").unwrap();
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{os::unix::fs::symlink, time::SystemTime};

    struct Tree(PathBuf);
    impl Tree {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "halftone-gpu-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(SystemTime::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn add(&self, bdf: &str, vendor: &str, driver: &str, attrs: &[(&str, &str)]) {
            let dir = self.0.join(bdf);
            fs::create_dir(&dir).unwrap();
            for (key, val) in [
                ("vendor", vendor),
                ("class", "0x030000"),
                ("device", "0x1234"),
            ]
            .iter()
            .chain(attrs)
            {
                let p = dir.join(key);
                fs::create_dir_all(p.parent().unwrap()).unwrap();
                fs::write(p, val).unwrap();
            }
            if !driver.is_empty() {
                symlink(driver, dir.join("driver")).unwrap();
            }
        }
        fn probe(&self) -> Probe {
            Probe {
                root: self.0.clone(),
                smi: |_, _| panic!("nvidia-smi must not run for VFIO"),
                basic: false,
            }
        }
    }
    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const NAMES: &str = "0000:05:00.0 VGA compatible controller: NVIDIA Corporation GB202GL [RTX PRO 6000 Blackwell Workstation Edition] (rev a1)\n0000:09:00.0 VGA compatible controller: Advanced Micro Devices, Inc. [AMD/ATI] Granite Ridge [Radeon Graphics] (rev c5)";

    #[test]
    fn amd_metrics_stay_separate_from_a_passed_through_nvidia_gpu() {
        let t = Tree::new();
        t.add(
            "0000:05:00.0",
            "0x10de",
            "vfio-pci",
            &[("gpu_busy_percent", "80")],
        );
        t.add(
            "0000:05:00.1",
            "0x10de",
            "vfio-pci",
            &[("class", "0x040300")],
        );
        t.add("0000:06:00.0", "0xffff", "other", &[]);
        t.add(
            "0000:09:00.0",
            "0x1002",
            "amdgpu",
            &[
                ("gpu_busy_percent", "0\n"),
                ("mem_info_vram_used", "1048576"),
                ("mem_info_vram_total", "2147483648"),
                ("hwmon/hwmon2/temp1_input", "43000"),
                ("hwmon/hwmon2/power1_input", "12500000"),
                ("hwmon/hwmon2/power1_cap", "65000000"),
                ("hwmon/hwmon2/freq1_input", "600000000"),
                ("hwmon/hwmon2/freq2_input", "1300000000"),
                ("hwmon/hwmon2/fan1_input", "1010"),
            ],
        );
        let g = Monitor::start(t.probe(), NAMES, None, true).snapshot();
        assert_eq!(g.len(), 2);
        assert_eq!(g[0].name, "AMD Radeon Graphics");
        assert_eq!(
            g[0].metrics,
            GpuMetrics {
                load: Some(0.),
                memory: Some((M, 2048. * M)),
                temp: Some(43.),
                watts: Some(12.5),
                limit: Some(65.),
                core_mhz: Some(600.),
                memory_mhz: Some(1300.),
                fan_rpm: Some(1010.),
                ..Default::default()
            }
        );
        assert_eq!(
            g[1].name,
            "NVIDIA RTX PRO 6000 Blackwell Workstation Edition"
        );
        assert_eq!(g[1].metrics, GpuMetrics::default());
        let text = describe(&g);
        for s in ["PASSTHROUGH", "43.0 C", "2048.0 MiB", "1010.0 RPM"] {
            assert!(text.contains(s));
        }
    }

    #[test]
    fn intel_clock_sources_and_invalid_counters_are_handled() {
        let t = Tree::new();
        t.add(
            "a",
            "0x8086",
            "xe",
            &[
                ("tile0/gt0/freq0/act_freq", "450"),
                ("tile0/gt0/freq0/cur_freq", "550"),
            ],
        );
        t.add(
            "b",
            "0x8086",
            "i915",
            &[
                ("drm/card4/gt_act_freq_mhz", "900"),
                ("gpu_busy_percent", "101"),
                ("mem_info_vram_total", "100"),
                ("mem_info_vram_used", "101"),
            ],
        );
        t.add("c", "0x8086", "", &[]);
        t.add("d", "0x8086", "xe", &[("tile0/gt0/freq0/cur_freq", "510")]);
        let g = Monitor::start(
            t.probe(),
            "a Display controller: Intel Corporation Arc",
            None,
            true,
        )
        .cards;
        assert_eq!(g[0].name, "Intel Arc");
        assert_eq!(g[0].metrics.core_mhz, Some(450.));
        assert_eq!(
            g[1].metrics,
            GpuMetrics {
                core_mhz: Some(900.),
                ..Default::default()
            }
        );
        assert_eq!(g[2].metrics.core_mhz, Some(510.));
        assert_eq!(g[3].driver, "unbound");
        assert!(describe(&g).contains("No telemetry available"));
    }

    #[test]
    fn incomplete_drm_nodes_and_malformed_nvidia_addresses_do_not_create_readings() {
        let t = Tree::new();
        t.add(
            "0000:02:00.0",
            "0x8086",
            "i915",
            &[
                ("drm/card1/gt_cur_freq_mhz", "N/A"),
                ("drm/renderD128/gt_act_freq_mhz", "599"),
            ],
        );
        t.add("0000:04:00.0", "0x10de", "nvidia", &[]);
        let mut probe = t.probe();
        probe.smi = |_, _| None;
        let mut cards = probe.sample(&discover(&t.0, ""), None);
        nvidia(
            "missing,wrong,87,1,32,45,5,300,500,800,0\nzzzz:04:00.0,wrong,88,1,32,45,5,300,500,800,0",
            &mut cards,
        );
        assert_eq!(cards.len(), 2);
        assert!(cards.iter().all(|g| g.metrics == GpuMetrics::default()));
    }

    #[test]
    fn nvidia_csv_uses_bus_address_and_handles_partial_and_legacy_drivers() {
        let t = Tree::new();
        t.add("0000:0a:00.0", "0x10de", "nvidia", &[]);
        t.add("0000:05:00.0", "0x10de", "vfio-pci", &[]);
        let cards = discover(&t.0, NAMES);
        let mut probe = t.probe();
        probe.smi = |path, args| {
            assert_eq!(path, "/usr/bin/nvidia-smi");
            assert_eq!(args[1], "--format=csv,noheader,nounits");
            assert!(args[0].ends_with("utilization.decoder"));
            Some("garbage\n00000000:05:00.0,ignored,30,1,32,45,5,300,500,800,0\n00000000:0A:00.0, NVIDIA RTX PRO 6000, 67, 12288, 98304, 60, 171.25, 600, 1850, 14000, 51, 4, 9\n".into())
        };
        let g = probe.sample(&cards, None);
        assert_eq!(g[0].name, "NVIDIA RTX PRO 6000");
        assert_eq!(
            g[0].metrics,
            GpuMetrics {
                load: Some(67.),
                memory: Some((12288. * M, 98304. * M)),
                temp: Some(60.),
                watts: Some(171.25),
                limit: Some(600.),
                core_mhz: Some(1850.),
                memory_mhz: Some(14000.),
                fan_pct: Some(51.),
                encode: Some(4.),
                decode: Some(9.),
                fan_rpm: None
            }
        );
        assert_eq!(g[1].metrics, GpuMetrics::default());
        probe.smi = |_, args| {
            args[0]
                .ends_with("fan.speed")
                .then(|| "0000:0a:00.0,Legacy,N/A,0,0,42,NaN,0,-2,400,[Not Supported]".into())
        };
        let partial = probe.sample(&cards, None);
        assert!(probe.basic);
        assert_eq!(
            partial[0].metrics,
            GpuMetrics {
                temp: Some(42.),
                memory_mhz: Some(400.),
                ..Default::default()
            }
        );
        probe.smi = |_, args| {
            assert!(!args[0].contains("utilization.encoder"));
            None
        };
        assert_eq!(probe.sample(&cards, None)[0].metrics, GpuMetrics::default());
    }

    #[test]
    fn automatic_feed_is_overridden_and_handles_collector_restarts() {
        assert_eq!(
            Monitor::feed_path(None),
            Path::new("/run/halftone/gpu.json")
        );
        let t = Tree::new();
        t.add("0000:05:00.0", "0x10de", "vfio-pci", &[]);
        let cards = discover(&t.0, NAMES);
        let path = t.0.join("custom.json");
        let file = Monitor::feed_path(Some(path.clone()));
        let sample = || t.probe().sample(&cards, Some(&file)).remove(0);
        assert!(!sample().guest);
        for percent in [0, 88] {
            let data = serde_json::json!([{"pci":"0000:05:00.0","util_pct":percent}]);
            fs::write(&path, data.to_string()).unwrap();
            assert_eq!(sample().metrics.load, Some(percent as f64));
            fs::remove_file(&path).unwrap();
            assert!(!sample().guest);
        }
    }

    #[test]
    fn only_a_fresh_guest_file_can_supply_vfio_metrics() {
        let t = Tree::new();
        t.add("0000:05:00.0", "0x10de", "vfio-pci", &[]);
        t.add(
            "0000:09:00.0",
            "0x1002",
            "amdgpu",
            &[("gpu_busy_percent", "24")],
        );
        let cards = discover(&t.0, NAMES);
        let path = t.0.join("guest.json");
        let sample = || t.probe().sample(&cards, Some(&path));
        for data in [
            "not JSON",
            "{}",
            r#"[{"pci":"0000:05:00.0","util_pct":200,"temp_c":-1}]"#,
        ] {
            fs::write(&path, data).unwrap();
            assert!(!sample()[1].guest);
        }
        fs::write(&path,r#"[{"pci":"0000:09:00.0","util_pct":1},{"pci":"0000:05:00.0","util_pct":52,"used_mib":1024,"total_mib":4096,"watts":42,"temp_c":63,"enc_pct":0}]"#).unwrap();
        let g = sample();
        assert!(g[1].guest && g[1].passthrough());
        let link = t.0.join("guest-link.json");
        symlink(&path, &link).unwrap();
        assert!(!t.probe().sample(&cards, Some(&link))[1].guest);
        assert_eq!(g[0].metrics.load, Some(24.));
        assert_eq!(g[1].metrics.memory, Some((1024. * M, 4096. * M)));
        assert_eq!(g[1].metrics.load, Some(52.));
        assert!(describe(&g).contains("guest feed"));
        let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(30))
            .unwrap();
        assert!(!sample()[1].guest);
        file.set_len(65537).unwrap();
        assert!(guest_feed(&path, &mut cards.clone()).is_none());
    }

    #[test]
    fn background_refresh_publishes_samples_and_expires_a_stalled_worker() {
        let t = Tree::new();
        t.add("a", "0x1002", "amdgpu", &[("gpu_busy_percent", "17")]);
        let m = Monitor::start(t.probe(), "", None, false);
        let start = Instant::now();
        while m.snapshot()[0].metrics.load.is_none() {
            assert!(start.elapsed() < Duration::from_secs(3));
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(m.snapshot()[0].metrics.load, Some(17.));
        let stale = Monitor {
            cards: m.cards.clone(),
            ..Default::default()
        };
        *stale.latest.lock().unwrap() =
            Some((Instant::now() - Duration::from_secs(6), m.snapshot()));
        assert_eq!(stale.snapshot()[0].metrics.load, None);
    }

    #[test]
    fn helper_output_is_bounded_and_slow_processes_time_out() {
        assert_eq!(
            output("/bin/echo", &["visible"]).as_deref(),
            Some("visible\n")
        );
        assert!(output("/bin/false", &[]).is_none());
        assert!(output("/bin/sleep", &["30"]).is_none());
    }
}
