//! Only persist display choices. Never serialize Args, sampled data or player state.
use crate::{Args, ui};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

pub struct Preferences {
    pub view: ui::View,
    pub fps: u32,
    pub seconds: u32,
}

fn index(names: &[&str], name: &str) -> Option<usize> {
    names.iter().position(|n| *n == name)
}

impl Preferences {
    fn defaults(fb: bool) -> Self {
        Self {
            view: ui::View {
                motion: usize::from(fb),
                ..Default::default()
            },
            fps: if fb { 24 } else { 12 },
            seconds: 30,
        }
    }

    fn decode(data: &Value) -> Option<Self> {
        let name = |key: &str, names: &[&str]| index(names, data[key].as_str()?);
        let fps = u32::try_from(data["fps"].as_u64()?).ok()?;
        let seconds = u32::try_from(data["rotate_seconds"].as_u64()?).ok()?;
        if data["version"] != 1 || !(5..=60).contains(&fps) || !(5..=3600).contains(&seconds) {
            return None;
        }
        Some(Self {
            fps,
            seconds,
            view: ui::View {
                screen: name("view", &ui::VIEWS)?,
                theme: name("theme", &ui::THEME_NAMES)?,
                mode: name("mode", &ui::MODES)?,
                motion: name("motion", &ui::MOTIONS)?,
                rotate: data["rotate"].as_bool()?,
                mem_sort: data["sort_by_memory"].as_bool()?,
                cores: data["cores"].as_bool()?,
                hide_guest_gpu: data
                    .get("hide_guest_gpu")
                    .unwrap_or(&Value::Bool(false))
                    .as_bool()?,
                ..Default::default()
            },
        })
    }

    fn encode(&self) -> Value {
        let v = &self.view;
        let mut data = json!({
            "version": 1,
            "theme": ui::THEME_NAMES[v.theme],
            "mode": ui::MODES[v.mode],
            "motion": ui::MOTIONS[v.motion],
            "view": ui::VIEWS[v.screen],
            "rotate": v.rotate,
            "rotate_seconds": self.seconds,
            "fps": self.fps,
            "sort_by_memory": v.mem_sort,
            "cores": v.cores,
        });
        // Keep existing v1 settings byte-compatible when readings are visible.
        if v.hide_guest_gpu {
            data["hide_guest_gpu"] = Value::Bool(true);
        }
        data
    }

    fn apply(&mut self, args: &Args) {
        let v = &mut self.view;
        // Clap has already checked all explicitly supplied names and ranges.
        for (arg, names, dest) in [
            (&args.theme, ui::THEME_NAMES.as_slice(), &mut v.theme),
            (&args.motion, ui::MOTIONS.as_slice(), &mut v.motion),
            (&args.mode, ui::MODES.as_slice(), &mut v.mode),
            (&args.view, ui::VIEWS.as_slice(), &mut v.screen),
        ] {
            if let Some(name) = arg {
                *dest = index(names, name).unwrap();
            }
        }
        if let Some(seconds) = args.rotate {
            self.seconds = seconds;
            v.rotate = true;
        } else if args.no_rotate {
            v.rotate = false;
        }
        self.fps = args.fps.unwrap_or(self.fps);
        v.player = args.loops.is_some();
        if v.player && args.view.as_deref() == Some("gpu") {
            v.panel = ui::GPU;
        }
    }

    // Automatic rotation must never change the user's chosen starting page.
    pub fn remember(&mut self, current: &ui::View, key: char) {
        let screen = self.view.screen;
        self.view = current.clone();
        if current.player || !matches!(key, '1'..='5' | '<' | '>') {
            self.view.screen = screen;
        }
    }
}

fn default_path(fb: bool) -> Option<PathBuf> {
    let dir = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    #[cfg(windows)]
    let root = dir("APPDATA");
    #[cfg(not(windows))]
    let root = dir("XDG_CONFIG_HOME").or_else(|| dir("HOME").map(|h| h.join(".config")));
    Some(root?.join("halftone").join(if fb {
        "settings-fb.json"
    } else {
        "settings.json"
    }))
}

