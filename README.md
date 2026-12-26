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
| `tools/` | モデル制作ツール (`tools/README.md` を参照)、確認用の撮影、配布物の作成 |

## 準備

クローンの前に `git-lfs` を導入し、`git lfs install` を一度実行する。ほかに Rust が要る。モデルの検査には Node.js を使う。

## 使い方

```bash
cargo run -p kazakiri
cargo test --workspace
cargo run -p kazakiri-check
tools/shot.sh /tmp/shot --mission std:training
tools/check-models.sh
```
