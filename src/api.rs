//! Narrow read-only HTTPS client; no credentials on the command line or redirects.
use crate::{Args, data::*};
use anyhow::{Context, Result, anyhow, ensure};
use serde_json::Value;
use std::{
    collections::HashMap,
    fs,
    time::{Duration, Instant},
};
use ureq::{
    Agent,
    http::{HeaderValue, Uri},
    tls::{Certificate, TlsConfig},
};

pub struct Remote {
    agent: Agent,
    base: String,
    node: String,
    token: HeaderValue,
    prev: HashMap<u64, Guest>,
    last: Instant,
}
fn endpoint(url: &str, node: &str) -> Result<String> {
    let uri: Uri = url.parse().map_err(|_| anyhow!("Invalid PVE URL"))?;
    let authority = uri.authority().context("Missing PVE host")?;
    ensure!(
        uri.scheme_str() == Some("https")
            && !authority.as_str().contains('@')
            && uri.query().is_none()
            && matches!(uri.path(), "" | "/")
            && !url.contains('#'),
        "Use https://host:8006 without a path or login"
    );
    ensure!(
        node.as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
            && node
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-._".contains(&c)),
        "Invalid --node"
    );
    Ok(format!(
        "https://{authority}{}/api2/json",
        if uri.port_u16().is_none() {
            ":8006"
        } else {
            ""
        }
    ))
}
fn io(guests: &[Guest], prev: &HashMap<u64, Guest>, dt: f64) -> (Pair, Pair) {
    let mut totals = [None; 2];
    if dt > 0. {
        for g in guests.iter().filter(|g| g.running()) {
            let Some(p) = prev.get(&g.id) else { continue };
            if !p.running() || g.uptime < p.uptime {
                continue;
            }
            let delta = |i: usize| g.counters[i]?.checked_sub(p.counters[i]?);
            for (i, total) in totals.iter_mut().enumerate() {
                if let Some((a, b)) = delta(i * 2).zip(delta(i * 2 + 1)) {
                    let (x, y) = total.get_or_insert((0., 0.));
                    *x += a as f64 / dt;
                    *y += b as f64 / dt;
                }
            }
        }
    }
    (totals[0], totals[1])
}
impl Remote {
    pub fn new(args: &Args) -> Result<Self> {
        let node = args.node.as_deref().context("--node required")?;
        let base = endpoint(args.url.as_deref().context("--url required")?, node)?;
        let secret = if let Some(path) = &args.token_file {
            fs::read_to_string(path).context("Cannot read token file")?
        } else {
            std::env::var("PVE_TOKEN").context("Set --token-file or PVE_TOKEN")?
        };
        let secret = secret.trim();
        ensure!(
            secret.bytes().all(|c| c.is_ascii_graphic())
                && secret
                    .split_once('=')
                    .is_some_and(|(id, k)| id.contains('@') && id.contains('!') && !k.is_empty()),
            "Expected user@realm!id=secret in token file"
        );
        let mut token = HeaderValue::from_str(&format!("PVEAPIToken={secret}"))?;
        token.set_sensitive(true);
        let mut tls = TlsConfig::builder();
        if let Some(p) = &args.ca {
            let pem = fs::read(p).context("Cannot read CA file")?;
            tls = tls.root_certs(
                vec![Certificate::from_pem(&pem).context("Invalid PEM certificate")?].into(),
            );
        }
        let cfg = Agent::config_builder()
            .proxy(None)
            .https_only(true)
            .max_redirects(0)
            .timeout_global(Some(Duration::from_secs(6)))
            .tls_config(tls.build())
            .build();
        Ok(Self {
            agent: Agent::new_with_config(cfg),
            node: node.into(),
            base,
            token,
            prev: HashMap::new(),
            last: Instant::now(),
        })
    }
    fn get(&self, path: &str) -> Result<Value> {
        let mut res = self
            .agent
            .get(format!("{}{path}", self.base))
            .header("Authorization", self.token.clone())
            .call()
            .map_err(|err| match err {
                ureq::Error::StatusCode(code) => {
                    anyhow!("HTTP {code} / check token, node and rights")
                }
                _ => anyhow!("HTTPS connection failed / check host, TLS and --ca"),
            })?;
        ensure!(
            res.status().as_u16() == 200,
            "Unexpected status {}",
            res.status()
        );
        let bytes = res
            .body_mut()
            .with_config()
            .limit(32 * 1024 * 1024)
            .read_to_vec()
            .context("API response read failed")?;
        let mut json: Value = serde_json::from_slice(&bytes).context("Invalid API response")?;
        ensure!(!json["data"].is_null(), "PVE returned no data");
        Ok(json["data"].take())
    }
    pub fn sample(&mut self) -> Result<Sample> {
        let info = self.get(&format!("/nodes/{}/status", self.node))?;
        let mut s = Sample::new(&self.node, "API");
        s.inv = parse_inventory(&self.get("/cluster/resources")?, &self.node)?;
        s.at = Instant::now();
        s.inv
            .pools
            .insert(0, Pool::new("/ root", capacity(&info["rootfs"])));
        s.ram = capacity(&info["memory"]);
        s.swap = capacity(&info["swap"]);
        s.cpu = num(&info["cpu"]);
        s.wait = num(&info["wait"]);
        s.threads = num(&info["cpuinfo"]["cpus"]).unwrap_or_default() as usize;
        s.uptime = num(&info["uptime"]).unwrap_or_default() as u64;
        s.load = info["loadavg"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(num)
            .take(3)
            .collect();
        s.nic = "guests".into();
        s.drive = "guests".into();
        (s.net, s.disk) = io(
            &s.inv.guests,
            &self.prev,
            s.at.duration_since(self.last).as_secs_f64(),
        );
        self.prev = s.inv.guests.iter().map(|g| (g.id, g.clone())).collect();
        self.last = s.at;
        Ok(s)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn failed_polls_preserve_the_last_complete_sample_until_recovery() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;

        // A loopback-only fixture exercises parsing and routing without a live PVE node.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let status = json!({"data": {
                "cpu":"0.25", "wait":0.05, "cpuinfo":{"cpus":4}, "uptime":120,
                "memory":{"used":10,"total":40}, "rootfs":{"used":2,"total":10},
                "loadavg":["0.2","0.5","0.4"]
            }});
            let resources = json!({"data":[
                {"node":"demo","type":"qemu","vmid":5,"name":"guest","status":"running"},
                {"node":"demo","type":"storage","storage":"data","status":"available","disk":3,"maxdisk":10}
            ]});
            let node = "/nodes/demo/status";
            let list = "/cluster/resources";
            for (path, code, body) in [
                (node, "200 OK", status.to_string()),
                (list, "200 OK", resources.to_string()),
                (node, "200 OK", json!({"data":null}).to_string()),
                (node, "403 Forbidden", String::new()),
                (node, "204 No Content", String::new()),
                (node, "200 OK", status.to_string()),
                (list, "200 OK", "not JSON".to_owned()),
                (node, "200 OK", status.to_string()),
                (list, "200 OK", json!({"data":[]}).to_string()),
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut lines = BufReader::new(&stream).lines();
                assert_eq!(
                    lines.next().unwrap().unwrap(),
                    format!("GET /api2/json{path} HTTP/1.1")
                );
                for line in lines {
                    if line.unwrap().is_empty() {
                        break;
                    }
                }
                write!(
                    stream,
                    "HTTP/1.1 {code}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let mut remote = Remote {
            agent: Agent::new_with_config(
                Agent::config_builder()
                    .proxy(None)
                    .timeout_global(Some(Duration::from_secs(5)))
                    .build(),
            ),
            base: format!("http://{address}/api2/json"),
            node: "demo".into(),
            token: HeaderValue::from_static("fixture"),
            prev: HashMap::new(),
            last: Instant::now(),
        };
        let s = remote.sample().unwrap();
        assert_eq!(
            (s.cpu, s.wait, s.threads, s.uptime),
            (Some(0.25), Some(0.05), 4, 120)
        );
        assert_eq!(s.load, [0.2, 0.5, 0.4]);
        assert_eq!(s.ram, Some((10., 40.)));
        assert_eq!((s.swap, s.net, s.disk), (None, None, None));
        assert_eq!(s.inv.guests[0].id, 5);
        assert_eq!(s.inv.pools[0].ratio(), Some(0.2));
        assert_eq!(s.inv.pools[1].ratio(), Some(0.3));
        for message in [
            "PVE returned no data",
            "HTTP 403",
            "Unexpected status 204",
            "Invalid API response",
        ] {
            let err = remote.sample().unwrap_err().to_string();
            assert!(err.starts_with(message), "{err}");
            assert_eq!(remote.last, s.at);
            assert!(remote.prev.contains_key(&5));
        }
        let recovered = remote.sample().unwrap();
        assert!(recovered.inv.guests.is_empty() && remote.prev.is_empty());
        assert_eq!(remote.last, recovered.at);
        server.join().unwrap();
    }

    #[test]
    fn inventory_and_io() {
        let rows = json!([{"type":"qemu","node":"a","vmid":100,"status":"running","netin":80,"netout":200,"uptime":100},
            {"node":"a","type":"lxc","template":1,"vmid":101},{"node":"b","type":"qemu","vmid":102},
            {"node":"a","type":"storage","status":"available","storage":"tank","disk":6,"maxdisk":10}]);
        let inv = parse_inventory(&rows, "a").unwrap();
        assert_eq!(inv.guests.len(), 1);
        assert_eq!(inv.pools[0].ratio(), Some(0.6));
        let mut old = inv.guests[0].clone();
        old.counters[1] = Some(100);
        assert_eq!(
            io(&inv.guests, &HashMap::from([(100, old.clone())]), 10.).0,
            Some((0., 10.))
        );
        old.uptime = 200;
        assert_eq!(io(&inv.guests, &HashMap::from([(100, old)]), 10.).0, None);
    }
    #[test]
    fn guest_io_aggregates_each_pair_independently_across_resets() {
        let running = |id| Guest {
            id,
            status: "running".into(),
            uptime: 20,
            counters: [Some(100); 4],
            ..Guest::default()
        };
        let previous = (1..=4).map(|id| (id, running(id))).collect();
        let mut guests = (1..=5).map(running).collect::<Vec<_>>();
        for g in &mut guests {
            g.counters = [Some(120), Some(140), Some(160), Some(180)];
        }
        guests[1].counters[0] = Some(2); // Network reset, disk deltas still valid.
        guests[2].counters[3] = None; // Missing disk sample, network still valid.
        guests[3].status = "stopped".into();
        // The fifth guest has no prior sample.
        assert_eq!(
            io(&guests, &previous, 2.),
            (Some((20., 40.)), Some((60., 80.)))
        );
        assert_eq!(io(&guests, &previous, 0.), (None, None));
    }

    #[test]
    fn inventory_handles_sparse_records_and_unavailable_storage() {
        let rows = json!([
            {"node":"a","type":"lxc","vmid":"101","name":"db\n01","cpu":"0.25","mem":"NaN"},
            {"node":"a","type":"qemu","template":true,"vmid":102},
            {"node":"a","type":"qemu","name":"no-id"},
            {"node":"a","type":"storage","storage":"small","status":"available","disk":1,"maxdisk":10},
            {"node":"a","type":"storage","storage":"full","status":"available","disk":9,"maxdisk":10},
            {"node":"a","type":"storage","storage":"offline","status":"unknown","disk":0,"maxdisk":10}
        ]);
        let inv = parse_inventory(&rows, "a").unwrap();
        assert_eq!(inv.guests.len(), 1);
        let g = &inv.guests[0];
        assert_eq!((g.id, g.kind, g.name.as_str()), (101, "LXC", "db?01"));
        assert_eq!((g.cpu, g.mem), (Some(0.25), None));
        let pools: Vec<_> = inv
            .pools
            .iter()
            .map(|p| (p.name.as_str(), p.ratio()))
            .collect();
        assert_eq!(
            pools,
            [("offline", None), ("full", Some(0.9)), ("small", Some(0.1))]
        );
        assert!(parse_inventory(&json!({}), "a").is_err());
    }

    #[test]
    fn urls() {
        assert_eq!(
            endpoint("https://node", "a").unwrap(),
            "https://node:8006/api2/json"
        );
        for u in [
            "http://node",
            "https://user@node",
            "https://abc/path",
            "https://node/?x",
        ] {
            assert!(endpoint(u, "a").is_err());
        }
    }
}
