//! Optional, local-only loops. See examples/pack_loops.rs for the offline encoder.
use anyhow::{Context, Result, ensure};
use std::{
    io::Cursor,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

pub const SIDE: usize = 320;
const SIZE: usize = SIDE * SIDE;
const MAX_BYTES: u64 = 16 * 1024 * 1024;

struct Clip {
    first: usize,
    ends: Vec<u64>,
    duration: u64,
    run: u64,
}

pub struct Player {
    pub title: String,
    clips: Vec<Clip>,
    pixels: Arc<[u8]>,
    index: usize,
    elapsed: Duration,
    last: Option<Instant>,
}
#[derive(Clone)]
pub struct Sprite {
    pixels: Arc<[u8]>,
    pub frame: usize,
    pub clip: usize,
    pub count: usize,
    pub colors: [u32; 2],
}
impl Sprite {
    pub fn at(&self, x: usize, y: usize) -> u8 {
        self.pixels[self.frame * SIZE + y * SIDE + x]
    }
}

impl Player {
    /// Only look beside the running executable and only after an explicit key press.
    pub fn discover() -> Option<std::path::PathBuf> {
        let exe = std::env::current_exe().ok()?;
        let mut choices = std::fs::read_dir(exe.parent()?)
            .ok()?
            .flatten()
            .filter(|e| {
                e.file_type().is_ok_and(|t| t.is_file())
                    && e.path().extension().is_some_and(|ext| ext == "loops")
            });
        let first = choices.next()?.path();
        choices.next().is_none().then_some(first)
    }
    pub fn open(path: &Path) -> Result<Self> {
        use std::io::Read;
        let file = std::fs::File::open(path).context("Cannot open animation pack")?;
        let meta = file.metadata()?;
        ensure!(
            meta.is_file() && meta.len() <= MAX_BYTES,
            "Invalid pack size"
        );
        let mut bytes = Vec::new();
        file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
        let mut player = Self::decode(&bytes)?;
        player.title = crate::data::clean(&path.file_stem().unwrap_or_default().to_string_lossy());
        Ok(player)
    }

    fn decode(bytes: &[u8]) -> Result<Self> {
        use std::io::Read;
        ensure!(
            bytes.len() as u64 <= MAX_BYTES && bytes.starts_with(b"HTL1"),
            "Unknown animation format"
        );
        let mut src = &bytes[4..];
        let mut byte = [0u8; 1];
        src.read_exact(&mut byte)?;
        ensure!((1..=24).contains(&byte[0]), "Invalid loop count");
        let mut clips = Vec::new();
        let mut frames = 0;
        for _ in 0..byte[0] {
            src.read_exact(&mut byte)?;
            let n = byte[0] as usize;
            ensure!(n > 0 && frames + n <= 240, "Invalid frame count");
            let mut ends = Vec::new();
            let mut duration = 0;
            for _ in 0..n {
                src.read_exact(&mut byte)?;
                ensure!(byte[0] > 0, "Zero frame duration");
                duration += u64::from(byte[0]) * 40;
                ends.push(duration);
            }
            let run = duration * 3200_u64.div_ceil(duration);
            clips.push(Clip {
                first: frames,
                ends,
                duration,
                run,
            });
            frames += n;
        }
        let mut decoder = png::Decoder::new(Cursor::new(src));
        decoder.set_limits(png::Limits {
            bytes: 32 * 1024 * 1024,
        });
        let mut reader = decoder.read_info()?;
        let info = reader.info();
        ensure!(
            info.width == SIDE as u32
                && info.height == (frames * SIDE) as u32
                && info.bit_depth == png::BitDepth::Eight
                && info.color_type == png::ColorType::Grayscale
                && info.animation_control.is_none()
                && !info.interlaced,
            "Invalid frame sheet"
        );
        let mut pixels = vec![0; frames * SIZE];
        ensure!(
            reader.next_frame(&mut pixels)?.buffer_size() == pixels.len()
                && pixels.iter().all(|v| *v <= 34),
            "Invalid frame data"
        );
        Ok(Self {
            title: String::new(),
            clips,
            pixels: pixels.into(),
            index: 0,
            elapsed: Duration::ZERO,
            last: None,
        })
    }

    pub fn step(&mut self, back: bool) {
        let n = self.clips.len();
        self.index = (self.index + if back { n - 1 } else { 1 }) % n;
        self.elapsed = Duration::ZERO;
        self.last = None;
    }

    pub fn tick(&mut self, now: Instant, playing: bool) {
        let old = self.last;
        self.last = playing.then_some(now);
        if let Some(last) = old {
            let delta = now.saturating_duration_since(last);
            // A suspended display resumes on the current scene.
            if delta.as_secs() < 2 {
                self.elapsed += delta
            }
        }
        let run = Duration::from_millis(self.clips[self.index].run);
        if self.elapsed >= run {
            self.elapsed -= run;
            self.index = (self.index + 1) % self.clips.len();
        }
    }

    /// The sheet stores repeated source frames as durations. Wake on the
    /// next distinct image instead of polling a still clip every few ms.
    pub fn until_change(&self) -> Duration {
        let track = &self.clips[self.index];
        let ms = self.elapsed.as_millis() as u64;
        let end = if track.ends.len() == 1 {
            track.run
        } else {
            let pos = ms % track.duration;
            ms - pos + track.ends[track.ends.partition_point(|end| *end <= pos)]
        };
        Duration::from_millis(end).saturating_sub(self.elapsed)
    }

    pub fn frame(&self) -> usize {
        let track = &self.clips[self.index];
        let ms = self.elapsed.as_millis() as u64 % track.duration;
        track.first + track.ends.partition_point(|end| *end <= ms)
    }

    pub fn sprite(&self, colors: [u32; 2]) -> Sprite {
        Sprite {
            pixels: self.pixels.clone(),
            frame: self.frame(),
            clip: self.index,
            count: self.clips.len(),
            colors,
        }
    }
}

impl Sprite {
    /// Quantize perceptual brightness between two neighboring palette entries.
    pub fn palette(&self) -> [[u32; 16]; 35] {
        use crate::ui::{BG, FG, mix};
        let [a, b] = self.colors;
        let ramp = [
            0x070813,
            mix(BG, a, 0.33),
            mix(BG, a, 0.68),
            a,
            b,
            mix(b, FG, 0.40),
            FG,
        ];
        std::array::from_fn(|l| {
            std::array::from_fn(|cut| match l {
                0 => BG,
                33 => mix(a, FG, 0.55),
                34 => 0xff487a,
                _ => {
                    let value = (l - 1) as f64 / 31.;
                    let strength = (value * 6.0).clamp(0., 6.);
                    ramp[(strength + cut as f64 / 16.) as usize]
                }
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Vec<u8> {
        let mut bytes = b"HTL1\x02\x02\x03\x02\x01\x04".to_vec();
        let mut enc = png::Encoder::new(&mut bytes, SIDE as u32, 3 * SIDE as u32);
        enc.set_color(png::ColorType::Grayscale);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()
            .unwrap()
            .write_image_data(&vec![11; 3 * SIZE])
            .unwrap();
        bytes
    }

    #[test]
    fn invalid_or_truncated_packs_are_rejected() {
        for input in [
            b"".as_slice(),
            b"HTL1\x00",
            b"HTL1\x01\xff",
            b"HTL1\x01\x01\x00",
            b"HTL1\x01\x01\x05",
        ] {
            assert!(Player::decode(input).is_err());
        }
    }
    #[test]
    fn local_timing_pause_and_wrap() {
        let mut p = Player::decode(&fixture()).unwrap();
        let t = Instant::now();
        p.tick(t, true);
        assert_eq!(p.frame(), 0);
        assert_eq!(p.until_change(), Duration::from_millis(120));
        p.tick(t + Duration::from_millis(120), false);
        assert_eq!(p.frame(), 1);
        assert_eq!(p.until_change(), Duration::from_millis(80));
        p.tick(t + Duration::from_secs(5), true);
        assert_eq!(p.frame(), 1);
        p.tick(t + Duration::from_millis(5080), true);
        assert_eq!(p.frame(), 0);
        for secs in 6..=9 {
            p.tick(t + Duration::from_secs(secs), true);
        }
        assert_eq!(p.frame(), 2);
        p.step(false);
        assert_eq!(p.frame(), 0);
        p.step(true);
        assert_eq!(p.frame(), 2);
        assert_eq!(p.sprite([1, 2]).at(0, 0), 11);
    }

    #[test]
    fn resuming_a_suspended_display_does_not_skip_a_clip() {
        let mut player = Player::decode(&fixture()).unwrap();
        let t = Instant::now();
        player.tick(t, true);
        player.tick(t + Duration::from_millis(80), true);
        player.tick(t + Duration::from_millis(9080), true);
        assert_eq!(player.frame(), 0);
        assert_eq!(player.until_change(), Duration::from_millis(40));
        player.tick(t + Duration::from_millis(9120), true);
        assert_eq!(player.frame(), 1);
    }

    #[test]
    fn dither_modes_change_the_chart_and_clip_without_changing_the_readings() {
        use crate::{data::Model, glyph, pixel::Canvas, ui};
        let model = Model::demo(Duration::from_secs(1));
        let player = Player::decode(&fixture()).unwrap();
        let mut canvas = Canvas::new(960, 540).unwrap();
        let (w, h) = canvas.layout();
        let mut outputs = Vec::new();
        for mode in 0..ui::MODES.len() {
            let v = ui::View {
                player: true,
                mode,
                ..Default::default()
            };
            let scene = ui::build(w, h, &model, &v, "pixel").with_player(Some(&player), &v);
            let split = canvas.player_edge(&scene);
            let labels = scene.buf.clone();
            canvas.draw(&scene);
            let dots = glyph::render(scene, "braille", "256");
            let mut clip = Vec::new();
            for row in canvas.rgb.chunks_exact(canvas.w) {
                clip.extend_from_slice(&row[split..]);
            }
            for (other_labels, other_dots, other_clip) in &outputs {
                assert_eq!(&labels, other_labels);
                assert!(
                    &dots != other_dots,
                    "duplicate braille chart for mode {mode}"
                );
                assert!(&clip != other_clip, "duplicate pixel clip for mode {mode}");
            }
            outputs.push((labels, dots, clip));
        }
    }
}
