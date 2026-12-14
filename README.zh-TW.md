# HALFTONE · Proxmox VE

[简体中文](README.md) · [English](README.en.md) · **繁體中文** · [日本語](README.ja.md)

用 Rust 編寫的唯讀儀表板，支援 Linux 文字主控台、SSH 和顯示卡直接連接的螢幕。可檢視點陣曲線、逐執行緒熱圖和雙向流量，按需開啟動畫效果。

![HALFTONE 使用模擬指標示範四個頁面的輪播與倒數計時](https://raw.githubusercontent.com/retronew/halftone-pve/main/preview/motion.gif)

[總覽](https://raw.githubusercontent.com/retronew/halftone-pve/main/preview/1080p.png) · [逐執行緒熱圖](https://raw.githubusercontent.com/retronew/halftone-pve/main/preview/compute.png) · [雙向流量](https://raw.githubusercontent.com/retronew/halftone-pve/main/preview/flow.png) · [來賓與儲存](https://raw.githubusercontent.com/retronew/halftone-pve/main/preview/inventory.png) · [GPU](https://raw.githubusercontent.com/retronew/halftone-pve/main/preview/gpu.png) · [輪播倒數計時](#輪播倒數計時) · [快捷鍵](#快捷鍵) · [遠端檢視](#windows-示範與遠端檢視)

預覽圖只含程式生成的模擬指標，GIF 已降幀以便網頁播放。

## 快速開始

從 [GitHub Releases](https://github.com/retronew/halftone-pve/releases/latest) 下載與你的系統相符的程式。也可在下方自行建置。請用同一發行頁上的 SHA256SUMS 核對下載檔案。

| 平臺 | 檔名字尾 | 解壓縮後在終端機試用 |
| --- | --- | --- |
| Proxmox VE / Linux x86-64 | linux-x86_64-musl.tar.gz | `./halftone --demo --motion glow --theme neon` |
| Windows x86-64 | windows-x86_64.zip | `.\halftone.exe --demo --motion glow --theme neon` |

左上角顯示目前程式版本，與該執行檔的 `--version` 一致。替換程式後需要退出舊程式並重新啟動。

### 從原始碼快速試用

安裝 Rust 1.94 或更高版本，使用 Cargo 建置。首次試用無需連線 PVE。

~~~sh
git clone https://github.com/retronew/halftone-pve.git
cd halftone-pve
cargo build --release --locked
cargo run --release --locked -- --demo --theme neon --motion glow --rotate 20
~~~

按 **1 / 2 / 3 / 4 / 5** 切頁，**a** 切換動畫效果，**t** 換色，**?** 顯示主題與按鍵，**q** 退出。Linux 上直接執行 `./target/release/halftone` 讀取本機指標。

## 在顯示卡直連的 PVE 機器上執行

下載並解壓 Linux 發行套件，或按[從原始碼建置](#從原始碼建置)中的 Docker 命令生成靜態執行檔。將 Linux 程式複製到 PVE 並命名為 halftone。在直接連接的螢幕上登入，進入檔案所在目錄。目標主機無需安裝桌面、Rust 工具鏈或額外服務。

~~~sh
chmod +x ./halftone
./halftone --probe
~~~

根據輸出選擇顯示方式。

| 檢測輸出 | 實時儀表板命令 | 效果 |
| --- | --- | --- |
| 出現 tty1 → /dev/fb0 等對映，並顯示 Read-only check passed | `./halftone --display fb` | 利用目前幀緩衝按像素繪製，內建字型、細點陣與斜紋 |
| 提示 Use --display tty 或透過 SSH 登入 | `./halftone` | Linux 文字主控台預設用 16 色方塊，現代 SSH 終端可用更細的點陣 |
| 符號顯示不全 | `./halftone --glyphs ascii --color 16` | 使用基礎字元 |

先看視覺效果可執行 `./halftone --display fb --demo` 或 `./halftone --demo`。黃色 DEMO 代表模擬資料。去掉 --demo 才是本機採集。按 **q** 退出。程式不會因未連上 PVE 而自動顯示模擬值。

--probe 僅讀取目前 VT 和 fbdev 引數，不寫屏、不請求 PVE。它無法保證實際寫權限。若顯示裝置不支援寫入或不對宿主機開放，可直接使用終端機模式。顯示卡已直通虛擬機器且宿主機不再控制該輸出口時，本程式不會從虛擬機器奪回控制權。

### 螢幕直連的運作方式

- 使用 [Linux framebuffer](https://docs.kernel.org/fb/api.html) 目前解析度軟體繪製。要求本機活動的 /dev/ttyN 和對映的可寫 /dev/fbN，支援 16、24、32 位 packed true-color，最小 640 × 400。沒有安裝圖形桌面的依賴。不要在 SSH、tmux 或串列埠中啟動 fb 模式。
- 進入像素模式時臨時將目前 VT 置為圖形顯示，按 q、Esc、Ctrl+C 或正常終止時恢復文字顯示。此模式不更改顯示器解析度，不使用 DRM 獨佔模式。正常退出後再切換 VT。請避免強制終止程式，SIGKILL 無法執行還原畫面的程式碼。
- 如果 --probe 顯示錯誤或看到顏色異常，先回文字主控台執行 `./halftone --display tty`。不要為執行儀表板解綁 GPU、停用其他圖形服務或對裝置開放全域性寫權限。

## 動畫效果和輪播

建議在直接連接的螢幕試用霓虹主題和流光。若要固定顯示總覽，可將 `--rotate 20` 改為 `--no-rotate --view overview`。

~~~sh
./halftone --display fb --motion glow --theme neon --fps 30 --rotate 20
./halftone --display fb --motion smooth --view compute --theme acid --fps 24
./halftone --display fb --motion off --view flow --theme iris
~~~

- off 只在新資料、按鍵、尺寸改變、輪播或倒數計時更新時重畫。smooth 讓歷史曲線連續移動，柱形和進度條緩動，像素模式切頁、切主題有點陣過渡。glow 再疊加曲線掃光、環形高光和熱圖掃光。掃光是視覺效果，不表示告警或負載高低。
- --display fb 預設 smooth，目標 24 fps。普通終端預設 off，開啟動畫效果時目標 12 fps。--fps 可設 5 到 60，按裝置效能調整。Linux 文字主控台顏色、圖形精度有限，優先使用 fb。SSH 的動態重新整理會消耗額外頻寬。
- 動畫效果只改變繪製。數值按真實取樣更新，曲線向最新點滾動，最長過渡 2 秒。--interval 控制資料取樣間隔，--fps 不改變取樣或 pvesh 請求頻率。寫屏慢時跳過落後的幀。幀緩衝不保證垂直同步。
- 任一頁面都可按 ? 檢視 12 套配色。可傳入 --theme arcade、lagoon、ember、neon、phosphor、sakura、glacier、amber、acid、iris、mono 或 crimson。16 色終端下某些色彩會相近。

### 輪播倒數計時

按 **r** 開啟自動輪播，再按一次關閉。預設每 30 秒切換一次，啟動時指定 `--rotate 20` 可直接開啟並設為 20 秒，範圍為 5 到 3600 秒。

> `r auto 00:12 > compute` 表示還有 12 秒切到計算頁。底部狀態列按分、秒倒數計時，寬度達到 112 列時還會顯示下一頁名稱。

主看板和動畫左側都會依序顯示每張顯示卡，每張停留一個完整間隔，最後一張結束後回到總覽。`> gpu 2/2` 表示接下來會顯示第 2 張卡。按 **n** 手動切換顯示卡會重新計時，按 **g** 隱藏虛擬機器讀數仍會保留這張卡。

- 按空格暫停、開啟說明或資料標記為 `STALE` 時，底部狀態列顯示 `hold` 並保留剩餘時間，恢復後繼續。
- 手動切到另一頁會重新計時。切換主題和動畫效果不打斷倒數計時。
- 即使關閉動畫效果或取樣間隔超過一秒，倒數計時也會每秒更新，不額外請求 PVE。

### 記住顯示設定

互動模式會儲存主題、點陣樣式、動畫效果、幀率、手動選取的起始頁、輪播開關與間隔、來賓排序和核心清單偏好。最後一次調整後約半秒自動儲存，正常結束時也會儲存。下次啟動時重新倒數。自動換頁、暫停、說明與播放器狀態不影響起始頁。

- Linux 使用 `$XDG_CONFIG_HOME/halftone`（預設 `~/.config/halftone`），一般終端使用 `settings.json`，直連螢幕使用 `settings-fb.json`。直連螢幕仍需指定 `--display fb`。Windows 使用 `%APPDATA%\halftone\settings.json`。
- 啟動參數優先，也會儲存。使用 `--config FILE` 指定獨立的設定檔，或以 `--no-config` 暫時使用預設值並略過讀寫。`--no-rotate` 關閉輪播但保留間隔。`--once`、`--png` 與重新導向輸出一律略過設定檔。
- 設定檔只包含顯示偏好，不含連線資訊、權杖或動畫路徑。檔案損毀時保留原檔並採用預設值，結束時顯示提示。

### 儀表板頁面

| 頁面 | 主要指標 |
| --- | --- |
| 1 · overview | 主機、網路、磁碟、來賓及儲存總覽 |
| 2 · compute | 邏輯 CPU 熱圖，每行一執行緒，從左到右由舊到新，右側給出目前值。窄屏用 n 翻頁。附 1 分鐘負載曲線、I/O 等待和溫度趨勢。沒有溫度時改為記憶體，遠端 API 顯示主機各項佔用率熱圖 |
| 3 · flow | 網路收發和磁碟讀寫使用映象曲線，上方接收或讀，下方傳送或寫。兩側共用縱軸。PEAK 與 MEAN 分別為有效樣本的最高值和算術平均值。空間足夠並有至少兩筆有效讀數時顯示 P95 和直方圖，橫軸為從 0 到圖表上限的速率，柱高表示各區間的相對樣本數 |
| 4 · inventory | 虛擬機器與容器的狀態、CPU 和記憶體用量，儲存集區用量，以及 CPU 和磁碟讀寫趨勢。按 `n` 翻頁 |
| 5 · gpu | 顯示卡負載、顯示記憶體、功耗與溫度。按 `n` 切換顯示卡。 |

啟動時真實資料從空白歷史開始積累，最多保留 121 個點。缺失指標顯示空白或 --。示範模式預填歷史。

### 本機 GPU 與直通

在 Linux 主機執行 `./halftone --gpu-info` 可查看型號、PCI 位址、驅動程式與可用的讀數。偵測到支援的顯示卡後，主儀表板與動畫左側都會增加第 **5** 頁。使用 `--no-gpu`、遠端 `--url` 或沒有顯示卡時仍為四頁。可用 `./halftone --demo --view gpu` 檢視模擬資料。

`lspci` 用於辨識型號。由主機驅動程式管理的 NVIDIA 卡透過 [nvidia-smi](https://docs.nvidia.com/deploy/nvidia-smi/) 取得讀數。[AMD](https://docs.kernel.org/gpu/amdgpu/thermal.html) 與 [Intel](https://docs.kernel.org/gpu/xe/xe_gt_freq.html) 讀取 sysfs 和 hwmon。Intel 可能僅提供時脈等部分指標，AMD APU 的功耗可能包含 CPU。缺失值顯示為 `--`。

綁定 `vfio-pci` 的顯示卡預設從主機的 `/run/halftone/gpu.json` 讀取指標。直接執行 `./halftone --display fb` 即可，`--gpu-feed FILE` 可指定其他路徑。HALFTONE 不會連線到虛擬機器或變更驅動程式。

在 GPU 頁按 **g** 可隱藏或恢復所有直通卡的即時讀數和圖表。主儀表板和動畫左側共用這項設定，重新啟動後仍保留。主機顯示卡和背景收集不受影響。`VFIO / GUEST` 代表已收到資料，`VFIO / HIDDEN` 代表已隱藏，`PASSTHROUGH` 代表沒有最新資料。`--gpu-info` 會列出目前可讀的指標。

外部收集器需定期以原子方式取代檔案，依**主機** PCI 位址配對。僅接受 64 KiB 以內、修改時間不超過 10 秒的一般檔案，不跟隨檔案符號連結。下例的指標皆可省略，顯示記憶體用量與總量應成對提供。

```json
[{"pci":"0000:03:00.0","util_pct":42,"used_mib":1024,"total_mib":98304,"temp_c":54,"watts":176,"limit_w":600,"core_mhz":1700,"mem_mhz":14000,"fan_pct":34,"fan_rpm":1050,"enc_pct":0,"dec_pct":6}]
```

## 資料來自哪裡

- 本機每秒讀取 Linux 的 /proc 和 /sys。CPU 大字顯示忙碌比例，預設 arcade 配色中藍色是 user + nice，紫色是 system、irq、softirq 與 steal，WAIT 單列。LOAD 是 1、5、15 分鐘負載。溫度只在發現相容的 CPU 感測器時顯示。記憶體使用量為 MemTotal 減 MemAvailable。
- 頂部 LOCAL 表示檢測到 /usr/bin/pvesh。獨立執行緒只執行 `pvesh get /cluster/resources --output-format json`，單次最多等待 7 秒，兩次請求間隔 10 秒。僅展示目前節點的 VM、LXC 和儲存，排除範本。[pvesh 本地呼叫需要 root](https://github.com/proxmox/pve-docs/blob/master/pvesh.adoc)。建議在已有權限的主控台執行，或使用下方唯讀 API。
- 頂部 LINUX 表示沒有檢測到 pvesh，仍會展示真實主機資料。沒有來賓時本機顯示邏輯 CPU。查詢失敗會提示錯誤及快取時長。儲存根分割槽與某個 PVE 儲存可能來自同一底層裝置，不要合計。
- 網路預設優先實體網路埠，找不到時嘗試預設 IPv4 路由介面。磁碟選常見整盤裝置，跳過分割槽和多數疊加裝置。可用 `ip -br link` 和 `lsblk -d -o NAME,TYPE,SIZE` 檢視裝置名稱。重複指定的不同裝置會合計，避免同時選擇同一流量經過的網路橋接器和實體網路埠。
- 吞吐量首次需要兩次取樣。圖表保留最近 121 個樣本。scale 是 CPU 縱軸上限，總覽的 peak 是目前時間窗內兩個方向相加的最高速率。磁碟每列取對應區間讀寫之和最高的樣本。容量達到 85% 和 95% 時進度條分別變橙、變紅。

~~~sh
./halftone --iface eno1 --disk nvme0n1 --disk nvme1n1 --interval 2
./halftone --once --width 120 --height 36
./halftone --demo --png preview.png --width 1920 --height 1080
~~~

## Windows 示範與遠端檢視

在 Windows Terminal 中進入解壓目錄，執行 `.\halftone.exe --demo --motion glow`。自行編譯時先進入 `target\release`。最小 72 列 × 20 行，推薦 144 × 46。視窗太窄時部分文字會縮短，列表自動分頁。Windows 版可使用遠端模式，不採集本機 Windows 資料。

~~~powershell
.\halftone.exe --url https://pve.example.com:8006 --node pve01 --token-file .\pve.token --ca .\pve-root-ca.pem
~~~

- 將示例地址和節點名替換為實際值。權杖檔案僅執行帳戶可讀，內容為單行 `user@realm!id=secret`，也支援 PVE_TOKEN 環境變數。使用具有相應資源唯讀權限的專用使用者和權杖。啟用權限分離時實際權限取兩者交集，參閱 [PVE 權限文件](https://github.com/proxmox/pve-docs/blob/master/pveum.adoc)。
- 連線僅使用 HTTPS，驗證主機名和憑證，禁用重新導向。--ca 指向單張 PEM 根憑證，使用程式內建信任庫能驗證的公有憑證時可省略。Linux 遠端用法相同，把執行檔換為 ./halftone。
- 頂部 API 表示每 10 秒讀取 [節點狀態](https://github.com/proxmox/pve-manager/blob/master/PVE/API2/Nodes.pm)和[叢集資源](https://github.com/proxmox/pve-manager/blob/master/PVE/API2/Cluster.pm)。CPU 圖為 BUSY 與 WAIT。網路和磁碟標註 guests，統計連續執行且可見來賓的累計位元組差值，包含內部通訊，與實體網路埠和實體磁碟的吞吐量有差異。遠端不顯示逐核資料和溫度。斷線時顯示錯誤並重試，已有畫面會標為 STALE。

## 快捷鍵

| 鍵 | 功能 |
| --- | --- |
| q / Esc / Ctrl+C | 退出儀表板。說明頁按 Esc 返回 |
| 1 / 2 / 3 / 4 / 5，Tab / Shift+Tab，左右方向鍵 | 選擇頁面，向前或向後切換 |
| ↑ / ↓（播放時） | 切換左側面板，左右鍵仍可切換動畫片段 |
| a | 關閉 → 平滑 → 流光 → 炫彩，循環切換 |
| x | 切換炫彩模式，再按一次回到先前的動畫效果 |
| t / Shift+T | 下一套或上一套主題 |
| ? / h | 說明與主題色卡 |
| r | 開關自動輪播和底部狀態列倒數計時 |
| e | 開啟或離開本機動畫，左右鍵切換片段 |
| d | 細點陣和像素模式下切換漸變、點陣、斜紋 |
| c | 來賓列表和邏輯 CPU 檢視切換，僅本機 |
| n | 來賓、儲存集區和 CPU 執行緒各自翻到下一頁，在 GPU 頁切換顯示卡 |
| g | 在 GPU 頁顯示或隱藏虛擬機器的顯示卡讀數，背景收集不受影響 |
| s | 按來賓 CPU 或記憶體使用量排序 |
| 空格 | 凍結或恢復畫面，後臺繼續取樣 |

## 本機點陣動畫

請使用有權使用的短片。安裝 FFmpeg 後，在原始碼目錄執行下列指令。也可用環境變數 `FFMPEG` 指定執行檔路徑。

~~~sh
cargo run --example pack_loops --release --locked -- my-pack.loops clip1.mp4 clip2.mp4
~~~

在程式旁放一個 `.loops` 檔案，按 **e** 開啟，左右鍵切換片段，空白鍵暫停，**e** 或 **Esc** 返回。也可用 `./halftone --loops my-pack.loops` 直接開啟指定檔案。畫面上會顯示檔名。播放時按 **r** 讓左側依原間隔輪播，按 **↑ / ↓** 循環切換左側面板，也可按 **1–4** 選擇總覽、CPU 熱圖、網路與磁碟、來賓與儲存。按 **5** 查看顯示卡。主儀表板保留原頁及剩餘時間。左側切頁不會影響影片，空白鍵可暫停兩側。

`--motion prism` 讓圖表與動畫的色彩快速流動，文字和警示保留原色。一般終端採用分段漸層以降低傳輸量，使用 SSH 時建議先試 `--fps 12`。

使用 `./halftone --demo --benchmark --motion prism --rotate 5` 測試離屏繪製效能，加上 `--loops my-pack.loops` 可測試播放器。預設模擬 2560×1440、25 fps，預熱 25 幀後報告 500 幀的耗時百分位數與超時幀數。測試略過個人設定、PVE 取樣與實際螢幕輸出。

轉換工具取每段影片的前 10 秒，最多 24 段，合併連續重複影格後總計最多 240 格。適合白底無聲短片。播放時不需要 FFmpeg。發行套件僅含播放器，不含使用者素材。

## 驗證與離屏預覽

Linux 安裝 `llvm-tools-preview` 後可執行 `sh scripts/coverage.sh`。CI 以預設測試統計正式程式碼的行覆蓋率，低於基準 3,661 / 3,845 時就會失敗。

`cargo test --release --locked` 執行適用於目前平臺的測試，包括曲線插值、切頁和小視窗降級。使用以下命令測試 2560 × 1440 的離屏繪圖耗時，結果不含顯示卡寫屏。

~~~sh
cargo test --release --locked replay -- --ignored --nocapture
~~~

將 HALFTONE_FRAMES 環境變數設為已有空目錄，執行相同測試可以匯出 600 張 1440 × 810 的示範 PNG。以 30 fps播放，20 秒內可預覽輪播倒數計時、切頁和配色。釋出截圖時請使用 `--demo`，真實儀表板可能包含節點名、裝置名和來賓資訊。

## 從原始碼建置

在倉庫根目錄執行 `cargo test --locked --release` 和 `cargo build --locked --release`。產物在 target/release。Windows 工具鏈預設生成 Windows 執行檔。可在 Windows PowerShell 中透過已有 Docker 環境建置同樣的 Linux 靜態版本。

~~~powershell
docker run --rm -v "${PWD}:/src" -w /src -e CARGO_TARGET_DIR=/tmp/build rust:1.94-alpine sh -ec 'cargo build --locked --release && cp /tmp/build/release/halftone /src/halftone-linux'
~~~

## 發佈版本

[Release 工作流](https://github.com/retronew/halftone-pve/blob/main/.github/workflows/release.yml) 只在推送 `v主版本.次版本.修訂號` 形式的 Git 標籤時執行，例如 `v0.4.2`。以下發布命令需要 jq。釋出前更新 Cargo.toml、Cargo.lock 和版本說明，提交併推送程式碼，再在該提交上建立匹配的標籤。

~~~sh
version=$(cargo metadata --locked --format-version 1 --no-deps | jq -r '.packages[0].version')
git tag -a "v$version" -m "HALFTONE v$version"
git push origin "v$version"
~~~

兩個平臺都會核對版本、執行測試並檢查終端快照中的版本號。兩個壓縮包都包含四種語言的 README。兩側成功後，釋出任務會檢查壓縮包、生成 SHA256SUMS 並建立對應的 GitHub Release。工作流使用 GitHub 內建的權杖。

## 致謝

終端使用 Ratatui 和 Crossterm。視覺參考 [Dither Kit](https://www.tripwire.sh/dither-kit)。像素版內嵌 [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono) 字型，許可見 assets/OFL.txt 或 --font-license。第三方依賴許可見 THIRD-PARTY.txt。
