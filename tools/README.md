# モデル制作ツール

モデルは RON のテキスト定義から作る。`modelgen` が GLB と確認用画像を出力し、`glbcheck` が GLB を公式バリデーターで検査する。

## 手順

```bash
tools/new-workspace.sh cargo-plane
cd work/cargo-plane
cargo build --release
./target/release/modelgen out/cargo-plane.ron --game
../../tools/glbcheck/run.sh out/cargo-plane_game.glb
```

`out/` には書式の例として `example.ron` が入る。既存のモデルを直すときは、`new-workspace.sh` に作業名に続けてモデル名を渡すと、その定義も入る。

完成したら、定義と画像を `art/<名前>/`、`_game.glb` を `packs/<パック>/models/<名前>/<名前>.glb` に置き、`model.toml` を書いて、`tools/check-models.sh` を実行する。`model.toml` の書き方は `docs/modding.md` にある。

## 定義

書式は `modelgen/src/spec.rs` に書かれている。座標は +X が右、+Y が上、+Z が後ろ、単位はメートルと度。

| 用途 | 部品と機能 |
| --- | --- |
| 胴体、船体 | `Loft` (断面ごとの色、補間、薄い風防の `shell`、帯の `bands`) |
| 翼、舵面 | `Wing` |
| 箱、筒、板、装甲 | `Block`, `Tube`, `Extrude` (くり抜きの `hollow`), `Hull` |
| 手すり、格子、配管、履帯 | `Rail`, `Truss`, `Pipe`, `Track` |
| 可動部、複製、鏡像 | `Group` |
| 迷彩、線、文字、開口 | `paints` の `outline`, `disc`, `line`, `text`, `cut` |

| コマンド | 内容 |
| --- | --- |
| `modelgen <定義> --game` | 一緒に動く部品を 1 つのメッシュにまとめた `<名前>_game.glb` も書き出す |
| `modelgen <定義> --parts` | 部品名ごとの三角形数も表示する |
| `modelgen <定義> --keep-hidden` | 他の部品に埋まった面を削らずに残す |
| `modelgen compare <旧> <新> [出力先]` | 同名の画像を比べる。出力先を渡すと、最も変わった場所の拡大画像を書き出す |
| `scripts/gear_axis.py` | 脚を格納するヒンジの軸と角度を求める |

## 検査で分かることと分からないこと

- ツールは、部品の表面の隙間、本体から離れて浮いた部品、塗装による形の変化を見つけると 0 以外で終了する。書式にない項目名も誤りとして扱う。
- 浮きの許容値はモデルの大きさに比例するため、艦船では小さな隙間を見逃す。
- 可動部どうしの衝突、重なった面のちらつき、形の良し悪しは検査できない。画像を見て確かめる。
- 同じ可動部に属する、閉じた不透明な部品に埋まった面は GLB から除かれる。操縦士や兵装のように、ゲーム中に隠したり切り離したりする部品は `Group` に `separate: true` を付ける。別の可動部として扱われ、埋まった面も残る。
