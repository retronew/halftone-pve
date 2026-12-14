# HALFTONE · Proxmox VE

[简体中文](README.md) · [English](README.en.md) · [繁體中文](README.zh-TW.md) · **日本語**

HALFTONE は Rust 製の読み取り専用ダッシュボードです。Proxmox VE ホストに直結したモニター、Linux のテキストコンソール、SSH 端末で、ディザ処理したグラフや CPU のヒートマップ、双方向の転送速度を表示します。アニメーションはキー操作で切り替えられます。

![サンプルデータによる4画面の自動切り替えとカウントダウン](https://raw.githubusercontent.com/retronew/halftone-pve/main/preview/motion.gif)

[概要](https://raw.githubusercontent.com/retronew/halftone-pve/main/preview/1080p.png) · [CPU ヒートマップ](https://raw.githubusercontent.com/retronew/halftone-pve/main/preview/compute.png) · [転送速度](https://raw.githubusercontent.com/retronew/halftone-pve/main/preview/flow.png) · [ゲストとストレージ](https://raw.githubusercontent.com/retronew/halftone-pve/main/preview/inventory.png) · [GPU](https://raw.githubusercontent.com/retronew/halftone-pve/main/preview/gpu.png) · [カウントダウン](#自動切り替えとカウントダウン) · [キー操作](#キー操作) · [リモート接続](#windows-とリモート接続)

プレビューにはデモ用のデータを使っています。GIF はウェブ用にフレームレートを下げています。

## クイックスタート

[GitHub Releases](https://github.com/retronew/halftone-pve/releases/latest) で使用する環境に合ったファイルをダウンロードします。同じリリースの `SHA256SUMS` で照合し、展開先のディレクトリで端末を開いてください。

| 環境 | ファイル名の末尾 | デモを起動 |
| --- | --- | --- |
| Proxmox VE / Linux x86-64 | linux-x86_64-musl.tar.gz | `./halftone --demo --motion glow --theme neon` |
| Windows x86-64 | windows-x86_64.zip | `.\halftone.exe --demo --motion glow --theme neon` |

左上に実行中のバージョンが表示されます。ファイルのバージョンは `--version` で確認できます。更新後は起動中のアプリを終了してから再起動してください。

### ソースから試す

Rust 1.94 以降と Cargo を用意します。デモには PVE への接続は不要です。

~~~sh
git clone https://github.com/retronew/halftone-pve.git
cd halftone-pve
cargo build --release --locked
cargo run --release --locked -- --demo --theme neon --motion glow --rotate 20
~~~

**1 / 2 / 3 / 4 / 5** で画面、**a** でアニメーション、**t** で配色を切り替えます。**?** でヘルプを開き、**q** で終了します。Linux ホストの実測値は `./target/release/halftone` で表示できます。

## ホストに直結したモニターで使う

Linux 版を展開するか、[静的バイナリをビルド](#ソースからのビルド)し、実行ファイルを `halftone` という名前でホストにコピーします。直結したモニターでログインし、ファイルのあるディレクトリに移動します。ホストにデスクトップ環境や Rust、追加のサービスをインストールする必要はありません。

~~~sh
chmod +x ./halftone
./halftone --probe
~~~

| 検出結果や接続方法 | 実測値を表示するコマンド | 表示方法 |
| --- | --- | --- |
| `tty1 -> /dev/fb0` などの対応と `Read-only check passed` が表示される | `./halftone --display fb` | 内蔵フォントと細かなディザパターンで描画 |
| `Use --display tty` と表示される場合や SSH 接続 | `./halftone` | Linux コンソールでは 16 色のブロック、対応端末では細かなドット |
| 文字が欠ける | `./halftone --glyphs ascii --color 16` | 基本的な文字のみ使用 |

`./halftone --display fb --demo` または `./halftone --demo` で表示を試せます。黄色の **DEMO** はサンプルデータを示します。実測時は `--demo` を外してください。接続失敗時にデモへ自動で切り替わることはありません。

### フレームバッファの要件

- `--probe` は現在の仮想端末（VT）と fbdev の設定を読み取ります。画面への描画や PVE への問い合わせは行いません。書き込み権限は別途必要です。GPU を仮想マシンに割り当てている場合は端末モードを使ってください。
- [Linux フレームバッファ](https://docs.kernel.org/fb/api.html) を利用するには、操作中のローカル `/dev/ttyN` と、そこに割り当てられた書き込み可能な `/dev/fbN` が必要です。最小解像度は 640 × 400、対応形式は 16、24、32 ビットの packed true color です。SSH、tmux、シリアル接続では端末モードを使います。
- ピクセルモードは解像度を維持したまま VT を一時的にグラフィックスモードにします。DRM は占有しません。VT を切り替える前に **q**、**Esc** または **Ctrl+C** で終了してください。`SIGKILL` で強制終了すると文字表示の復元処理が実行されません。
- 検出に失敗した場合や色がおかしい場合は `./halftone --display tty` を使います。GPU の割り当てや他の描画サービス、デバイスの権限を変更する必要はありません。

## アニメーションと自動切り替え

直結モニターでネオン配色と光の演出を試す例です。概要画面に固定するには `--rotate 20` を `--no-rotate --view overview` に置き換えます。

~~~sh
./halftone --display fb --motion glow --theme neon --fps 30 --rotate 20
./halftone --display fb --motion smooth --view compute --theme acid --fps 24
./halftone --display fb --motion off --view flow --theme iris
~~~

- `off` ではデータの更新、キー入力、サイズ変更、画面切り替え、カウントダウンの更新時に描画します。`smooth` ではグラフやバーが滑らかに動き、ピクセルモードでは画面やテーマの切り替えにディザ効果が加わります。`glow` では曲線、リング、ヒートマップに光が走ります。光は演出であり、警告や負荷の強さを示すものではありません。
- `--display fb` の初期値は `smooth` で目標 24 fps です。端末モードでは初期状態で無効、有効時の目標は 12 fps です。`--fps` は 5～60 で指定できます。SSH では動きを増やすと通信量も増えます。
- 測定間隔は `--interval` で指定します。`--fps` を変えても測定や `pvesh` の実行頻度は変わりません。数値は受信時に更新し、グラフは最長 2 秒かけて最新の点まで移動します。描画が遅れるとフレームを飛ばします。垂直同期の保証はありません。
- **?** で 12 種類の配色を確認できます。`--theme` の選択肢は `arcade`、`lagoon`、`ember`、`neon`、`phosphor`、`sakura`、`glacier`、`amber`、`acid`、`iris`、`mono`、`crimson` です。16 色端末では似た色になる場合があります。

### 自動切り替えとカウントダウン

**r** で 30 秒ごとの画面切り替えを開始し、もう一度押すと停止します。`--rotate 20` で起動すると最初から 20 秒間隔で切り替わります。指定範囲は 5～3600 秒です。

> `r auto 00:12 > compute` は、あと 12 秒で Compute 画面に移るという意味です。下部に残り時間を分と秒で表示し、横幅が 112 桁以上なら次の画面名も表示します。

ダッシュボードとアニメーション再生中の左パネルでは、各 GPU を設定した秒数ずつ順番に表示し、最後のカードの後に概要画面へ戻ります。`> gpu 2/2` は次に 2 枚目を表示するという意味です。**n** でカードを切り替えるとカウントダウンがリセットされます。**g** でゲストの測定値を隠しても、そのカードは順番に表示されます。

- **スペース**で一時停止したとき、ヘルプを開いたとき、データが `STALE` になったときは `hold` と表示します。復帰すると残り時間から再開します。
- 手動で別の画面に移るとカウントを最初からやり直します。配色やアニメーションを変えても残り時間は維持されます。
- アニメーションを切っていても、測定間隔が長くても、残り時間は毎秒更新されます。PVE への問い合わせは増えません。

### 表示設定の保存

対話モードでは配色、ディザの種類、アニメーション、フレームレート、手動で選んだ初期画面、自動切り替えの有無と間隔、ゲストの並び順、コア一覧の表示設定を記憶します。最後の変更から約 0.5 秒後と正常終了時に保存します。次の起動時にカウントを最初から始めます。自動切り替え、一時停止、ヘルプ、プレーヤーは初期画面に影響しません。

- Linux では `$XDG_CONFIG_HOME/halftone`（既定は `~/.config/halftone`）に端末用の `settings.json` とフレームバッファ用の `settings-fb.json` を保存します。直結モニターでは引き続き `--display fb` を指定します。Windows では `%APPDATA%\halftone\settings.json` を使います。
- 明示した表示オプションを優先し、その値も保存します。`--config FILE` で別のファイルを指定できます。`--no-config` は既定値で起動し、設定を読み書きしません。`--no-rotate` は間隔を保ったまま自動切り替えを停止します。`--once`、`--png`、出力のリダイレクト時は設定を読み書きしません。
- 保存対象は表示設定だけです。接続情報、トークン、アニメーションのパスは保存しません。ファイルが壊れている場合は上書きせずに既定値を使い、終了時に警告します。

### 画面の見方

| 画面 | 表示内容 |
| --- | --- |
| 1 · overview | ホスト、ネットワーク、ディスク、ゲスト、ストレージの概要 |
| 2 · compute | 論理 CPU ごとに 1 行のヒートマップを表示します。左が過去、右が現在です。**n** で続きを表示します。1 分間の平均負荷、I/O 待ち時間、温度の推移も確認できます。温度が取れないときはメモリを、リモート接続時はホストの使用率を表示します。 |
| 3 · flow | 受信と読み取りを上側、送信と書き込みを下側に同じ目盛りで表示します。PEAK と MEAN は有効な測定値の最大値と平均値です。表示領域に余裕があり、有効な測定値が 2 件以上あると、95 パーセンタイルと速度帯別の相対度数も表示します。 |
| 4 · inventory | 仮想マシンとコンテナの状態、CPU とメモリの使用量、ストレージプールの使用量、CPU とディスク I/O の推移を表示します。`n` で一覧をめくります。 |
| 5 · gpu | GPU 負荷、VRAM、消費電力、温度を表示します。`n` で GPU を切り替えます。 |

実測時の履歴は空の状態から始まり、最大 121 件を保持します。欠測値は空欄または `--` です。デモでは最初から履歴が入っています。

### ローカル GPU とパススルー

Linux ホストで `./halftone --gpu-info` を実行すると、機種名、PCI アドレス、ドライバーと取得可能な値が表示されます。対応するカードを検出すると、ダッシュボードと再生中の左パネルに **5** 番目の画面が加わります。`--no-gpu` やリモートの `--url` を使う場合、または対応カードがない場合は従来の 4 画面のままです。`./halftone --demo --view gpu` でデモを試せます。

機種名は `lspci` から取得します。ホストが管理する NVIDIA カードには [nvidia-smi](https://docs.nvidia.com/deploy/nvidia-smi/) を、[AMD](https://docs.kernel.org/gpu/amdgpu/thermal.html) と [Intel](https://docs.kernel.org/gpu/xe/xe_gt_freq.html) には sysfs と hwmon を使います。Intel ではクロックなど一部の値しか取得できない場合があります。AMD APU の消費電力には CPU が含まれることがあります。欠測値は `--` で示します。

`vfio-pci` に割り当てたカードの指標は、既定でホストの `/run/halftone/gpu.json` から読み取ります。ホストのコンソールで `./halftone --display fb` を実行してください。`--gpu-feed FILE` で別のパスを指定できます。HALFTONE はゲストに接続せず、ドライバーも変更しません。

GPU 画面で **g** を押すと、すべてのパススルーカードの測定値とグラフを表示または非表示にできます。この設定はダッシュボードと再生中の左パネルで共有され、再起動後も保持されます。ホスト側の GPU やバックグラウンドでの収集には影響しません。`VFIO / GUEST` は受信中、`VFIO / HIDDEN` は非表示、`PASSTHROUGH` は新しいデータがない状態です。`--gpu-info` は常に取得可能な値を表示します。

外部の収集処理で **ホスト側** の PCI アドレスを指定し、ファイルを定期的にアトミックに置き換えてください。更新から 10 秒以内、64 KiB 以下の通常ファイルのみ読み込みます。シンボリックリンクは無視します。各指標は省略可能です。メモリの使用量と総量は一緒に指定してください。

```json
[{"pci":"0000:03:00.0","util_pct":42,"used_mib":1024,"total_mib":98304,"temp_c":54,"watts":176,"limit_w":600,"core_mhz":1700,"mem_mhz":14000,"fan_pct":34,"fan_rpm":1050,"enc_pct":0,"dec_pct":6}]
```

## データの取得元

- ローカルでは既定で毎秒 `/proc` と `/sys` を読み取ります。CPU の大きな数値は使用率です。`arcade` の青は user + nice、紫は system、IRQ、soft IRQ、steal の合計です。WAIT は別表示です。LOAD は 1、5、15 分の平均負荷です。温度には対応するセンサーが必要です。メモリ使用量は `MemTotal - MemAvailable` です。
- **LOCAL** は `/usr/bin/pvesh` を検出した状態です。別スレッドで `pvesh get /cluster/resources --output-format json` を実行し、タイムアウトは 7 秒、次の問い合わせまでの間隔は 10 秒です。対象ノードの VM、コンテナ、ストレージを表示し、テンプレートは除外します。[ローカルの pvesh には root 権限が必要です](https://github.com/proxmox/pve-docs/blob/master/pvesh.adoc)。
- **LINUX** は `pvesh` がない環境です。ローカルでゲストが見えないときは CPU スレッドを表示します。問い合わせに失敗するとエラーとキャッシュの経過時間を表示します。ルート領域と PVE ストレージが同じ装置を使っている場合は二重に加算しないでください。
- 物理ネットワークポートを優先し、見つからない場合は IPv4 の既定経路を使います。ディスクはパーティションや多くの多層デバイスを除いて選びます。名称は `ip -br link` と `lsblk -d -o NAME,TYPE,SIZE` で確認できます。複数の指定は合算されるため、同じ通信が通るブリッジと物理ポートの重複に注意してください。
- 速度の算出には 2 回の測定が必要です。`scale` は CPU グラフの上限です。概要の `peak` は両方向を合計した速度の最大値です。ディスクの棒は各区間で読み書きの合計が最大の測定値を使います。容量バーは 85% でオレンジ、95% で赤に変わります。

~~~sh
./halftone --iface eno1 --disk nvme0n1 --disk nvme1n1 --interval 2
./halftone --once --width 120 --height 36
./halftone --demo --png preview.png --width 1920 --height 1080
~~~

## Windows とリモート接続

Windows Terminal で展開先、またはビルドした `target\release` に移動して `.\halftone.exe --demo --motion glow` を実行します。最小は 72 桁 × 20 行、推奨は 144 × 46 です。小さい画面では文字列を短縮し、一覧を複数ページに分けます。Windows 版はデモと PVE のリモート監視に対応し、Windows 自体の情報は収集しません。

~~~powershell
.\halftone.exe --url https://pve.example.com:8006 --node pve01 --token-file .\pve.token --ca .\pve-root-ca.pem
~~~

- URL とノード名を置き換えます。トークンファイルは実行ユーザーだけが読めるようにし、`user@realm!id=secret` を 1 行で記載します。環境変数 `PVE_TOKEN` も使えます。専用ユーザーとトークンに対象リソースの読み取り権限を付与します。権限分離時は両方に共通する権限だけが有効です。[PVE の権限](https://github.com/proxmox/pve-docs/blob/master/pveum.adoc)を参照してください。
- HTTPS でホスト名と証明書を検証し、リダイレクトを無効にします。内蔵の信頼ストアで検証できない場合、`--ca` で PEM 形式のルート証明書を 1 枚指定します。Linux では `./halftone` に同じ引数を渡します。
- **API** は既定で 10 秒ごとに[ノードの状態](https://github.com/proxmox/pve-manager/blob/master/PVE/API2/Nodes.pm)と[クラスタのリソース](https://github.com/proxmox/pve-manager/blob/master/PVE/API2/Cluster.pm)を取得します。CPU は BUSY と WAIT を表示します。`guests` の速度は継続して動作中の参照可能なゲストのバイト数の差から算出し、内部通信も含みます。スレッド別の値と温度は取得できません。失敗時は再試行し、既存の表示に `STALE` を付けます。

## キー操作

| キー | 機能 |
| --- | --- |
| q / Esc / Ctrl+C | 終了。ヘルプ表示中の Esc は元の画面に戻る |
| 1 / 2 / 3 / 4 / 5、Tab / Shift+Tab、左右の矢印 | 画面を選ぶ、次または前の画面に移る |
| ↑ / ↓（再生中） | 左パネルを切り替える。左右の矢印でクリップを切り替える |
| a | off → smooth → glow → prism の順に切り替える |
| x | prism に切り替える。もう一度押すと直前の表示効果に戻る |
| t / Shift+T | 次または前のテーマ |
| ? / h | ヘルプと配色見本 |
| r | 画面の自動切り替えとカウントダウン |
| e | プレーヤーを開く、閉じる。左右の矢印でクリップを切り替える |
| d | 点字・ピクセルモードでグラデーション、ドット、斜線を切り替える |
| c | ローカルのゲスト一覧と CPU スレッド表示を切り替える |
| n | ゲスト、ストレージまたは CPU スレッドの次のページ。GPU 画面ではカードを切り替える |
| g | GPU 画面でゲスト GPU の測定値の表示を切り替える。収集は継続 |
| s | ゲストを CPU またはメモリ使用量で並べ替える |
| スペース | 測定を続けながら表示を一時停止、再開する |

## ローカルのディザアニメーション

使用許可のある短い動画を用意します。FFmpeg をインストールするか、環境変数 `FFMPEG` に実行ファイルのパスを設定し、リポジトリのルートで次のコマンドを実行します。

~~~sh
cargo run --example pack_loops --release --locked -- my-pack.loops clip1.mp4 clip2.mp4
~~~

実行ファイルと同じ場所に `.loops` ファイルを 1 個置きます。**e** で開き、左右の矢印でクリップを切り替え、スペースで一時停止、**e** または **Esc** で戻ります。`./halftone --loops my-pack.loops` で直接指定することもできます。画面にファイル名が表示されます。再生中に **r** を押すと、設定した間隔で左側だけが切り替わります。**↑ / ↓** で左パネルを順に切り替えます。**1～4** で概要、CPU ヒートマップ、ネットワークとディスク、ゲストとストレージを選べます。**5** で GPU を表示します。元の画面と残り時間は保持されます。切り替えても動画は止まりません。スペースで両方を一時停止できます。

`--motion prism` ではグラフと動画の色が高速で流れます。文字と警告の色は変わりません。端末では段階的なグラデーションで転送量を抑えます。SSH では `--fps 12` から試してください。

`./halftone --demo --benchmark --motion prism --rotate 5` で画面に出力せず描画性能を測れます。プレーヤーを含めるには `--loops my-pack.loops` を追加します。既定は 2560×1440、仮想 25 fps です。25 フレームの準備後に 500 フレームの処理時間のパーセンタイルと時間超過数を表示します。個人設定、PVE の測定、画面への書き込みは対象外です。

変換対象は各動画の先頭 10 秒です。最大 24 本、連続する重複フレームをまとめて合計 240 フレームまで対応します。白背景の短い無音ループに適しています。再生に FFmpeg は不要です。配布物にユーザーの動画や素材は含まれません。

## テストとオフラインプレビュー

Linux では `llvm-tools-preview` を導入し、`sh scripts/coverage.sh` を実行します。CI は標準テストで本番コードの行カバレッジを測定し、基準値の 3,661 / 3,845 を下回ると失敗します。

`cargo test --release --locked` でグラフの補間、画面切り替え、小さな画面での表示をテストします。次のコマンドは画面への書き込みを除く 2560 × 1440 の描画時間を測定します。

~~~sh
cargo test --release --locked replay -- --ignored --nocapture
~~~

環境変数 `HALFTONE_FRAMES` に空のディレクトリを指定して実行すると、1440 × 810 の PNG を 600 枚出力します。30 fps で再生すると 20 秒のプレビューになります。公開用の画像は `--demo` を使い、ホスト名、装置名、ゲスト名が写らないようにしてください。

## ソースからのビルド

リポジトリのルートで `cargo test --locked --release` と `cargo build --locked --release` を実行します。出力先は `target/release` です。Windows で Linux 用の静的バイナリを作るには、Docker が使える PowerShell で次のコマンドを実行します。

~~~powershell
docker run --rm -v "${PWD}:/src" -w /src -e CARGO_TARGET_DIR=/tmp/build rust:1.94-alpine sh -ec 'cargo build --locked --release && cp /tmp/build/release/halftone /src/halftone-linux'
~~~

## リリース

[リリースワークフロー](https://github.com/retronew/halftone-pve/blob/main/.github/workflows/release.yml)は `v0.4.2` のようなバージョンタグをプッシュすると実行されます。`Cargo.toml`、`Cargo.lock`、リリースノートを更新してコミットとプッシュを済ませ、`jq` を用意して対象コミットにタグを付けます。

~~~sh
version=$(cargo metadata --locked --format-version 1 --no-deps | jq -r '.packages[0].version')
git tag -a "v$version" -m "HALFTONE v$version"
git push origin "v$version"
~~~

両環境でタグとバージョンの一致、テスト、端末表示のバージョンを確認します。各アーカイブに 4 言語の README を収録します。公開ジョブは両方のアーカイブを検証し、`SHA256SUMS` を生成して GitHub の組み込みトークンでリリースを公開します。

## 謝辞

端末表示に Ratatui と Crossterm を利用しています。視覚表現は [Dither Kit](https://www.tripwire.sh/dither-kit) を参考にしました。ピクセル表示には [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono) を同梱しています。フォントのライセンスは `assets/OFL.txt` または `--font-license`、依存ライブラリの表記は `THIRD-PARTY.txt` で確認できます。
