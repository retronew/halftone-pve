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
