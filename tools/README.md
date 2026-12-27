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

完成したら、定義と画像を `art/<名前>/`、`_game.glb` を `packs/<パック>/models/<名前>/<名前>.glb` に、段階があれば `_1.glb` と `_2.glb` をその隣に同じ名前で置き、`model.toml` を書いて、`tools/check-models.sh` を実行する。`model.toml` の書き方は `docs/modding.md` にある。

## 定義

書式は `modelgen/src/spec.rs` に書かれている。座標は +X が右、+Y が上、+Z が後ろ、単位はメートルと度。

| 用途 | 部品と機能 |
| --- | --- |
| 胴体、船体 | `Loft` (断面ごとの色、補間、薄い風防の `shell`、帯の `bands`) |
| 翼、舵面 | `Wing` |
| 箱、筒、板、装甲 | `Block`, `Tube`, `Extrude` (くり抜きの `hollow`), `Hull` |
| 手すり、格子、配管、履帯 | `Rail`, `Truss`, `Pipe`, `Track` |
| 可動部、複製、鏡像 | `Group` |
| 家、塔、倉庫 | `Building` (下記) |
| 他の定義 | `Model(model: "cottage_1", at: (4.0, 0.0, 9.0), heading: 180.0)`。`level` で段階、`palette` で色を選べる。通りや村を組んで、モデルどうしの釣り合いを見るときに使う |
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
| `palette`, `alpha`, `prefabs`, `buildings`, `openings`, `views` | 同じ名前のものを置き換え、新しい名前のものを加える |
| `parts` | 元の部品に加える |
| `paints`, `far`, `open` | 書けば、元のものをすべて置き換える。書かなければ元のまま |

砲塔のような可動部の中身を変えるには、元の定義で `Group(use: "turret_extras")` のように置いたプレハブを、変種の `prefabs` で置き換える。元の定義のプレハブは空 (`[]`) でもよい。

### 共有の項目

`include: ["fittings"]` と書くと、`fittings.ron` の `palette`, `alpha`, `prefabs`, `buildings`, `openings` を、自分の定義に書いたのと同じように使える。同じ名前のものが定義にもあれば、定義のものを使う。共有のファイルは、定義と同じフォルダーか、その 1 つ上 (`art/`) に置く。`name` と `parts` は持たない。
`art/fittings.ron` には、地中海の島の色、窓、扉、家の型が入っている。

### 建物 `Building`

壁、屋根、窓、扉、装飾を、わずかな数値から作る。段階も自動で作られ、`far` に書いた部品はそれに加わる。

```ron
(
    name: "example_house",
    include: ["fittings"],
    grounded: true,
    palette: {"wall": (226, 220, 204)},
    parts: [
        Building(
            name: "house", like: "cottage", seed: 3,
            wings: [
                (x: (-4.0, 4.0), z: (-3.0, 3.0), front: [["window", "door", "window"]], back: [["window_back", "", "window_back"]], right: [["window"], ["window_attic"]]),
                (x: (-7.0, -3.8), z: (-2.0, 3.0), base: 0.0, floors: [2.2], roof: Shed(high: right), front: [["door_plain"]]),
            ],
            chimneys: [(at: (2.0, 0.8), color: "brick", cap: "roof")],
        ),
    ],
)
```

- `like` は、`buildings` にある型の名前。書かなかった項目は、その型から受け継ぐ。`openings` の窓や扉どうしも、`like` で受け継げる。型の装飾を外すには、帯の `height` を `0.0` に、リストを `[]` にする。
- `wings` は平面を作る長方形で、重ねて L 字や U 字にする。`x` と `z` の代わりに `outline` で、凸多角形にもできる。階の高さ `floors`、床の高さ `base`、屋根 `roof`、壁の色 `wall` は、棟ごとに変えられる。
- 屋根は `Gable` (切妻), `Hip` (寄棟), `Shed` (片流れ), `Flat` (手すり壁のある陸屋根)。色、棟瓦、瓦の筋、補修の跡は `tiles` に書く。
- `front`, `back`, `left`, `right` は、窓と扉の名前を階ごとに、外から見て左から順に並べたもの。他の棟に隠れない長さに等間隔で並び、`""` は空きになる。階の数より 1 つ多く書いたリストは、妻壁の三角の部分に入る。書かない側には `rhythm` の間隔で `seed` から選んだものが並び、`[]` と書いた側は壁だけになる。`outline` の棟では、`edges` に辺の順に書く。
- 窓と扉 (`openings`) は壁の奥へ沈む。桟 `panes`、枠 `surround`、窓台 `sill`、開いた鎧戸 `shutters`、バルコニー `balcony`、日よけ `awning`、階段 `steps`、任意のプレハブ `fit` を付けられる。`or` は、`seed` によって別のものに替わる割合を決める。
- 装飾は `plinth` (土台), `belt` (階の境の帯), `cornice` (軒下の帯), `corners` (隅石), `patches` (壁の斑や、漆喰の剥がれた石), `chimneys`, `stairs` (外階段)。
- 段階 1 には、壁と屋根のほかに、窓や扉などが大きいものから `budget` の三角形数まで入る。
- 収まらない窓、存在しない名前、どの棟の上にもない煙突は誤りになる。

