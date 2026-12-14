# HALFTONE · Proxmox VE

**简体中文** · [English](README.en.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md)

用 Rust 编写的只读看板，支持 Linux 文字控制台、SSH 和显卡直连显示器。可查看点阵曲线、逐线程热力图和双向流量，按需开启动效。

![HALFTONE 使用模拟指标演示四个页面的轮播与倒计时](https://raw.githubusercontent.com/retronew/halftone-pve/main/preview/motion.gif)

[总览](https://raw.githubusercontent.com/retronew/halftone-pve/main/preview/1080p.png) · [逐线程热图](https://raw.githubusercontent.com/retronew/halftone-pve/main/preview/compute.png) · [双向流量](https://raw.githubusercontent.com/retronew/halftone-pve/main/preview/flow.png) · [来宾与存储](https://raw.githubusercontent.com/retronew/halftone-pve/main/preview/inventory.png) · [GPU](https://raw.githubusercontent.com/retronew/halftone-pve/main/preview/gpu.png) · [轮播倒计时](#轮播倒计时) · [快捷键](#快捷键) · [远程查看](#windows-演示和远程查看)

预览图只含程序生成的模拟指标，GIF 已降帧以便网页播放。

## 快速开始

从 [GitHub Releases](https://github.com/retronew/halftone-pve/releases/latest) 下载与你的系统匹配的程序。也可在下方自行构建。请用同一发行页上的 SHA256SUMS 核对下载文件。

| 平台 | 文件名后缀 | 解压后在终端试用 |
| --- | --- | --- |
| Proxmox VE / Linux x86-64 | linux-x86_64-musl.tar.gz | `./halftone --demo --motion glow --theme neon` |
| Windows x86-64 | windows-x86_64.zip | `.\halftone.exe --demo --motion glow --theme neon` |

左上角显示当前进程版本，与启动该进程的可执行文件的 `--version` 一致。替换程序后需要退出旧进程并重新启动。

### 从源码快速试用

安装 Rust 1.94 或更高版本，使用 Cargo 构建。首次试用无需连接 PVE。

~~~sh
git clone https://github.com/retronew/halftone-pve.git
cd halftone-pve
cargo build --release --locked
cargo run --release --locked -- --demo --theme neon --motion glow --rotate 20
~~~

按 **1 / 2 / 3 / 4 / 5** 切页，**a** 切换动效，**t** 换色，**?** 显示主题与按键，**q** 退出。Linux 上直接运行 `./target/release/halftone` 读取本机指标。

## 在显卡直连的 PVE 机器上运行

下载并解压 Linux 发行包，或按[从源码构建](#从源码构建)中的 Docker 命令生成静态可执行文件。将 Linux 程序复制到 PVE 并命名为 halftone。在直连显示器上登录，进入文件所在目录。目标主机无需安装桌面、Rust 工具链或额外服务。

~~~sh
chmod +x ./halftone
./halftone --probe
~~~

根据输出选择显示方式。

| 检测输出 | 实时看板命令 | 效果 |
| --- | --- | --- |
| 出现 tty1 → /dev/fb0 等映射，并显示 Read-only check passed | `./halftone --display fb` | 利用当前帧缓冲按像素绘制，内置字体、细点阵与斜纹 |
| 提示 Use --display tty 或通过 SSH 登录 | `./halftone` | Linux 文字控制台默认用 16 色方块，现代 SSH 终端可用更细的点阵 |
| 符号显示不全 | `./halftone --glyphs ascii --color 16` | 使用基础字符 |

先看视觉效果可运行 `./halftone --display fb --demo` 或 `./halftone --demo`。黄色 DEMO 代表模拟数据。去掉 --demo 才是本机采集。按 **q** 退出。程序不会因未连上 PVE 而自动显示模拟值。

--probe 仅读取当前 VT 和 fbdev 参数，不写屏、不请求 PVE。它无法保证实际写权限。若显示设备不支持写入或不对宿主机开放，可直接使用终端模式。显卡已直通虚拟机且宿主机不再控制该输出口时，本程序不会从虚拟机夺回控制权。

### 直连屏工作方式

- 使用 [Linux framebuffer](https://docs.kernel.org/fb/api.html) 当前分辨率软件绘制。要求本机活动的 /dev/ttyN 和映射的可写 /dev/fbN，支持 16、24、32 位 packed true-color，最小 640 × 400。没有安装图形桌面的依赖。不要在 SSH、tmux 或串口中启动 fb 模式。
- 进入像素模式时临时将当前 VT 置为图形显示，按 q、Esc、Ctrl+C 或正常终止时恢复文字显示。此模式不更改显示器分辨率，不使用 DRM 独占模式。正常退出后再切换 VT。请避免强制杀死进程，SIGKILL 无法执行恢复代码。
- 如果 --probe 报错或看到颜色异常，先回文字控制台运行 `./halftone --display tty`。不要为运行看板解绑 GPU、停用其他图形服务或对设备开放全局写权限。

## 动效和轮播

建议在直连显示器试用霓虹主题和流光。想固定显示总览，可把 `--rotate 20` 换成 `--no-rotate --view overview`。

~~~sh
./halftone --display fb --motion glow --theme neon --fps 30 --rotate 20
./halftone --display fb --motion smooth --view compute --theme acid --fps 24
./halftone --display fb --motion off --view flow --theme iris
~~~

- off 只在新数据、按键、尺寸改变、轮播或倒计时更新时重画。smooth 让历史曲线连续移动，柱形和进度条缓动，像素模式切页、切主题有点阵过渡。glow 再叠加曲线扫光、环形高光和热图扫光。扫光是视觉效果，不表示告警或负载高低。
- --display fb 默认 smooth，目标 24 帧/秒。普通终端默认 off，打开动效时目标 12 帧/秒。--fps 可设 5 到 60，按设备性能调整。Linux 文字控制台颜色、图形精度有限，优先使用 fb。SSH 的动态刷新会消耗额外带宽。
- 动效只改变绘制。数值按真实采样更新，曲线向最新点滚动，最长过渡 2 秒。--interval 控制数据采样间隔，--fps 不改变采样或 pvesh 请求频率。写屏慢时跳过落后的帧。帧缓冲不保证垂直同步。
- 任一页面都可按 ? 查看 12 套配色。可传入 --theme arcade、lagoon、ember、neon、phosphor、sakura、glacier、amber、acid、iris、mono 或 crimson。16 色终端下某些色彩会相近。

### 轮播倒计时

按 **r** 开启自动轮播，再按一次关闭。默认每 30 秒切换一次，启动时指定 `--rotate 20` 可直接开启并设为 20 秒，范围为 5 到 3600 秒。

> `r auto 00:12 > compute` 表示还有 12 秒切到计算页。底栏按分、秒倒计时，宽度达到 112 列时还会显示下一页名称。

主看板和动画左侧都会按顺序展示每张显卡，每张停留一个完整间隔，最后一张结束后回到总览。`> gpu 2/2` 表示下一张是第 2 张显卡。按 **n** 手动切卡会重新计时，按 **g** 隐藏虚拟机读数仍会保留这张卡。

- 按空格暂停、打开帮助或数据标记为 `STALE` 时，底栏显示 `hold` 并保留剩余时间，恢复后继续。
- 手动切到另一页会重新计时。切换主题和动效不打断倒计时。
- 即使关闭动效或采样间隔超过一秒，倒计时也会每秒更新，不额外请求 PVE。

### 记住显示设置

交互模式会保存主题、点阵样式、动效、帧率、手动选择的起始页、轮播开关和间隔、来宾排序及核心列表偏好。最后一次调整后约半秒自动保存，正常退出时也会保存。下次启动会重新倒计时。自动翻页、暂停、帮助和播放器状态不影响起始页。

- Linux 在 `$XDG_CONFIG_HOME/halftone`（默认 `~/.config/halftone`）下保存，普通终端用 `settings.json`，直连屏幕用 `settings-fb.json`。直连屏幕仍需加 `--display fb`。Windows 使用 `%APPDATA%\halftone\settings.json`。
- 启动参数优先，也会保存。用 `--config FILE` 指定单独的配置文件，或加 `--no-config` 临时使用默认值并跳过读写。`--no-rotate` 关闭轮播，保留间隔。`--once`、`--png` 和重定向输出始终跳过配置。
- 配置只包含显示偏好，不含连接信息、令牌和动画路径。文件损坏时保留原文件并使用默认值，退出时提示。

### 看板页面

| 页面 | 主要指标 |
| --- | --- |
| 1 · overview | 主机、网络、磁盘、来宾及存储总览 |
| 2 · compute | 逻辑 CPU 热力图，每行一线程，从左到右由旧到新，右侧给出当前值。窄屏用 n 翻页。附 1 分钟负载曲线、I/O 等待和温度趋势。没有温度时改为内存，远程 API 显示主机各项占用率热力图 |
| 3 · flow | 网络收发和磁盘读写使用镜像曲线，上方接收或读，下方发送或写。两侧共用纵轴。PEAK 与 MEAN 分别为有效样本的最高值和算术平均值。空间足够并有至少两笔有效读数时显示 P95 和直方图，横轴为从 0 到图表上限的速率，柱高表示各区间的相对样本数 |
| 4 · inventory | 虚拟机与容器的状态、CPU 和内存占用，存储池用量，以及 CPU 和磁盘读写趋势。按 `n` 翻页 |
| 5 · gpu | 显卡负载、显存、功耗和温度。按 `n` 切换显卡。 |

启动时真实数据从空白历史开始积累，最多保留 121 个点。缺失指标显示空白或 --。演示模式预填历史。

### 本机 GPU 与直通

在 Linux 宿主机上运行 `./halftone --gpu-info` 可查看型号、PCI 地址、驱动和可读指标。检测到支持的显卡后，主看板和动画左侧都会增加第 **5** 页。使用 `--no-gpu`、远程 `--url` 或没有显卡时仍为四页。可用 `./halftone --demo --view gpu` 查看模拟数据。

`lspci` 用于识别型号。宿主机驱动管理的 NVIDIA 卡通过 [nvidia-smi](https://docs.nvidia.com/deploy/nvidia-smi/) 采集。[AMD](https://docs.kernel.org/gpu/amdgpu/thermal.html) 和 [Intel](https://docs.kernel.org/gpu/xe/xe_gt_freq.html) 读取 sysfs 和 hwmon。Intel 可能仅提供频率等部分指标，AMD APU 的功耗可能包含 CPU。缺失值显示为 `--`。

绑定 `vfio-pci` 的显卡默认从宿主机的 `/run/halftone/gpu.json` 读取指标。直接运行 `./halftone --display fb` 即可，`--gpu-feed FILE` 可指定其他路径。HALFTONE 不连接虚拟机，也不改动驱动。

在 GPU 页按 **g** 隐藏或恢复所有直通卡的实时读数和图表。此设置在主看板和动画左侧共享，重启后保留。宿主机显卡和后台采集不受影响。`VFIO / GUEST` 表示已收到数据，`VFIO / HIDDEN` 表示已隐藏，`PASSTHROUGH` 表示没有新鲜数据。`--gpu-info` 始终列出当前可读的指标。

由外部采集器定期原子替换该文件，按**宿主机** PCI 地址匹配。仅接受 64 KiB 以内、修改时间不超过 10 秒的普通文件，不跟随文件符号链接。下例中的指标均可省略，显存用量和总量应成对提供。

```json
[{"pci":"0000:03:00.0","util_pct":42,"used_mib":1024,"total_mib":98304,"temp_c":54,"watts":176,"limit_w":600,"core_mhz":1700,"mem_mhz":14000,"fan_pct":34,"fan_rpm":1050,"enc_pct":0,"dec_pct":6}]
```

## 数据来自哪里

- 本机每秒读取 Linux 的 /proc 和 /sys。CPU 大字显示忙碌比例，默认 arcade 配色中蓝色是 user + nice，紫色是 system、irq、softirq 与 steal，WAIT 单列。LOAD 是 1、5、15 分钟负载。温度只在发现兼容的 CPU 传感器时显示。内存使用量为 MemTotal 减 MemAvailable。
- 顶部 LOCAL 表示检测到 /usr/bin/pvesh。独立线程只执行 `pvesh get /cluster/resources --output-format json`，单次最多等待 7 秒，两次请求间隔 10 秒。仅展示当前节点的 VM、LXC 和存储，排除模板。[pvesh 本地调用需要 root](https://github.com/proxmox/pve-docs/blob/master/pvesh.adoc)。建议在已有权限的控制台运行，或使用下方只读 API。
- 顶部 LINUX 表示没有检测到 pvesh，仍会展示真实主机数据。没有来宾时本机显示逻辑 CPU。查询失败会提示错误及缓存时长。存储根分区与某个 PVE 存储可能来自同一底层设备，不要合计。
- 网络默认优先物理口，找不到时尝试默认 IPv4 路由接口。磁盘选常见整盘设备，跳过分区和多数叠加设备。可用 `ip -br link` 和 `lsblk -d -o NAME,TYPE,SIZE` 查看设备名称。重复指定的不同设备会合计，避免同时选择同一流量经过的网桥和物理口。
- 吞吐量首次需要两次采样。图表保留最近 121 个样本。scale 是 CPU 纵轴上限，总览的 peak 是当前时间窗内两个方向相加的最高速率。磁盘每列取对应区间读写之和最高的样本。容量达到 85% 和 95% 时进度条分别变橙、变红。

~~~sh
./halftone --iface eno1 --disk nvme0n1 --disk nvme1n1 --interval 2
./halftone --once --width 120 --height 36
./halftone --demo --png preview.png --width 1920 --height 1080
~~~

## Windows 演示和远程查看

在 Windows Terminal 中进入解压目录，运行 `.\halftone.exe --demo --motion glow`。自行编译时先进入 `target\release`。最小 72 列 × 20 行，推荐 144 × 46。窗口太窄时部分文本会缩短，列表自动分页。Windows 版可使用远程模式，不采集本机 Windows 数据。

~~~powershell
.\halftone.exe --url https://pve.example.com:8006 --node pve01 --token-file .\pve.token --ca .\pve-root-ca.pem
~~~

- 将示例地址和节点名替换为实际值。令牌文件仅运行账户可读，内容为单行 `user@realm!id=secret`，也支持 PVE_TOKEN 环境变量。使用具有相应资源只读权限的专用用户和令牌。启用权限分离时实际权限取两者交集，参阅 [PVE 权限文档](https://github.com/proxmox/pve-docs/blob/master/pveum.adoc)。
- 只走 HTTPS，验证主机名和证书，禁用重定向。--ca 指向单张 PEM 根证书，使用程序内置信任库能验证的公有证书时可省略。Linux 远程用法相同，把可执行文件换为 ./halftone。
- 顶部 API 表示每 10 秒读取 [节点状态](https://github.com/proxmox/pve-manager/blob/master/PVE/API2/Nodes.pm)和[集群资源](https://github.com/proxmox/pve-manager/blob/master/PVE/API2/Cluster.pm)。CPU 图为 BUSY 与 WAIT。网络和磁盘标注 guests，统计连续运行且可见来宾的累计字节差值，包含内部通信，与物理端口和物理盘的吞吐量有差异。远程不显示逐核数据和温度。断线时显示错误并重试，已有画面会标为 STALE。

## 快捷键

| 键 | 功能 |
| --- | --- |
| q / Esc / Ctrl+C | 退出看板。帮助页按 Esc 返回 |
| 1 / 2 / 3 / 4 / 5，Tab / Shift+Tab，左右方向键 | 选择页面，向前或向后切换 |
| ↑ / ↓（播放时） | 切换左侧面板，左右键仍切换动画片段 |
| a | 关闭 → 平滑 → 流光 → 炫彩，循环切换 |
| x | 切换炫彩模式，再按一次返回之前的动效 |
| t / Shift+T | 下一套或上一套主题 |
| ? / h | 帮助和主题色卡 |
| r | 开关自动轮播和底栏倒计时 |
| e | 打开或退出本地动画，左右键切换片段 |
| d | 细点阵和像素模式下切换渐变、点阵、斜纹 |
| c | 来宾列表和逻辑 CPU 视图切换，仅本机 |
| n | 来宾、存储池和 CPU 线程各自翻到下一页，在 GPU 页切换显卡 |
| g | 在 GPU 页显示或隐藏虚拟机显卡读数，保留后台采集 |
| s | 按来宾 CPU 或内存使用量排序 |
| 空格 | 冻结或恢复画面，后台继续采样 |

## 本地点阵动画

只用你有权使用的短片。安装 FFmpeg 后在源码目录运行下面的命令。也可用环境变量 `FFMPEG` 指定可执行文件路径。

~~~sh
cargo run --example pack_loops --release --locked -- my-pack.loops clip1.mp4 clip2.mp4
~~~

将一个 `.loops` 文件放在程序旁边，按 **e** 打开，左右键切换片段，空格暂停，**e** 或 **Esc** 返回。可用 `./halftone --loops my-pack.loops` 指定文件并直接打开。文件名会出现在屏幕上。播放时按 **r** 让左侧按原间隔自动轮播，按 **↑ / ↓** 循环切换左侧面板，也可按 **1–4** 依次选择总览、CPU 热图、网络与磁盘、来宾与存储。按 **5** 查看显卡。主看板保留原页和剩余时间。左侧换页不影响视频，空格暂停两边。

`--motion prism` 让图表和动画的颜色快速流动，文字和告警保留原色。普通终端使用分段渐变以减少传输量，SSH 下建议先用 `--fps 12`。

用 `./halftone --demo --benchmark --motion prism --rotate 5` 离屏测渲染性能，附加 `--loops my-pack.loops` 可测播放器。默认模拟 2560×1440、25 fps，预热 25 帧后报告 500 帧的耗时分位数和超时帧数。测试跳过个人设置、PVE 采集和实际写屏。

转换器处理每段的前 10 秒，最多 24 段、合计 240 个压缩重复帧后的画面。适合白底、无声的短循环。播放时无需 FFmpeg。发行包只提供播放器，不含用户素材。

## 验证与离屏预览

Linux 可在安装 `llvm-tools-preview` 后运行 `sh scripts/coverage.sh`。CI 按默认测试统计生产代码行覆盖率，低于基线 3,661 / 3,845 时失败。

`cargo test --release --locked` 运行适用于当前平台的测试，包括曲线插值、切页和小窗口降级。使用以下命令测试 2560 × 1440 的离屏绘图耗时，结果不含显卡写屏。

~~~sh
cargo test --release --locked replay -- --ignored --nocapture
~~~

将 HALFTONE_FRAMES 环境变量设为已有空目录，运行相同测试可以导出 600 张 1440 × 810 的演示 PNG。以 30 帧/秒播放，20 秒内可预览轮播倒计时、切页和配色。发布截图时请使用 `--demo`，真实看板可能包含节点名、设备名和来宾信息。

## 从源码构建

在仓库根目录执行 `cargo test --locked --release` 和 `cargo build --locked --release`。产物在 target/release。Windows 工具链默认生成 Windows 可执行文件。可在 Windows PowerShell 中通过已有 Docker 环境构建同样的 Linux 静态版本。

~~~powershell
docker run --rm -v "${PWD}:/src" -w /src -e CARGO_TARGET_DIR=/tmp/build rust:1.94-alpine sh -ec 'cargo build --locked --release && cp /tmp/build/release/halftone /src/halftone-linux'
~~~

## 发布版本

[Release 工作流](https://github.com/retronew/halftone-pve/blob/main/.github/workflows/release.yml) 只在推送 `v主版本.次版本.修订号` 形式的 Git 标签时运行，例如 `v0.4.2`。以下发布命令需要 jq。发布前更新 Cargo.toml、Cargo.lock 和版本说明，提交并推送代码，再在该提交上创建匹配的标签。

~~~sh
version=$(cargo metadata --locked --format-version 1 --no-deps | jq -r '.packages[0].version')
git tag -a "v$version" -m "HALFTONE v$version"
git push origin "v$version"
~~~

两个平台都会核对版本、运行测试并检查终端快照中的版本号。两个压缩包都包含四种语言的 README。两侧成功后，发布任务会检查压缩包、生成 SHA256SUMS 并创建对应的 GitHub Release。工作流使用 GitHub 内置的令牌。

## 致谢

终端使用 Ratatui 和 Crossterm。视觉参考 [Dither Kit](https://www.tripwire.sh/dither-kit)。像素版内嵌 [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono) 字体，许可见 assets/OFL.txt 或 --font-license。第三方依赖许可见 THIRD-PARTY.txt。
