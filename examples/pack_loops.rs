//! Offline packer. No video files, names or other metadata go into the executable.
use anyhow::{Context, Result, ensure};
use std::{env, fs::OpenOptions, io::Write, process::Command};
const N: usize = 320;
const SIZE: usize = N * N;

fn reduce(rgb: &[u8]) -> Vec<u8> {
    let mut out: Vec<_> = rgb
        .chunks_exact(3)
        .map(|v| {
            let (r, g, b) = (v[0] as u32, v[1] as u32, v[2] as u32);
            if g.min(r).min(b) >= 238 {
                return 255;
            }
            if r > 200 && r > g + 115 && r > b + 38 {
                return 34;
            }
            1 + ((r * 54 + g * 183 + b * 19) >> 11) as u8
        })
        .collect();
    // Remove only edge-connected whites, retaining internal highlights.
    let mut todo = vec![];
    for i in 0..N {
        todo.extend([i, SIZE - i - 1, i * N, i * N + N - 1]);
    }
    while let Some(i) = todo.pop() {
        if out[i] != 255 {
            continue;
        }
        out[i] = 0;
        if i >= N {
            todo.push(i - N)
        }
        if i + N < SIZE {
            todo.push(i + N)
        }
        if i % N > 0 {
            todo.push(i - 1)
        }
        if i % N < N - 1 {
            todo.push(i + 1)
        }
    }
    for i in 0..SIZE {
        if out[i] == 255 {
            out[i] = 32
        }
        if out[i] != 0
            && (i >= N && out[i - N] == 0
                || i + N < SIZE && out[i + N] == 0
                || i % N > 0 && out[i - 1] == 0
                || i % N < N - 1 && out[i + 1] == 0)
        {
            out[i] = 33
        }
    }
    out
}

fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let dest = args
        .next()
        .context("Usage: pack_loops OUTPUT.loops CLIP...")?;
    let inputs: Vec<_> = args.collect();
    ensure!(
        (1..=24).contains(&inputs.len()),
        "Provide 1 to 24 short clips"
    );
    let mut header = b"HTL1".to_vec();
    header.push(inputs.len() as u8);
    let mut pixels = vec![];
    for (i, path) in inputs.iter().enumerate() {
        let out=Command::new(env::var_os("FFMPEG").unwrap_or_else(||"ffmpeg".into()))
            .args(["-nostdin","-v","error","-i"]).arg(path)
            .args(["-an","-t","10","-vf","fps=25,scale=320:320:force_original_aspect_ratio=decrease:flags=lanczos,pad=320:320:(ow-iw)/2:(oh-ih)/2:white","-pix_fmt","rgb24","-f","rawvideo","pipe:1"])
            .output().context("Install FFmpeg or set FFMPEG to its executable")?;
        ensure!(
            out.status.success() && !out.stdout.is_empty() && out.stdout.len() % (SIZE * 3) == 0,
            "Cannot decode clip {}",
            i + 1
        );
        let mut holds: Vec<u8> = vec![];
        for bytes in out.stdout.chunks_exact(SIZE * 3) {
            let frame = reduce(bytes);
            if let Some(n) = holds.last_mut()
                && pixels.ends_with(&frame)
                && *n < 255
            {
                *n += 1
            } else {
                ensure!(
                    pixels.len() < SIZE * 240,
                    "More than 240 distinct frames. Use shorter clips."
                );
                holds.push(1);
                pixels.extend(frame);
            }
        }
        println!(
            "Loop {:02}: {} frames, {} ms",
            i + 1,
            holds.len(),
            out.stdout.len() / (SIZE * 3) * 40
        );
        header.push(holds.len() as u8);
        header.extend(holds);
    }
    let mut encoded = header;
    {
        let mut encoder = png::Encoder::new(&mut encoded, N as u32, (pixels.len() / N) as u32);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_filter(png::Filter::NoFilter);
        encoder.set_compression(png::Compression::High);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&pixels)?;
        writer.finish()?;
    }
    ensure!(encoded.len() <= 16 * 1024 * 1024, "Pack exceeds 16 MiB");
    let mut file = OpenOptions::new().write(true).create_new(true).open(dest)?;
    file.write_all(&encoded)?;
    println!("{} bytes", encoded.len());
    Ok(())
}
