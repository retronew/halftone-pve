//! Host counters. One independent, bounded pvesh query at a time.
use crate::{Args, data::*};
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

const PVESH: &str = "/usr/bin/pvesh";
type Meters = BTreeMap<String, (u64, u64)>;
type Cpu = BTreeMap<String, [u64; 8]>;
fn read(p: impl AsRef<Path>) -> String {
    fs::read_to_string(p).unwrap_or_default()
}
fn cpus() -> Result<Cpu> {
    let mut result = Cpu::new();
    for line in read("/proc/stat")
        .lines()
        .take_while(|s| s.starts_with("cpu"))
    {
        let mut v = line.split_whitespace();
        let key = v.next().unwrap();
        let mut times = [0; 8];
        for t in &mut times {
            *t = v.next().context("Truncated /proc/stat")?.parse()?;
        }
        result.insert(key.into(), times);
    }
    ensure!(result.contains_key("cpu"), "Missing /proc/stat");
    Ok(result)
}
fn usage(a: &[u64; 8], b: &[u64; 8]) -> Option<(f64, f64, f64)> {
    // user/nice already include guest time, iowait can decrease.
    let [u, n, s, idle, wait, irq, soft, steal] =
        std::array::from_fn(|i| a[i].saturating_sub(b[i]) as f64);
    let system = s + irq + soft + steal;
    let busy = u + n + system;
    let total = busy + idle + wait;
    (total > 0.).then(|| (busy / total, system / total, wait / total))
}
fn sensors(class: &Path) -> Vec<PathBuf> {
    let mut v = vec![];
    for d in fs::read_dir(class.join("hwmon"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let dir = d.path();
        if matches!(
            read(dir.join("name")).trim(),
            "coretemp" | "k10temp" | "zenpower" | "cpu_thermal" | "k8temp"
        ) {
            for file in fs::read_dir(dir).into_iter().flatten().flatten() {
                let n = file.file_name();
                let s = n.to_string_lossy();
                if s.starts_with("temp") && s.ends_with("_input") {
                    v.push(file.path());
                }
            }
        }
    }
    for d in fs::read_dir(class.join("thermal"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let kind = read(d.path().join("type"));
        if kind.contains("cpu") || kind.contains("x86_pkg_temp") {
            v.push(d.path().join("temp"));
        }
    }
    v
}
fn network(requested: &[String]) -> Meters {
    let mut all: Meters = read("/proc/net/dev")
        .lines()
        .filter_map(|row| {
            let (dev, v) = row.rsplit_once(':')?;
            let mut fields = v.split_whitespace();
            Some((
                dev.trim().into(),
                (fields.next()?.parse().ok()?, fields.nth(7)?.parse().ok()?),
            ))
        })
        .collect();
    if !requested.is_empty() {
        all.retain(|k, _| requested.contains(k));
        return all;
    }
    let mut physical = all.clone();
    physical.retain(|k, _| Path::new("/sys/class/net").join(k).join("device").exists());
    if !physical.is_empty() {
        return physical;
    }
    for row in read("/proc/net/route").lines() {
        let mut v = row.split_whitespace();
        let dev = v.next().unwrap_or("");
        if v.next() == Some("00000000")
            && let Some(value) = all.get(dev)
        {
            return Meters::from([(dev.into(), *value)]);
        }
    }
    Meters::new()
}

fn disks(requested: &[String]) -> Meters {
    read("/proc/diskstats")
        .lines()
        .filter_map(|row| {
            let mut v = row.split_whitespace();
            let name = v.nth(2)?;
            if requested.is_empty() {
                // Exclude partitions, zvols, DM, MD and other stacked devices.
                if !["sd", "hd", "vd", "xvd", "nvme", "mmcblk", "pmem"]
                    .iter()
                    .any(|p| name.starts_with(p))
                    || !Path::new("/sys/block").join(name).exists()
                {
                    return None;
                }
            } else if !requested.iter().any(|s| s == name) {
                return None;
            }
            let a: u64 = v.nth(2)?.parse().ok()?;
            let b: u64 = v.nth(3)?.parse().ok()?;
            Some((name.into(), (a, b)))
        })
        .collect()
}
fn rates(a: &Meters, b: &Meters, dt: f64) -> Pair {
    if a.is_empty() || a.len() != b.len() || dt <= 0. {
        return None;
    }
    let (mut x, mut y) = (0., 0.);
    for (k, (rx, tx)) in a {
        let p = b.get(k)?;
        x += rx.checked_sub(p.0)? as f64;
        y += tx.checked_sub(p.1)? as f64;
    }
    Some((x / dt, y / dt))
}
fn group(m: &Meters, noun: &str) -> String {
    match m.len() {
        0 => "N/A".into(),
        1 => clean(m.keys().next().unwrap()),
        n => format!("{n} {noun}"),
    }
}
fn root_usage() -> Pair {
    let mut st = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: '/' is NUL-terminated and a successful statvfs initializes st.
    let st = unsafe {
        if libc::statvfs(c"/".as_ptr(), st.as_mut_ptr()) != 0 {
            return None;
        }
        st.assume_init()
    };
    Some((
        st.f_blocks.saturating_sub(st.f_bfree) as f64 * st.f_frsize as f64,
        st.f_blocks as f64 * st.f_frsize as f64,
    ))
}

fn query(node: &str) -> Result<Inventory> {
    let mut child = Command::new(PVESH)
        .args(["get", "/cluster/resources", "--output-format", "json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let pipe = child.stdout.take().context("pvesh stdout")?;
    let bytes = thread::spawn(move || {
        let mut b = Vec::new();
        pipe.take(32 * 1024 * 1024).read_to_end(&mut b).map(|_| b)
    });
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(status.success(), "pvesh failed");
            return parse_inventory(
                &serde_json::from_slice(
                    &bytes
                        .join()
                        .map_err(|_| anyhow::anyhow!("reader stopped"))??,
                )?,
                node,
            );
        }
        if start.elapsed() > Duration::from_secs(7) {
            let _ = child.kill();
            let _ = child.wait();
            bail!("pvesh timeout")
        }
        thread::sleep(Duration::from_millis(40));
    }
}
#[derive(Default)]
struct Cache {
    inventory: Inventory,
    last: Option<Instant>,
}
fn refresh(cache: &Mutex<Cache>, node: &str) {
    let res = query(node);
    let mut c = cache.lock().unwrap();
    match res {
        Ok(inv) => {
            c.inventory = inv;
            c.last = Some(Instant::now());
        }
        Err(_) => {
            c.inventory.warning = if unsafe { libc::geteuid() } != 0 {
                "pvesh needs root / use --url"
            } else {
                "pvesh query failed"
            }
            .into();
        }
    }
}

pub struct Local {
    gpu: crate::gpu::Monitor,
    node: String,
    ifaces: Vec<String>,
    drives: Vec<String>,
    sensors: Vec<PathBuf>,
    last: Instant,
    cpu: Cpu,
    net: Meters,
    disk: Meters,
    pve: bool,
    cache: Arc<Mutex<Cache>>,
}
impl Local {
    pub fn new(args: &Args, once: bool) -> Self {
        let node = clean(
            read("/proc/sys/kernel/hostname")
                .trim()
                .split('.')
                .next()
                .unwrap_or("?"),
        );
        let pve = Path::new(PVESH).is_file();
        let cache = Arc::new(Mutex::new(Cache::default()));
        if pve {
            if once {
                refresh(&cache, &node)
            } else {
                cache.lock().unwrap().inventory.warning = "PVE syncing".into();
                let cache = cache.clone();
                let host = node.clone();
                thread::spawn(move || {
                    loop {
                        refresh(&cache, &host);
                        thread::sleep(Duration::from_secs(10));
                    }
                });
            }
        }
        Self {
            gpu: if args.no_gpu {
                Default::default()
            } else {
                crate::gpu::Monitor::new(args.gpu_feed.clone(), once)
            },
            node,
            pve,
            cache,
            ifaces: args.iface.clone(),
            drives: args.disk.clone(),
            sensors: sensors(Path::new("/sys/class")),
            last: Instant::now(),
            cpu: Cpu::new(),
            net: Meters::new(),
            disk: Meters::new(),
        }
    }

    pub fn sample(&mut self) -> Result<Sample> {
        let mut s = Sample::new(&self.node, if self.pve { "LOCAL" } else { "LINUX" });
        s.gpus = self.gpu.snapshot();
        let times = cpus()?;
        if let Some((cpu, sys, wait)) = self.cpu.get("cpu").and_then(|b| usage(&times["cpu"], b)) {
            s.cpu = Some(cpu);
            s.sys = Some(sys);
            s.wait = Some(wait);
        }
        s.cores = times
            .iter()
            .filter(|(k, _)| *k != "cpu")
            .map(|(k, a)| {
                (
                    k[3..].to_owned(),
                    self.cpu.get(k).and_then(|b| usage(a, b)).map(|x| x.0),
                )
            })
            .collect();
        s.cores.sort_by_key(|c| c.0.parse::<u32>().unwrap_or(0));
        s.threads = s.cores.len();
        let mem: BTreeMap<_, _> = read("/proc/meminfo")
            .lines()
            .filter_map(|row| {
                let (k, v) = row.split_once(':')?;
                Some((
                    k.to_string(),
                    v.split_whitespace().next()?.parse::<f64>().ok()? * 1024.,
                ))
            })
            .collect();
        let used = |total: &str, avail: &str| -> Pair {
            Some((
                (mem.get(total)? - mem.get(avail)?).max(0.),
                *mem.get(total)?,
            ))
        };
        s.ram = used("MemTotal", "MemAvailable");
        s.swap = used("SwapTotal", "SwapFree");
        s.uptime = read("/proc/uptime")
            .split('.')
            .next()
            .and_then(|x| x.parse().ok())
            .unwrap_or(0);
        s.load = read("/proc/loadavg")
            .split_whitespace()
            .take(3)
            .filter_map(|x| x.parse().ok())
            .collect();
        s.temp = self
            .sensors
            .iter()
            .filter_map(|p| read(p).trim().parse::<f64>().ok())
            .filter(|t| *t > 0. && *t < 150000.)
            .reduce(f64::max)
            .map(|t| t / 1000.);
        let net = network(&self.ifaces);
        let disk = disks(&self.drives);
        let dt = s.at.duration_since(self.last).as_secs_f64();
        s.net = rates(&net, &self.net, dt);
        s.disk = rates(&disk, &self.disk, dt).map(|(r, w)| (r * 512., w * 512.));
        s.nic = group(&net, "ports");
        s.drive = group(&disk, "disks");
        self.net = net;
        self.disk = disk;
        self.cpu = times;
        self.last = s.at;
        {
            let cache = self.cache.lock().unwrap();
            s.inv = cache.inventory.clone();
            if !s.inv.warning.is_empty()
                && let Some(last) = cache.last
            {
                s.inv.warning += &format!(" / stale {}s", last.elapsed().as_secs());
            }
        }
        s.inv.pools.insert(0, Pool::new("/ root", root_usage()));
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cpu_sensor_discovery_excludes_gpu_and_unrelated_thermal_zones() {
        let dir = std::env::temp_dir().join(format!(
            "halftone-sensors-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        for (device, name) in [
            ("hwmon0", "amdgpu"),
            ("hwmon1", "k10temp"),
            ("hwmon2", "nvidia"),
        ] {
            let hw = dir.join("hwmon").join(device);
            fs::create_dir_all(&hw).unwrap();
            fs::write(hw.join("name"), name).unwrap();
            fs::write(hw.join("temp1_input"), "42000").unwrap();
            fs::write(hw.join("temp1_max"), "95000").unwrap();
        }
        for (zone, kind) in [("zone0", "gpu-thermal"), ("zone1", "x86_pkg_temp")] {
            let path = dir.join("thermal").join(zone);
            fs::create_dir_all(&path).unwrap();
            fs::write(path.join("type"), kind).unwrap();
            fs::write(path.join("temp"), "50000").unwrap();
        }
        assert_eq!(
            sensors(&dir),
            [
                dir.join("hwmon/hwmon1/temp1_input"),
                dir.join("thermal/zone1/temp")
            ]
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn samples_use_cached_inventory_and_keep_missing_devices_unknown() {
        // Use Linux counters but supply the cache directly. Never spawn pvesh in tests.
        let mut local = Local {
            gpu: Default::default(),
            node: "test".into(),
            ifaces: vec!["missing-test-interface".into()],
            drives: vec!["missing-test-disk".into()],
            sensors: vec![],
            last: Instant::now(),
            cpu: Cpu::new(),
            net: Meters::new(),
            disk: Meters::new(),
            pve: true,
            cache: Arc::new(Mutex::new(Cache {
                inventory: Inventory {
                    pools: vec![Pool::new("test-pool", Some((30., 100.)))],
                    warning: "offline".into(),
                    ..Inventory::default()
                },
                last: Some(Instant::now()),
            })),
        };
        let first = local.sample().unwrap();
        assert_eq!(first.cpu, None);
        for sample in [first, local.sample().unwrap()] {
            assert_eq!(sample.source, "LOCAL");
            assert_eq!((sample.nic.as_str(), sample.drive.as_str()), ("N/A", "N/A"));
            assert_eq!((sample.net, sample.disk), (None, None));
            assert!(sample.inv.warning.starts_with("offline / stale "));
            assert_eq!(sample.inv.pools.len(), 2);
            assert_eq!(sample.inv.pools[0].name, "/ root");
            assert_eq!(sample.inv.pools[1].ratio(), Some(0.3));
        }
        let cache = local.cache.lock().unwrap();
        assert_eq!(cache.inventory.pools.len(), 1);
        assert_eq!(cache.inventory.warning, "offline");
    }

    #[test]
    fn counter_math() {
        assert_eq!(
            usage(&[100, 20, 25, 40, 5, 2, 3, 5], &[0; 8]),
            Some((0.775, 0.175, 0.025))
        );
        assert_eq!(usage(&[0; 8], &[0; 8]), None);
        let a = Meters::from([("x".into(), (20, 50))]);
        let b = Meters::from([("x".into(), (10, 10))]);
        assert_eq!(rates(&a, &b, 2.), Some((5., 20.)));
        assert_eq!(rates(&b, &a, 2.), None);
        assert_eq!(rates(&a, &Meters::new(), 1.), None);
    }

    #[test]
    fn aggregate_rates_require_the_same_devices_and_monotone_counters() {
        let before = Meters::from([("a".into(), (10, 20)), ("b".into(), (20, 50))]);
        let mut after = Meters::from([("a".into(), (40, 60)), ("b".into(), (30, 80))]);
        assert_eq!(group(&after, "ports"), "2 ports");
        assert_eq!(rates(&after, &before, 2.), Some((20., 35.)));
        assert_eq!(rates(&after, &before, 0.), None);
        after.insert("b".into(), (30, 0));
        assert_eq!(rates(&after, &before, 2.), None);
        after.remove("b");
        after.insert("c".into(), (30, 80));
        assert_eq!(rates(&after, &before, 2.), None);
    }
}
