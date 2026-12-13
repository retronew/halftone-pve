//! Linux VT + fbdev. Use the current mode only; do not modeset, remap VTs or claim DRM master.
use crate::pixel::Canvas;
use anyhow::{Context, Result, ensure};
use std::{
    fs::{File, OpenOptions},
    io,
    os::{
        fd::AsRawFd,
        unix::fs::{FileExt, FileTypeExt, MetadataExt},
    },
};

// Linux UAPI linux/fb.h. unsigned long is pointer-sized in fb_fix_screeninfo.
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Fix {
    id: [u8; 16],
    start: libc::c_ulong,
    len: u32,
    kind: u32,
    aux: u32,
    visual: u32,
    pan: [u16; 3],
    stride: u32,
    mmio: libc::c_ulong,
    mmio_len: u32,
    accel: u32,
    caps: u16,
    reserved: [u16; 2],
}
#[repr(C)]
#[derive(Default, Clone, Copy, PartialEq, Debug)]
struct Channel {
    offset: u32,
    len: u32,
    msb_right: u32,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Var {
    w: u32,
    h: u32,
    vw: u32,
    vh: u32,
    x: u32,
    y: u32,
    bpp: u32,
    gray: u32,
    channels: [Channel; 4],
    nonstd: u32,
    rest: [u32; 19],
}
#[derive(Clone, Copy, PartialEq, Debug)]
struct Format {
    w: usize,
    h: usize,
    bytes: usize,
    stride: usize,
    start: usize,
    channels: [Channel; 4],
}

impl Format {
    fn native_rgb(&self) -> bool {
        self.bytes == 4
            && self.channels[..3]
                .iter()
                .zip([16, 8, 0])
                .all(|(c, bit)| c.offset == bit && c.len == 8)
            && (self.channels[3].len == 0
                || (self.channels[3].len == 8 && self.channels[3].offset == 24))
    }
}

fn native_bytes(pixels: &mut [u32], opaque: bool) -> &[u8] {
    if opaque {
        for pixel in pixels.iter_mut() {
            *pixel |= 0xff00_0000;
        }
    }
    // SAFETY: u32 has no padding. The returned immutable view has the same
    // lifetime as the exclusive slice and covers precisely its initialized bytes.
    unsafe { std::slice::from_raw_parts(pixels.as_ptr().cast(), std::mem::size_of_val(pixels)) }
}

fn checked(n: libc::c_int) -> io::Result<()> {
    if n < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
fn active() -> Result<u32> {
    let mut vt = [0u16; 3];
    // SAFETY: vt_stat consists of three unsigned shorts.
    checked(unsafe { libc::ioctl(0, 0x5603 as _, &mut vt) })
        .context("Run on the local Linux text console")?;
    Ok(vt[0] as u32)
}
fn console() -> Result<u32> {
    let n = active()?;
    for fd in [0, 1] {
        let dev = std::fs::metadata(format!("/proc/self/fd/{fd}"))?.rdev();
        ensure!(
            libc::major(dev) == 4 && libc::minor(dev) == n,
            "Requires the foreground /dev/tty{n} on both input and output"
        );
    }
    let mut mode = 0i32;
    // SAFETY: KDGETMODE writes an int and returns 0 on success.
    checked(unsafe { libc::ioctl(0, 0x4b3b as _, &mut mode) })?;
    ensure!(mode == 0, "Foreground VT is not in text mode");
    Ok(n)
}
fn set_mode(n: libc::c_ulong) -> io::Result<()> {
    // SAFETY: KDSETMODE takes KD_TEXT (0) or KD_GRAPHICS (1) as an integer.
    checked(unsafe { libc::ioctl(0, 0x4b3a as _, n) })
}
fn format(file: &File) -> Result<Format> {
    let mut f = Fix::default();
    let mut v = Var::default();
    // SAFETY: UAPI-compatible structures above, fully writable for the ioctl call.
    unsafe {
        checked(libc::ioctl(file.as_raw_fd(), 0x4602 as _, &mut f))?;
        checked(libc::ioctl(file.as_raw_fd(), 0x4600 as _, &mut v))?;
    }
    validate(f, v)
}
fn validate(f: Fix, v: Var) -> Result<Format> {
    ensure!(
        f.kind == 0
            && f.visual == 2
            && v.gray == 0
            && v.nonstd == 0
            && matches!(v.bpp, 16 | 24 | 32),
        "Need a 16/24/32-bit packed true-color framebuffer"
    );
    ensure!(
        v.w > 0
            && v.h > 0
            && v.w <= 8192
            && v.h <= 8192
            && v.x.saturating_add(v.w) <= v.vw
            && v.y.saturating_add(v.h) <= v.vh,
        "Invalid geometry"
    );
    let mut seen = 0u64;
    for (i, c) in v.channels.iter().enumerate() {
        if i == 3 && c.len == 0 {
            continue;
        }
        ensure!(
            c.msb_right == 0 && (1..=8).contains(&c.len) && c.offset <= v.bpp - c.len,
            "Unsupported channel layout"
        );
        let mask = ((1u64 << c.len) - 1) << c.offset;
        ensure!(mask & seen == 0, "Overlapping color channels");
        seen |= mask;
    }
    let bytes = (v.bpp / 8) as usize;
    let w = v.w as usize;
    let h = v.h as usize;
    let stride = f.stride as usize;
    ensure!(
        stride <= (1 << 20) && (v.x as usize + w) * bytes <= stride,
        "Invalid line stride"
    );
    let start = v.y as usize * stride + v.x as usize * bytes;
    ensure!(
        start + (h - 1) * stride + w * bytes <= f.len as usize,
        "Framebuffer shorter than display area"
    );
    Ok(Format {
        w,
        h,
        bytes,
        stride,
        start,
        channels: v.channels,
    })
}
fn pack(rgb: &[u32], dst: &mut [u8], f: Format) {
    for (pixel, out) in rgb.iter().zip(dst.chunks_exact_mut(f.bytes)) {
        let mut value = 0u32;
        for (c, bits) in f
            .channels
            .iter()
            .zip([pixel >> 16, (pixel >> 8) & 255, pixel & 255, 255])
        {
            if c.len != 0 {
                value |= (bits >> (8 - c.len)) << c.offset;
            }
        }
        out.copy_from_slice(&value.to_ne_bytes()[..f.bytes]);
    }
}
pub struct Display {
    file: File,
    fmt: Format,
    vt: u32,
    graphics: bool,
    bytes: Vec<u8>,
    pub canvas: Canvas,
}
fn open(write: bool) -> Result<(File, u32, Format, u32)> {
    let vt = console()?;
    let dev = |i: u32| -> Result<File> {
        let file = OpenOptions::new()
            .read(true)
            .write(write)
            .open(format!("/dev/fb{i}"))
            .context("fbdev unavailable or access denied")?;
        let md = file.metadata()?;
        ensure!(
            md.file_type().is_char_device()
                && libc::major(md.rdev()) == 29
                && libc::minor(md.rdev()) == i,
            "Device is not fbdev"
        );
        Ok(file)
    };
    let mut file = dev(0)?;
    let mut mapping = [vt, 0u32];
    // SAFETY: FBIOGET_CON2FBMAP expects two u32 values, console and framebuffer.
    checked(unsafe { libc::ioctl(file.as_raw_fd(), 0x460f as _, &mut mapping) })
        .context("Cannot determine the console framebuffer mapping")?;
    let index = mapping[1];
    ensure!(index < 32, "No mapped framebuffer");
    if index != 0 {
        file = dev(index)?;
    }
    let fmt = format(&file)?;
    Ok((file, vt, fmt, index))
}
pub fn probe() {
    println!(
        "Console framebuffer list\n{}",
        std::fs::read_to_string("/proc/fb")
            .unwrap_or_default()
            .trim()
    );
    match open(false) {
        Ok((_, n, f, i)) => println!(
            "tty{n} -> /dev/fb{i}   {}x{}   {} bpp   stride {}\nRead-only check passed. Try --display fb --demo to confirm write access.",
            f.w,
            f.h,
            f.bytes * 8,
            f.stride
        ),
        Err(e) => println!("Use --display tty. FB check: {e:#}"),
    }
}
impl Display {
    pub fn new() -> Result<Self> {
        let (file, vt, fmt, _) = open(true)?;
        let canvas = Canvas::new(fmt.w, fmt.h)?;
        Ok(Self {
            file,
            vt,
            fmt,
            graphics: false,
            bytes: if fmt.native_rgb() {
                Vec::new()
            } else {
                vec![0; fmt.w * fmt.h * fmt.bytes]
            },
            canvas,
        })
    }
    pub fn show(&mut self) -> Result<()> {
        let f = self.fmt;
        let bytes = if f.native_rgb() {
            native_bytes(&mut self.canvas.rgb, f.channels[3].len != 0)
        } else {
            pack(&self.canvas.rgb, &mut self.bytes, f);
            self.bytes.as_slice()
        };
        ensure!(
            active()? == self.vt && format(&self.file)? == f,
            "Display changed. Restart from the active VT"
        );
        if !self.graphics {
            set_mode(1)?;
            self.graphics = true;
        }
        let len = f.w * f.bytes;
        if f.stride == len {
            self.file.write_all_at(bytes, f.start as u64)?;
        } else {
            for (i, row) in bytes.chunks_exact(len).enumerate() {
                self.file
                    .write_all_at(row, (f.start + i * f.stride) as u64)?;
            }
        }
        Ok(())
    }
}
impl Drop for Display {
    fn drop(&mut self) {
        if self.graphics {
            let _ = set_mode(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn uapi_layout() {
        assert_eq!(size_of::<Var>(), 160);
        if cfg!(target_pointer_width = "64") {
            assert_eq!(size_of::<Fix>(), 80);
        }
    }
    #[test]
    fn native_pixel_layout() {
        let mut pixels = [0x00ff2d13, 0x00abccef];
        assert_eq!(
            native_bytes(&mut pixels, false)[..4],
            0x00ff2d13_u32.to_ne_bytes()
        );
        assert_eq!(
            native_bytes(&mut pixels, true)[4..],
            0xffabccef_u32.to_ne_bytes()
        );
    }
    #[test]
    fn scanlines() {
        let chan = |offset, len| Channel {
            offset,
            len,
            msb_right: 0,
        };
        let mut v = Var {
            w: 2,
            h: 1,
            vw: 3,
            vh: 2,
            x: 1,
            y: 1,
            bpp: 16,
            channels: [chan(11, 5), chan(5, 6), chan(0, 5), Channel::default()],
            ..Default::default()
        };
        let f = Fix {
            len: 16,
            visual: 2,
            stride: 8,
            ..Default::default()
        };
        let fmt = validate(f, v).unwrap();
        assert_eq!(fmt.start, 10);
        let mut bytes = [0; 4];
        pack(&[0xff0000, 0x00ff00], &mut bytes, fmt);
        assert_eq!(bytes, [0, 248, 224, 7]);
        v.x = 2;
        assert!(validate(f, v).is_err());
        v.x = 0;
        v.bpp = 32;
        v.channels = [chan(16, 8), chan(8, 8), chan(0, 8), chan(24, 8)];
        let native = validate(f, v).unwrap();
        assert!(native.native_rgb());
        pack(&[0xabc012], &mut bytes, native);
        assert_eq!(bytes, [0x12, 0xc0, 0xab, 255]);

        v.channels[3] = Channel::default();
        assert!(validate(f, v).unwrap().native_rgb());
        v.channels.swap(0, 2);
        let swapped = validate(f, v).unwrap();
        assert!(!swapped.native_rgb());
        pack(&[0xabc012], &mut bytes, swapped);
        assert_eq!(bytes, [0xab, 0xc0, 0x12, 0]);

        v.channels.swap(0, 2);
        v.bpp = 24;
        assert!(!validate(f, v).unwrap().native_rgb());
        let mut row = [0; 6];
        pack(&[0xabcdef, 0x234567], &mut row, validate(f, v).unwrap());
        assert_eq!(row, [0xef, 0xcd, 0xab, 0x67, 0x45, 0x23]);
        assert!(validate(Fix { stride: 5, ..f }, v).is_err());
        assert!(validate(Fix { len: 13, ..f }, v).is_err());
        v.channels[0] = chan(8, 8);
        assert!(validate(f, v).is_err());
    }
}
