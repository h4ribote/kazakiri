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

`out/` には書式の例として `example.ron` が入る。既存のモデルを直すときは、`new-workspace.sh` に作業名に続けてモデル名を渡すと、その定義と、それが `extends` で元にしている定義も入る。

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

`Track` に `phases: 4` を付けると、同じ履帯を、前進するときに動く向きへ 1 枚の 4 分の 1 ずつずらした `<名前>_0` から `<名前>_3` までの部分になる。ゲームは `model.toml` の `cycles` に従って 1 つずつ見せる。確認用画像、検査、三角形数は最初の 1 つだけを対象にする。`cycles` の `length` には、出力に `link=` として表示される 1 枚の長さを書く。

### 変種

`extends` に別の定義の名前を書くと、その定義を元にした変種になる。元の定義は、同じフォルダーか、`art/` のように隣にある同名のフォルダーから読まれる。

```ron
(
    name: "red_ifv",
    extends: "ifv",
    without: ["antenna", "smoke"],
    palette: {"green": (62, 74, 48)},
    prefabs: {"turret_extras": [Group(use: "searchlight", offset: (0.5, 2.6, -0.4))]},
    paints: [(color: "red", axis: X, facing: 1.0, mirror: true, on: ["hull"], outline: [(3.0, 1.0), (3.2, 1.2), (3.0, 1.4), (2.8, 1.2)])],
)
```

| 項目 | 変種での意味 |
| --- | --- |
| `without` | 元の定義から除く部品の名前。グループは、使っているプレハブの名前でも指せる。グループやプレハブの中からも除かれ、どこにもない名前は誤りになる |
| `palette`, `alpha`, `prefabs`, `views` | 同じ名前のものを置き換え、新しい名前のものを加える |
| `parts` | 元の部品に加える |
| `paints` | 書けば、元の塗装をすべて置き換える。書かなければ元の塗装のまま |

砲塔のような可動部の中身を変えるには、元の定義で `Group(use: "turret_extras")` のように置いたプレハブを、変種の `prefabs` で置き換える。元の定義のプレハブは空 (`[]`) でもよい。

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