fn read(path: &Path) -> Result<Option<Preferences>> {
    let meta = match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        result => result?,
    };
    ensure!(
        meta.is_file() && meta.len() <= 16384,
        "expected a small regular file"
    );
    let mut bytes = Vec::new();
    fs::File::open(path)?.take(16385).read_to_end(&mut bytes)?;
    let mut data: Value = serde_json::from_slice(&bytes)
        .ok()
        .context("invalid JSON")?;
    let prefs = Preferences::decode(&data).context("unsupported or invalid settings")?;
    if data["hide_guest_gpu"] == false {
        data.as_object_mut().unwrap().remove("hide_guest_gpu");
    }
    ensure!(prefs.encode() == data, "unexpected settings fields");
    Ok(Some(prefs))
}

fn write(path: &Path, data: &Value) -> Result<()> {
    let dir = path.parent().context("invalid path")?;
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".halftone-{}.tmp", std::process::id()));
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&tmp)?;
    let result = (|| -> Result<()> {
        serde_json::to_writer_pretty(&mut file, data)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[derive(Default)]
pub struct Store {
    path: Option<PathBuf>,
    saved: Value,
    warning: Option<anyhow::Error>,
}

impl Store {
    pub fn load(args: &Args, snapshot: bool) -> (Preferences, Self) {
        let fb = args.display == "fb";
        let mut prefs = Preferences::defaults(fb);
        let mut store = Self::default();
        if !snapshot && !args.no_config {
            if let Some(path) = args.config.clone().or_else(|| default_path(fb)) {
                match read(&path).with_context(|| path.display().to_string()) {
                    Ok(saved) => {
                        if let Some(previous) = saved {
                            prefs = previous;
                            store.saved = prefs.encode();
                        }
                        store.path = Some(path);
                    }
                    Err(e) => store.warning = Some(e),
                }
            } else {
                store.warning = Some(anyhow::anyhow!("no configuration directory available"));
            }
        }
        prefs.apply(args);
        (prefs, store)
    }

    pub fn save(&mut self, prefs: &Preferences) {
        let Some(path) = &self.path else { return };
        let data = prefs.encode();
        if self.saved == data {
            return;
        }
        match write(path, &data).with_context(|| path.display().to_string()) {
            Ok(()) => self.saved = data,
            Err(e) => {
                self.warning = Some(e);
                self.path = None;
            }
        }
    }

    pub fn report(self) {
        if let Some(e) = self.warning {
            eprintln!("HALFTONE / settings were not saved / {e:#}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn preferences_round_trip_without_runtime_state() {
        let mut prefs = Preferences::defaults(false);
        prefs.apply(&Args::parse_from([
            "app",
            "--theme",
            "iris",
            "--mode",
            "hatch",
            "--view",
            "compute",
            "--motion",
            "glow",
            "--fps",
            "23",
            "--rotate",
            "12",
            "--loops",
            "private.loops",
        ]));
        let mut view = prefs.view.clone();
        for key in ['s', 'c', 'r', 'n', ' ', '?'] {
            view.press(key);
            prefs.remember(&view, key);
        }
        let data = prefs.encode();
        assert_eq!(
            data,
            json!({
                "version": 1, "theme":"iris", "mode":"hatch", "view":"compute", "motion":"glow",
                "fps":23, "rotate":false, "rotate_seconds":12, "sort_by_memory":true, "cores":true
            })
        );
        let mut restored = Preferences::decode(&data).unwrap();
        assert_eq!(restored.encode(), data);
        let v = &restored.view;
        assert!(!v.paused && !v.help && !v.player && v.page == 0);
        restored.apply(&Args::parse_from([
            "app", "--theme", "arcade", "--rotate", "35",
        ]));
        assert_eq!(restored.view.theme, 0);
        assert!(restored.view.rotate);
        restored.apply(&Args::parse_from(["app", "--no-rotate"]));
        assert!(!restored.view.rotate);
        assert_eq!(restored.seconds, 35);
    }

    #[test]
    fn inventory_is_restored_after_switching_player_panels() {
        let mut prefs = Preferences::defaults(true);
        let mut current = prefs.view.clone();
        current.press('4');
        prefs.remember(&current, '4');
        current.player = true;
        current.press('2');
        prefs.remember(&current, '2');
        let saved = prefs.encode();
        assert_eq!(saved["view"], "inventory");
        let restored = Preferences::decode(&saved).unwrap();
        assert_eq!(restored.view.screen, 3);
        assert!(!restored.view.player);
    }

    #[test]
    fn only_manual_navigation_changes_the_saved_view() {
        let mut prefs = Preferences::defaults(true);
        let mut current = prefs.view.clone();
        current.press('>'); // timer
        current.press('t');
        prefs.remember(&current, 't');
        assert_eq!(prefs.view.screen, 0);
        assert_eq!(prefs.view.theme, 1);
        current.press('2'); // explicitly choose the page already showing
        prefs.remember(&current, '2');
        assert_eq!(prefs.view.screen, 1);
        assert_eq!((prefs.view.motion, prefs.fps), (1, 24));
        current.advance();
        current.player = true;
        current.press('3');
        prefs.remember(&current, '3');
        assert_eq!(prefs.view.screen, 1);
        current.press('x');
        prefs.remember(&current, 'x');
        let saved = Preferences::decode(&prefs.encode()).unwrap();
        assert!(saved.view.motion == ui::PRISM && !saved.view.player && saved.view.screen == 1);
    }

    #[test]
    fn invalid_numbers_and_names_do_not_reach_the_renderer() {
        for (key, value) in [
            ("version", json!(2)),
            ("fps", json!(0)),
            ("rotate_seconds", json!(3601)),
            ("theme", json!("unknown")),
            ("rotate", json!("yes")),
            ("hide_guest_gpu", json!("no")),
            ("view", json!(null)),
        ] {
            let mut data = Preferences::defaults(false).encode();
            data[key] = value;
            assert!(Preferences::decode(&data).is_none());
        }
    }

    #[test]
    fn file_restore_overrides_bypass_and_preservation() {
        let dir = env::temp_dir().join(format!(
            "halftone-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("nested/settings.json");
        let args = Args::parse_from(["app", "--config", path.to_str().unwrap()]);
        let (mut prefs, mut store) = Store::load(&args, false);
        prefs.view.theme = 2;
        store.save(&prefs);
        let previous = prefs.encode();
        assert!(previous.get("hide_guest_gpu").is_none());
        assert!(!read(&path).unwrap().unwrap().view.hide_guest_gpu);
        prefs.view.hide_guest_gpu = true;
        store.save(&prefs);
        assert!(read(&path).unwrap().unwrap().view.hide_guest_gpu);
        let mut explicit = previous.clone();
        explicit["hide_guest_gpu"] = json!(false);
        fs::write(&path, explicit.to_string()).unwrap();
        assert!(!read(&path).unwrap().unwrap().view.hide_guest_gpu);
        prefs.view.hide_guest_gpu = false;
        prefs.view.theme = 3;
        store.save(&prefs);
        assert!(store.warning.is_none());
        assert_eq!(Store::load(&args, false).0.view.theme, 3);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let (snap, mut no_store) = Store::load(&args, true);
        assert_eq!(snap.view.theme, 0);
        no_store.save(&snap);
        assert_eq!(Store::load(&args, false).0.view.theme, 3);
        let disabled = Args::parse_from(["app", "--no-config", "--display", "fb"]);
        assert!(Store::load(&disabled, false).1.path.is_none());
        assert!(Args::try_parse_from(["app", "--config", "settings.json", "--no-config"]).is_err());
        assert!(Args::try_parse_from(["app", "--rotate", "5", "--no-rotate"]).is_err());
        for contents in ["not JSON", r#"{"unrelated":true}"#] {
            fs::write(&path, contents).unwrap();
            let (defaults, mut bad) = Store::load(&args, false);
            assert!(bad.warning.is_some());
            assert_eq!(defaults.view.theme, 0);
            bad.save(&defaults);
            assert_eq!(fs::read_to_string(&path).unwrap(), contents);
        }
        // A directory appearing between load and save must survive a failed rename.
        fs::remove_file(&path).unwrap();
        let (prefs, mut store) = Store::load(&args, false);
        fs::create_dir(&path).unwrap();
        store.save(&prefs);
        assert!(store.warning.is_some() && store.path.is_none());
        assert!(path.is_dir());
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        fs::remove_dir(&path).unwrap();
        store.save(&prefs);
        assert!(!path.exists(), "failed store should not retry on exit");
        fs::remove_dir_all(dir).unwrap();
    }
}