家ごとに色を変えるマップのために、壁、屋根、鎧戸の主な色は、それぞれ 1 つにする。

### 段階 (遠くの簡単な形)

マップに多数置くモデルは、近くの形のほかに、遠くで見せる 2 段階の形を持つ。大きいものほど、遠くまで細かい形のまま見える。どのマップでも、細かさの設定が中のとき、段階 1 は家で 80 m か 110 m から、教会や倉庫で 300 m から、段階 2 は小さな家で 950 m から、大きな家と教会で 2.3 km から使われる。設定が低ければ近く、高ければ遠くなる。三角形は、家なら 60 と 14 ほどにする。

`far` に、各段階の部品のリストを近い方から順に書くと、`--game` が `<名前>_1.glb` と `<名前>_2.glb` も書き出す。形式は近くの GLB と同じで、すべてが 1 つの部分になる。リストが 1 つなら、段階 1 だけになる。`far` も `Building` も無いモデルは段階を持たない。

```ron
far: [
    [
        Tube(name: "mast", color: "near", sides: 4, from: (0.0, -1.0, 0.0), to: (0.0, 6.0, 0.0), r: (0.15, 0.1)),
        Block(name: "lamp", color: "lamp", at: (0.0, 6.1, -0.6), size: (0.4, 0.2, 1.4)),
    ],
    [Tube(name: "mast", color: "near", sides: 3, from: (0.0, -1.0, 0.0), to: (0.0, 6.2, 0.0), r: (0.15, 0.15))],
],
```

- 色 `near` は、近くのモデルが同じ場所で見せている色になる。面ごとに調べ、1 つの色が大部分を占めればその色、そうでなければ平均の色を使う。`near` の面のうち、同じ段階の他の部品に覆われたものは除かれる。
- 近くのモデルと外形の範囲がはっきり違う段階、前の段階より三角形の多い段階、部品の無い段階は誤りになる。
- `paints` は段階には使われない。
- `<名前>_levels.png` に、近くの形と 2 つの段階が並ぶ。上の行は大きく、中と下の行は、ゲームが細かさの設定が中のときに段階 1 と段階 2 に替える距離で、画面に映る大きさの画素を拡大したもの。替わる距離で、輪郭と色の違いが目立たないことを確かめる。

`grounded: true` は、`y = 0` に地面があり、地中まで続く建物などに付ける。地中で真下を向く面が、近くの形と段階の両方から除かれる。

`open: [Z]` は、塀や柵のように、同じものを Z の方向に隙間なくつなぐモデルに付ける。段階から、両端の面が除かれる。

| コマンド | 内容 |
| --- | --- |
| `modelgen <定義> --game` | 一緒に動く部品を 1 つのメッシュにまとめた `<名前>_game.glb` と、段階があれば `<名前>_1.glb`, `<名前>_2.glb`, `<名前>_levels.png` も書き出す |
| `modelgen <定義> --parts` | 部品名ごとの三角形数も表示する |
| `modelgen <定義> --keep-hidden` | 他の部品に埋まった面を削らずに残す |
| `modelgen compare <旧> <新> [出力先]` | 同名の画像を比べる。出力先を渡すと、最も変わった場所の拡大画像を書き出す |
| `scripts/gear_axis.py` | 脚を格納するヒンジの軸と角度を求める |

## 検査で分かることと分からないこと

- ツールは、部品の表面の隙間、本体から離れて浮いた部品、塗装による形の変化を見つけると 0 以外で終了する。書式にない項目名も誤りとして扱う。
- 浮きの許容値はモデルの大きさに比例するため、艦船では小さな隙間を見逃す。
- 可動部どうしの衝突、重なった面のちらつき、形の良し悪しは検査できない。画像を見て確かめる。
- 同じ可動部に属する、閉じた不透明な部品に埋まった面は GLB から除かれる。操縦士や兵装のように、ゲーム中に隠したり切り離したりする部品は `Group` に `separate: true` を付ける。別の可動部として扱われ、埋まった面も残る。
