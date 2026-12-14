use anyhow::{Result, anyhow};
use serde_json::Value;
use std::collections::VecDeque;
use std::time::{Duration, Instant, SystemTime};

pub const M: f64 = 1048576.;
pub const G: f64 = M * 1024.;
pub const T: f64 = G * 1024.;
pub const HISTORY: usize = 121;
pub type Pair = Option<(f64, f64)>;

#[derive(Clone, Default, Debug)]
pub struct Guest {
    pub id: u64,
    pub name: String,
    pub kind: &'static str,
    pub status: String,
    pub cpu: Option<f64>,
    pub mem: Option<f64>,
    pub uptime: u64,
    pub counters: [Option<u64>; 4],
}
impl Guest {
    pub fn running(&self) -> bool {
        self.status == "running"
    }
}

#[derive(Clone, Default, Debug)]
pub struct Pool {
    pub name: String,
    pub bytes: Pair,
    pub status: String,
}
impl Pool {
    pub fn new(name: impl Into<String>, bytes: Pair) -> Self {
        Self {
            name: name.into(),
            bytes,
            status: "available".into(),
        }
    }
    pub fn ratio(&self) -> Option<f64> {
        self.bytes.and_then(ratio)
    }
}
pub fn ratio((a, b): (f64, f64)) -> Option<f64> {
    (b > 0.).then_some(a / b)
}

