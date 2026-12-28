# Kazakiri

軽量でミリタリー寄りのフライトシミュレーター。冷戦後期風の架空の世界で、機体、艦船、兵器、マップ、ミッションを、すべてデータとして追加、変更できる。

目指す姿と決定事項は `kazakiri-lab` リポジトリの `docs/direction.md` にある。

## 配置

| 場所 | 内容 |
| --- | --- |
| `packs/std` | 標準の内容 |
| `packs/example` | Mod の見本。書き方は `docs/modding.md` を参照 |
| `schemas/` | パックの TOML を編集するときの補完と検査に使う JSON Schema |
| `crates/` | プログラム。構成は `docs/architecture.md` を参照 |
| `art/` | モデルの定義と確認用画像 |
| `tools/` | モデル制作ツール (`tools/README.md` を参照)、マップの標高画像を作る `maps/`、確認用の撮影、配布物の作成 |

## 準備

クローンの前に `git-lfs` を導入し、`git lfs install` を一度実行する。ほかに Rust が要る。モデルの検査には Node.js を使う。

## 使い方

操作と設定は `docs/manual.txt` を参照。

```bash
cargo run -p kazakiri
cargo test --workspace
cargo run -p kazakiri-check
cargo run -p kazakiri-check -- --map std:archipelago archipelago.png
cargo run -p kazakiri-check -- --model std:fighter
tools/shot.sh /tmp/shot --mission std:training
tools/check-models.sh
python3 tools/maps/kalvessa.py packs/std/maps/kalvessa.png
tools/package.sh
```

`tools/package.sh` は、Windows 用の zip を `dist/` に作る。Rust の `x86_64-pc-windows-gnu` ターゲットと、`gcc-mingw-w64-x86-64-win32` および `zip` のパッケージが要る。

`kazakiri` のオプションは次のとおり。`--shots`、`--film`、`--tour` は窓を開かない。

| オプション | 内容 |
| --- | --- |
| `--igpu`, `--fullscreen`, `--no-vsync` | 内蔵 GPU を優先する、全画面で表示する、垂直同期を切る |
| `--mission <ID>` | 一覧を出さずに、このミッションを始める |
| `--seed <数>` | 乱数の種。同じ種と同じ操作からは同じ展開になる。省くと、人が遊ぶときは毎回変わり、それ以外では一定になる |
| `--bench` | 組み込みの飛行を、操縦席からと、数を増やしながら機外から測り、続けて全マップで家の最も多い町を通りと上空から測って、`bench.txt` に書き出す |
| `--shots <出力先>` | 画像を 1 枚作る。`--after <秒>`、`--camera <東>,<北>,<高度>,<方位>,<仰角>`、`--follow <ユニット>`、`--screen mission\|cockpit\|panel\|sight\|map\|help\|menu\|problems\|pause\|result` で内容を選ぶ。`cockpit` と `panel` (計器盤に寄った操縦席) では、`--look <右>,<上>[,<倍率>]` で見る方向を度で加える。`map` (大きな地図) では、`--look <東>,<北>[,<倍率>]` で、ユニットからのカーソルの位置を km で選び、その周りを拡大する |
| `--film <出力先>` | 連続したコマを調べ、1 コマだけ乱れたものを画像で書き出す。結果は `film.txt` に残り、乱れがあれば 0 以外で終了する。`--mission` を省くと組み込みの飛行を使う。`--after <秒>` で始める時刻、`--follow <ユニット>` で写す相手を選ぶ |
| `--tour <出力先>` | 自動操縦でミッションを進め、出来事のたびに画像を作る。経過は `tour.txt` に、起こるたびに書き加えられる |
| `--size <幅>x<高さ>[@<倍率>]` | 窓、または `--shots` と `--tour` の画像の大きさと、画面の拡大率。窓は 960x540 以上 |

効果のない組み合わせ (`--film` と `--size`、`--bench` と `--no-vsync` など) は誤りになる。

`tools/shot.sh` は、画面のない環境でこれらを実行する。
