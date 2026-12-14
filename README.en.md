# HALFTONE · Proxmox VE

[简体中文](README.md) · **English** · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md)

HALFTONE is a read-only Rust dashboard for a monitor connected to a Proxmox VE host, a Linux console or an SSH terminal. It draws dithered charts, a CPU heatmap and mirrored I/O graphs, with optional motion.

![Four views rotating with a countdown and simulated data](https://raw.githubusercontent.com/retronew/halftone-pve/main/preview/motion.gif)

[Overview](https://raw.githubusercontent.com/retronew/halftone-pve/main/preview/1080p.png) · [CPU heatmap](https://raw.githubusercontent.com/retronew/halftone-pve/main/preview/compute.png) · [Traffic](https://raw.githubusercontent.com/retronew/halftone-pve/main/preview/flow.png) · [Guests and storage](https://raw.githubusercontent.com/retronew/halftone-pve/main/preview/inventory.png) · [GPU](https://raw.githubusercontent.com/retronew/halftone-pve/main/preview/gpu.png) · [Countdown](#rotation-countdown) · [Keys](#keyboard-shortcuts) · [Remote access](#windows-and-remote-access)

The previews use synthetic data. The GIF plays at a reduced frame rate.

## Quick start

Download the archive for your platform from [GitHub Releases](https://github.com/retronew/halftone-pve/releases/latest). Check it against `SHA256SUMS` from that release. Extract it and open a terminal in the extracted directory.

| Platform | Filename suffix | Try the demo |
| --- | --- | --- |
| Proxmox VE / Linux x86-64 | linux-x86_64-musl.tar.gz | `./halftone --demo --motion glow --theme neon` |
| Windows x86-64 | windows-x86_64.zip | `.\halftone.exe --demo --motion glow --theme neon` |

The top left shows the running version. Check the executable with `--version`. After replacing the file, quit the old process and start it again.

### Try it from source

Install Rust 1.94 or later with Cargo. The demo works without a PVE connection.

~~~sh
git clone https://github.com/retronew/halftone-pve.git
cd halftone-pve
cargo build --release --locked
cargo run --release --locked -- --demo --theme neon --motion glow --rotate 20
~~~

Press **1 / 2 / 3 / 4 / 5** to select a view, **a** for motion, **t** for colors, **?** for help and **q** to quit. On Linux, run `./target/release/halftone` for local metrics.

## A monitor connected to the host

Extract the Linux archive or [build a static executable](#build-from-source). Copy the binary to the host as `halftone`. Log in on the attached monitor and open the directory containing the binary. The host needs no desktop, Rust installation or extra services.

~~~sh
chmod +x ./halftone
./halftone --probe
~~~

| Probe result or environment | Live command | Display |
| --- | --- | --- |
| A mapping such as `tty1 -> /dev/fb0` and `Read-only check passed` | `./halftone --display fb` | Embedded fonts and fine dither patterns |
| `Use --display tty` or SSH | `./halftone` | 16-color blocks on Linux consoles, finer dots on capable terminals |
| Missing glyphs | `./halftone --glyphs ascii --color 16` | Basic characters |

Run `./halftone --display fb --demo` or `./halftone --demo` to preview the layout. A yellow **DEMO** badge marks simulated data. Omit `--demo` for live readings. Connection failures never enable demo mode.

### Framebuffer requirements

- `--probe` reads the virtual terminal (VT) and fbdev settings without drawing or contacting PVE. It cannot confirm write access. Use terminal mode if a guest owns the GPU.
- The [Linux framebuffer](https://docs.kernel.org/fb/api.html) renderer needs an active local `/dev/ttyN` mapped to a writable `/dev/fbN`, 16-, 24- or 32-bit packed true color and at least 640 × 400 pixels. Use a local VT outside SSH, tmux and serial consoles.
- Pixel mode temporarily switches the VT to graphics mode. It preserves the resolution and leaves DRM control unchanged. Exit with **q**, **Esc** or **Ctrl+C** before switching VTs. Forced termination with `SIGKILL` prevents text mode restoration.
- If the probe fails or colors look wrong, use `./halftone --display tty`. Leave GPU bindings, display services and device permissions intact.

## Motion and rotation

Try neon with glow on a dedicated display. Replace `--rotate 20` with `--no-rotate --view overview` to stay on the overview.

~~~sh
./halftone --display fb --motion glow --theme neon --fps 30 --rotate 20
./halftone --display fb --motion smooth --view compute --theme acid --fps 24
./halftone --display fb --motion off --view flow --theme iris
~~~

- `off` redraws on new data, input, resize and rotation events, including the countdown. `smooth` scrolls traces and eases bars and gauges. Pixel mode adds dithered transitions between views and themes. `glow` adds decorative highlights to traces, the ring and the heatmap.
- Framebuffer mode defaults to `smooth` at 24 fps. Terminal mode starts with motion off and targets 12 fps when enabled. Adjust `--fps` from 5 to 60. SSH animation uses more bandwidth.
- `--interval` controls sampling. Changing `--fps` leaves sampling and `pvesh` requests unchanged. Values update on receipt. Charts move toward the latest point for up to two seconds. Slow displays skip late frames. Framebuffer output has no guaranteed vertical synchronization.
- Press **?** to preview all 12 palettes. Set `--theme` to `arcade`, `lagoon`, `ember`, `neon`, `phosphor`, `sakura`, `glacier`, `amber`, `acid`, `iris`, `mono` or `crimson`. Some look similar in 16 colors.

### Rotation countdown

Press **r** to cycle every 30 seconds. Press it again to stop. Start with `--rotate 20` to enable rotation every 20 seconds. The supported range is 5 to 3600 seconds.

> `r auto 00:12 > compute` means the Compute view opens in 12 seconds. The footer shows minutes and seconds. At 112 columns or wider, it also names the next view.

The dashboard and the left panel during playback show each GPU for a full interval, then return to Overview. `> gpu 2/2` means the second card is next. Switching cards with **n** restarts the countdown. Hiding guest readings with **g** keeps the card in rotation.

- Pausing with **Space**, opening help or entering `STALE` puts the timer on `hold`. It resumes with the time left.
- Switching to another view manually restarts the timer. Changing colors or motion preserves it.
- The timer updates once per second, even with motion off or a longer sampling interval. It makes no extra PVE requests.

### Saved display preferences

Interactive sessions remember the palette, dither mode, motion, frame rate, manually selected starting view, rotation and interval, guest sorting and core list preference. Changes are saved after half a second of inactivity and on normal exit. The countdown starts fresh on launch. Automatic page changes, pause, help and the player leave the starting view alone.

- Linux stores `settings.json` for terminals and `settings-fb.json` for the framebuffer under `$XDG_CONFIG_HOME/halftone` (default `~/.config/halftone`). Keep using `--display fb` on a dedicated display. Windows uses `%APPDATA%\halftone\settings.json`.
- Explicit display preferences take priority and are saved. Use `--config FILE` for a separate profile or `--no-config` to start from defaults and skip all settings reads and writes. `--no-rotate` disables rotation and keeps its interval. `--once`, `--png` and redirected output always skip settings.
- The file contains only display preferences. Connection details, tokens and pack paths stay out of it. An invalid file is left intact. HALFTONE uses defaults and reports the problem on exit.

### Views

| View | What to read |
| --- | --- |
| 1 · overview | Host, network, disks, guests and storage |
| 2 · compute | One row per logical CPU, oldest samples on the left and current values on the right. Press **n** for more threads. Charts show one-minute load, I/O wait and temperature, with memory as a fallback. The remote API uses a host utilization heatmap. |
| 3 · flow | Receive and read above the center line, transmit and write below it, on a shared scale. PEAK and MEAN use valid readings. With space and at least two samples, P95 and a histogram show the 95th percentile and relative counts by rate band. |
| 4 · inventory | VM and container status, CPU and memory usage, storage pool capacity, CPU history and disk I/O. Press `n` to page through the lists. |
| 5 · gpu | GPU load, VRAM, power and temperature. Press `n` to switch cards. |

Live history starts empty and holds up to 121 samples. Missing readings appear blank or as `--`. Demo history is prefilled.

### Local GPUs and passthrough

On the Linux host, run `./halftone --gpu-info` to list models, PCI addresses, drivers and available readings. A supported card adds view **5** to both the dashboard and the left panel during playback. With `--no-gpu`, remote `--url` or no supported GPU, the four original views remain. Try `./halftone --demo --view gpu` for synthetic data.

`lspci` supplies model names. Host-managed NVIDIA cards use [nvidia-smi](https://docs.nvidia.com/deploy/nvidia-smi/). [AMD](https://docs.kernel.org/gpu/amdgpu/thermal.html) and [Intel](https://docs.kernel.org/gpu/xe/xe_gt_freq.html) use sysfs and hwmon. Intel may expose only a subset such as clock speed. AMD APU power can include the CPU. Missing values appear as `--`.

For cards bound to `vfio-pci`, HALFTONE reads `/run/halftone/gpu.json` by default. Start with `./halftone --display fb` on the host console or use `--gpu-feed FILE` to override the path. HALFTONE leaves drivers untouched and never connects to guests.

Press **g** on the GPU page to hide or restore readings and charts for all passthrough cards. The dashboard and the left panel during playback share the setting and remember it across restarts. Host GPUs and background collection are unaffected. `VFIO / GUEST` means live readings, `VFIO / HIDDEN` means hidden readings and `PASSTHROUGH` means no fresh snapshot. `--gpu-info` always reports available readings.

Have an external collector atomically replace this regular file on the host, keyed by **host** PCI address. The reader skips symlinks, files over 64 KiB and snapshots older than 10 seconds by modification time. Metrics are optional. Supply both memory values together.

```json
[{"pci":"0000:03:00.0","util_pct":42,"used_mib":1024,"total_mib":98304,"temp_c":54,"watts":176,"limit_w":600,"core_mhz":1700,"mem_mhz":14000,"fan_pct":34,"fan_rpm":1050,"enc_pct":0,"dec_pct":6}]
```

## Data sources

- Local mode reads `/proc` and `/sys` every second by default. The CPU figure is busy time. In `arcade`, blue is user + nice and purple is system, IRQ, soft IRQ and steal. WAIT is separate. LOAD covers 1, 5 and 15 minutes. Temperature requires a compatible CPU sensor. Memory used is `MemTotal - MemAvailable`.
- **LOCAL** means `/usr/bin/pvesh` is present. A worker runs `pvesh get /cluster/resources --output-format json` with a seven-second timeout and ten seconds between requests. Only this node’s VMs, containers and storage appear. Templates are excluded. [Local pvesh requires root](https://github.com/proxmox/pve-docs/blob/master/pvesh.adoc).
- **LINUX** shows host metrics without `pvesh`. When no guests are visible, local mode shows CPU threads. Query failures display the error and cache age. Root and PVE storage may share one device, so avoid adding them together.
- HALFTONE prefers physical interfaces, falling back to the default IPv4 route. It selects whole disks and skips partitions and most stacked devices. Use `ip -br link` and `lsblk -d -o NAME,TYPE,SIZE` to find names. Repeated device options aggregate distinct devices. Choosing a bridge and its physical port can count traffic twice.
- Rates need two samples. `scale` is the CPU chart ceiling. Overview’s `peak` is the highest combined rate in the window. Each disk bar uses the highest read-plus-write sample in its bucket. Capacity bars turn amber at 85% and red at 95%.

~~~sh
./halftone --iface eno1 --disk nvme0n1 --disk nvme1n1 --interval 2
./halftone --once --width 120 --height 36
./halftone --demo --png preview.png --width 1920 --height 1080
~~~

## Windows and remote access

In Windows Terminal, open the extracted directory or `target\release` for a local build. Run `.\halftone.exe --demo --motion glow`. Use at least 72 × 20 cells, preferably 144 × 46. Lists paginate and labels shorten on smaller screens. Windows supports the demo and remote PVE monitoring. It does not collect local Windows metrics.

~~~powershell
.\halftone.exe --url https://pve.example.com:8006 --node pve01 --token-file .\pve.token --ca .\pve-root-ca.pem
~~~

- Replace the example URL and node name. Restrict the token file to the running account. It contains one line, `user@realm!id=secret`. Alternatively set `PVE_TOKEN`. Give a dedicated user and token read access to the required resources. With privilege separation, both must have access. See [PVE permissions](https://github.com/proxmox/pve-docs/blob/master/pveum.adoc).
- The client uses HTTPS, checks hostnames and certificates and disables redirects. Supply a single PEM root certificate with `--ca` if the built-in trust store cannot validate the server. Linux uses `./halftone` with the same arguments.
- **API** reads [node status](https://github.com/proxmox/pve-manager/blob/master/PVE/API2/Nodes.pm) and [cluster resources](https://github.com/proxmox/pve-manager/blob/master/PVE/API2/Cluster.pm) every ten seconds by default. CPU shows BUSY and WAIT. Rates labeled `guests` use byte-counter deltas from visible guests that stayed running. They include internal traffic and can differ from physical devices. Per-thread data and temperature are unavailable. Failed requests mark existing readings `STALE` until a retry succeeds.

## Keyboard shortcuts

| Key | Action |
| --- | --- |
| q / Esc / Ctrl+C | Quit. Esc closes help when open. |
| 1 / 2 / 3 / 4 / 5, Tab / Shift+Tab, left / right | Select a view or move between views |
| ↑ / ↓ during playback | Cycle left panels. Left and right still change clips. |
| a | Cycle off → smooth → glow → prism |
| x | Toggle prism or return to the previous motion mode |
| t / Shift+T | Next or previous theme |
| ? / h | Help and palette samples |
| r | Toggle rotation and the countdown |
| e | Toggle the local player and use left or right to switch clips |
| d | Cycle gradient, dots and hatch in Braille or pixel mode |
| c | Toggle guests and CPU threads locally |
| n | Page through guest and storage lists or CPU threads or switch cards on the GPU page |
| g | Show or hide guest GPU readings on the GPU page. Collection continues. |
| s | Sort guests by CPU or memory |
| Space | Freeze or resume the display while sampling continues |

## Local dithered loops

Use clips you have permission to use. Install FFmpeg or set `FFMPEG` to its executable path, then run this command from the repository root.

~~~sh
cargo run --example pack_loops --release --locked -- my-pack.loops clip1.mp4 clip2.mp4
~~~

Place a single `.loops` file beside the executable. Press **e** to open it, left or right to switch clips, **Space** to pause and **e** or **Esc** to return. Alternatively, start with `./halftone --loops my-pack.loops`. The filename appears on screen. Press **r** during playback to rotate the left panel at the configured interval. Use **↑ / ↓** to cycle through the panels. **1–4** select overview, CPU heatmap, network and disk, or guests and storage. Press **5** for GPU readings. The main dashboard retains its page and remaining time. Panel changes leave playback uninterrupted. Space pauses both sides.

`--motion prism` sweeps colors across charts and clips while labels and warnings keep their colors. Terminals use stepped gradients to limit traffic. Try `--fps 12` over SSH.

Run `./halftone --demo --benchmark --motion prism --rotate 5` for an offline rendering test. Add `--loops my-pack.loops` for the player. The default is 2560×1440 at a simulated 25 fps. After 25 warmup frames the test reports timing percentiles and missed budgets over 500 frames. It skips user settings, PVE sampling and physical display writes.

The packer takes up to ten seconds from each of 1–24 clips, with up to 240 frames after merging consecutive duplicates. Short, silent loops on white backgrounds work best. Playback needs no FFmpeg. Releases include the player without any user media.

## Testing and offline previews

On Linux with `llvm-tools-preview` installed, run `sh scripts/coverage.sh`. CI measures production line coverage with the default tests and fails below the baseline of 3,661 / 3,845.

`cargo test --release --locked` covers chart interpolation, rotation and small layouts. The following command measures 2560 × 1440 software rendering without display writes.

~~~sh
cargo test --release --locked replay -- --ignored --nocapture
~~~

Set `HALFTONE_FRAMES` to an existing empty directory and run the command to export 600 demo PNGs at 1440 × 810. Play them at 30 fps for a 20-second preview. Use `--demo` for public screenshots to avoid exposing host, device and guest names.

## Build from source

Run `cargo test --locked --release` and `cargo build --locked --release` at the repository root. Binaries go to `target/release`. Windows produces a Windows executable by default. To build a static Linux executable from PowerShell with Docker, run the following command.

~~~powershell
docker run --rm -v "${PWD}:/src" -w /src -e CARGO_TARGET_DIR=/tmp/build rust:1.94-alpine sh -ec 'cargo build --locked --release && cp /tmp/build/release/halftone /src/halftone-linux'
~~~

## Releasing

The [release workflow](https://github.com/retronew/halftone-pve/blob/main/.github/workflows/release.yml) runs on version tags such as `v0.4.2`. Update `Cargo.toml`, `Cargo.lock` and the release notes, then commit and push. Tag the matching commit using these commands with `jq` installed.

~~~sh
version=$(cargo metadata --locked --format-version 1 --no-deps | jq -r '.packages[0].version')
git tag -a "v$version" -m "HALFTONE v$version"
git push origin "v$version"
~~~

Both platforms check the tag, run tests and verify the version in a terminal snapshot. Each archive includes all four READMEs. The publish job verifies both archives, generates `SHA256SUMS` and creates the release with the built-in GitHub token.

## Credits

HALFTONE uses Ratatui and Crossterm. [Dither Kit](https://www.tripwire.sh/dither-kit) inspired the visuals. The pixel renderer embeds [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono). See `assets/OFL.txt` or `--font-license` for its license and `THIRD-PARTY.txt` for dependency notices.