#[derive(Clone, Default, Debug)]
pub struct Inventory {
    pub guests: Vec<Guest>,
    pub pools: Vec<Pool>,
    pub warning: String,
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct GpuMetrics {
    pub load: Option<f64>, // percent
    pub memory: Pair,      // used, total bytes
    pub temp: Option<f64>,
    pub watts: Option<f64>,
    pub limit: Option<f64>,
    pub core_mhz: Option<f64>,
    pub memory_mhz: Option<f64>,
    pub fan_pct: Option<f64>,
    pub fan_rpm: Option<f64>,
    pub encode: Option<f64>,
    pub decode: Option<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct Gpu {
    pub pci: String,
    pub name: String,
    pub driver: String,
    pub guest: bool,
    pub metrics: GpuMetrics,
}
impl Gpu {
    pub fn passthrough(&self) -> bool {
        self.driver == "vfio-pci"
    }
}

#[derive(Clone, Debug)]
pub struct Sample {
    pub gpus: Vec<Gpu>,
    pub node: String,
    pub source: &'static str,
    pub at: Instant,
    pub wall: SystemTime,
    pub cpu: Option<f64>,
    pub sys: Option<f64>,
    pub wait: Option<f64>,
    pub threads: usize,
    pub cores: Vec<(String, Option<f64>)>,
    pub temp: Option<f64>,
    pub load: Vec<f64>,
    pub uptime: u64,
    pub net: Pair,
    pub disk: Pair,
    pub ram: Pair,
    pub swap: Pair,
    pub nic: String,
    pub drive: String,
    pub inv: Inventory,
}
impl Sample {
    pub fn new(node: &str, source: &'static str) -> Self {
        Self {
            gpus: vec![],
            node: node.to_owned(),
            source,
            at: Instant::now(),
            wall: SystemTime::now(),
            cpu: None,
            sys: None,
            wait: None,
            threads: 0,
            cores: vec![],
            temp: None,
            load: vec![],
            uptime: 0,
            net: None,
            disk: None,
            ram: None,
            swap: None,
            nic: String::new(),
            drive: String::new(),
            inv: Inventory::default(),
        }
    }
    pub fn split(&self) -> Pair {
        self.cpu.map(|v| {
            if self.source == "API" {
                (v, self.wait.unwrap_or(0.))
            } else {
                let sys = self.sys.unwrap_or(0.);
                ((v - sys).max(0.), sys)
            }
        })
    }
}

pub fn num(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|n| n.is_finite() && *n >= 0.)
}
fn integer(v: &Value) -> Option<u64> {
    v.as_u64()
        .or_else(|| v.as_str()?.parse().ok())
        .or_else(|| num(v).map(|x| x as u64))
}
pub fn capacity(v: &Value) -> Pair {
    Some((num(&v["used"])?, num(&v["total"])?))
}
pub fn clean(s: &str) -> String {
    s.chars()
        .take(120)
        .map(|c| {
            if c.is_ascii_graphic() || c == ' ' {
                c
            } else {
                '?'
            }
        })
        .collect()
}
fn name(v: &Value, default: &str) -> String {
    clean(v.as_str().unwrap_or(default))
}
pub fn parse_inventory(rows: &Value, node: &str) -> Result<Inventory> {
    let mut inv = Inventory::default();
    for r in rows
        .as_array()
        .ok_or_else(|| anyhow!("Invalid resource list"))?
    {
        if r["node"].as_str() != Some(node) {
            continue;
        }
        let status = name(&r["status"], "unknown");
        match r["type"].as_str().unwrap_or("") {
            "qemu" | "lxc" if integer(&r["template"]) != Some(1) && r["template"] != true => {
                let Some(id) = integer(&r["vmid"]) else {
                    continue;
                };
                inv.guests.push(Guest {
                    id,
                    name: name(&r["name"], "-"),
                    kind: if r["type"] == "lxc" { "LXC" } else { "VM" },
                    status,
                    cpu: num(&r["cpu"]),
                    mem: num(&r["mem"]),
                    uptime: integer(&r["uptime"]).unwrap_or(0),
                    counters: ["netin", "netout", "diskread", "diskwrite"].map(|k| integer(&r[k])),
                });
            }
            "storage" => inv.pools.push(Pool {
                name: name(&r["storage"], "?"),
                bytes: if status == "available" {
                    num(&r["disk"]).zip(num(&r["maxdisk"]))
                } else {
                    None
                },
                status,
            }),
            _ => {}
        }
    }
    inv.pools
        .sort_by(|a, b| b.ratio().unwrap_or(2.).total_cmp(&a.ratio().unwrap_or(2.)));
    Ok(inv)
}

// A history point deliberately omits guest lists and names on large clusters.
#[derive(Clone, Debug)]
pub struct Point {
    pub gpus: Vec<(String, GpuMetrics)>,
    pub at: Instant,
    pub cpu: Pair,
    pub temp: Option<f64>,
    pub wait: Option<f64>,
    pub load: Option<f64>,
    pub ram: Option<f64>,
    pub swap: Option<f64>,
    // Quantized per-thread history. Keep the identifiers across hotplug events.
    pub cores: Vec<(String, Option<u8>)>,
    pub net: Pair,
    pub disk: Pair,
}
#[derive(Clone, Default)]
pub struct Model {
    pub current: Option<Sample>,
    pub points: VecDeque<Point>,
    pub error: String,
}
impl Model {
    pub fn push(&mut self, s: Sample) {
        if self.points.len() >= HISTORY {
            self.points.pop_front();
        }
        self.points.push_back(Point {
            gpus: s.gpus.iter().map(|g| (g.pci.clone(), g.metrics)).collect(),
            at: s.at,
            cpu: s.split(),
            temp: s.temp,
            wait: s.wait,
            load: s.load.first().copied(),
            ram: s.ram.and_then(ratio),
            swap: s.swap.and_then(ratio),
            cores: s
                .cores
                .iter()
                .map(|(name, v)| {
                    (
                        name.clone(),
                        v.map(|f| (f.clamp(0., 1.) * 100.).round() as u8),
                    )
                })
                .collect(),
            net: s.net,
            disk: s.disk,
        });
        self.current = Some(s);
        self.error.clear()
    }
    pub fn demo(dt: Duration) -> Self {
        let mut m = Self::default();
        let now = Instant::now();
        for i in 0..HISTORY {
            let mut s = demo(i);
            s.at = now
                .checked_sub(dt * (HISTORY - 1 - i) as u32)
                .unwrap_or(now);
            m.push(s)
        }
        m
    }
}

pub fn demo(t: usize) -> Sample {
    let mut s = Sample::new("pve-atlas", "DEMO");
    let x = (t % 120) as f64;
    let t = t as f64;
    let pulse = |pts: &[(f64, f64, f64)]| {
        pts.iter()
            .map(|(c, w, a)| a * (-((x - c) / w).powi(2)).exp())
            .sum::<f64>()
    };
    let user = 0.15
        + 0.032 * (x * 0.28).sin()
        + 0.022 * (x * 0.73).cos()
        + pulse(&[
            (19., 10., 0.25),
            (33., 9., 0.14),
            (59., 11., 0.39),
            (85., 6., 0.20),
            (105., 8., 0.13),
        ]);
    let sys = 0.10
        + 0.028 * (0.33 * x).sin()
        + pulse(&[(27., 8., 0.15), (55., 7., 0.12), (77., 10., 0.12)]);
    s.cpu = Some(user + sys);
    s.sys = Some(sys);
    s.wait = Some(0.012 + 0.005 * (t / 6.).cos());
    s.load = vec![6.25 + (x / 8.).sin(), 5.78, 4.12];
    s.threads = 32;
    s.temp = Some(52. + 4. * (0.17 * t).cos());
    let load = (user * 130. + 14. + 10. * (t * 0.23).sin()).clamp(0., 100.);
    s.gpus = vec![
        Gpu {
            pci: "0000:03:00.0".into(),
            name: "NVIDIA RTX PRO 6000 Blackwell".into(),
            driver: "nvidia".into(),
            metrics: GpuMetrics {
                load: Some(load),
                memory: Some(((46. + 11. * (t / 19.).sin()) * G, 96. * G)),
                temp: Some(48. + 0.3 * load),
                watts: Some(68. + 4.6 * load),
                limit: Some(600.),
                core_mhz: Some(1500. + load * 12.),
                memory_mhz: Some(14000.),
                fan_pct: Some(23. + 0.42 * load),
                encode: Some(load * 0.76),
                decode: Some(12.),
                ..Default::default()
            },
            ..Default::default()
        },
        Gpu {
            pci: "0000:07:00.0".into(),
            name: "AMD Radeon Graphics".into(),
            driver: "amdgpu".into(),
            metrics: GpuMetrics {
                load: Some(10. + load * 0.15),
                memory: Some((690. * M, 2. * G)),
                temp: Some(46.),
                core_mhz: Some(600.),
                watts: Some(16.),
                ..Default::default()
            },
            ..Default::default()
        },
    ];
    s.uptime = 23 * 86400 + 6 * 3600 + t as u64;
    s.ram = Some(((77.4 + 2.6 * (t / 17.).sin()) * G, 128. * G));
    s.swap = Some((768. * M, 16. * G));
    s.nic = "eno1".into();
    s.drive = "2 NVMe".into();
    s.net = Some((
        M * (12.
            + 6. * (x * 0.27).sin()
            + pulse(&[
                (13., 6., 28.),
                (27., 4., 18.),
                (43., 6., 48.),
                (68., 11., 24.),
                (84., 4., 34.),
                (103., 9., 21.),
            ])),
        M * (7. + 3. * (x * 0.41).cos() + 15. * (0.15 * x).sin().powi(6)),
    ));
    s.disk = Some((
        M * (24.
            + 23. * (0.35 * x).cos()
            + 104. * (0.082 * x).sin().powi(6)
            + 36. * (x * 1.22).cos().powi(4)),
        M * (12. + 42. * (0.12 * x).cos().powi(4) + 26. * (x * 0.9).sin().powi(2)),
    ));
    s.cores = (0..32)
        .map(|i| {
            (
                i.to_string(),
                Some(
                    ((user + sys + 0.12) * (0.72 + 0.6 * (i as f64 * 4. + t * 0.25).sin()))
                        .min(0.99),
                ),
            )
        })
        .collect();
    for (id, name, kind, cpu, mem) in [
        (101, "render-01", "VM", 0.576, 28.2),
        (102, "dev-linux", "VM", 0.285, 12.6),
        (201, "postgres", "LXC", 0.142, 6.7),
        (203, "media", "LXC", 0.083, 3.1),
        (205, "gateway", "LXC", 0.024, 0.57),
        (108, "sandbox", "VM", 0., 0.),
    ] {
        s.inv.guests.push(Guest {
            id,
            name: name.into(),
            kind,
            cpu: Some(cpu * (1. + 0.1 * (x / 6. + id as f64).sin())),
            mem: Some(mem * G),
            status: if cpu > 0. { "running" } else { "stopped" }.into(),
            ..Guest::default()
        })
    }
    s.inv.pools = [
        ("/ root", 32.6 * G, 96. * G),
        ("local-zfs", 1.32 * T, 1.8 * T),
        ("nvme-fast", 890. * G, 1.8 * T),
        ("backup", 2.9 * T, 8. * T),
    ]
    .into_iter()
    .map(|(name, u, total)| Pool::new(name, Some((u, total))))
    .collect();
    s
}
