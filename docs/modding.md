# パックの書き方

ゲームの内容 (機体、艦船、兵器、建物、モデル、マップ、ミッション) は、すべて `packs/` の中のパックに書かれている。
標準の内容 `packs/std` もパックの 1 つで、Mod は標準パックと同じことができる。
書き方の見本として `packs/example` が付属する。

この文書の TOML の例はすべて、テストが読み込んで検査している。

## はじめての Mod

長く飛ぶ対艦ミサイルと、それを積んだ機体を作り、対艦攻撃のミッションで使う。

1. `packs/my_mod/pack.toml` を作る。フォルダーの名前 `my_mod` がパックの名前になる。

```toml file=my_mod/pack.toml
name = { ja = "はじめての Mod", en = "My first mod" }
version = "1.0.0"
requires = ["std"]
```

2. `packs/my_mod/units/gannet_long.toml` を作る。標準の対艦ミサイル `std:gannet` を引き継ぎ、変えたい値だけを書く。この定義の ID は `my_mod:gannet_long` になる。

```toml file=my_mod/units/gannet_long.toml
extends = "std:gannet"
name = { ja = "長距離対艦ミサイル", en = "Long range anti-ship missile" }

[motion]
lifetime = "240s"
# 配列は丸ごと置き換わる。最後の段が長く燃え、長く速さを保つ。
stages = [
    { acceleration = "0g", time = "0.6s" },
    { acceleration = "4g", time = "4s", speed = "0.85mach" },
    { acceleration = "0.9g", time = "230s", speed = "0.85mach" },
]
```

3. `packs/my_mod/units/interceptor.toml` を作る。標準の機体の発射装置 `gannet` が放つものを新しいミサイルに変え、発射できる距離も伸ばす。

```toml file=my_mod/units/interceptor.toml
extends = "std:interceptor"
name = { ja = "長距離型迎撃機", en = "Long range interceptor" }

[components.gannet]
unit = "my_mod:gannet_long"
range = ["5km", "60km"]
```

4. `packs/my_mod/missions/long_shot.toml` を作る。対艦攻撃のミッションを引き継ぎ、プレイヤーの機体を変える。

```toml file=my_mod/missions/long_shot.toml
extends = "std:strike"
name = { ja = "遠距離からの対艦攻撃", en = "Long range strike" }
order = 200

[units.viper]
unit = "my_mod:interceptor"
```

5. 誤りがないか確かめる。

```bash
cargo run -p kazakiri-check
```

6. ゲームを起動すると、ミッションの一覧に加わっている。

## 共通の規則

### ファイルと名前

```mermaid
flowchart LR
    packs[packs/] --> mod[my_mod/]
    mod --> info[pack.toml]
    mod --> units[units/]
    mod --> models[models/]
    mod --> maps[maps/]
    mod --> missions[missions/]
    units --> gannet[gannet_long.toml]
    models --> boat[boat/]
    boat --> model[model.toml]
    boat --> glb[boat.glb]
```

- 定義は 1 つにつき 1 ファイルで、`<種類>s/<名前>.toml` か `<種類>s/<名前>/<種類>.toml` に置く。種類は `unit`、`model`、`map`、`mission` の 4 つ。両方の形で同じ名前を定義すると誤りになる。
- モデルや画像のように他のファイルを伴う定義は、フォルダーにまとめる後者の形が向く。
- 他の定義からは ID `<パック>:<名前>` で参照する。
- パック、定義、項目の名前には、英小文字、数字、`_`、`-` だけを使う。論理ブロックの名前には `.` も使える。
- 他のパックの定義を参照、継承、変更するには、`pack.toml` の `requires` にそのパックを書く。
- `.` で始まるファイルとフォルダーは読み込まれない。
- `pack.toml` 以外の定義をパックのフォルダーに直接置くと読み込まれず、誤りになる。
- ファイルの文字コードは UTF-8。
- 表の見出し `[...]` より下に書いた項目は、その表に入る。`health` のような一番上の項目は、最初の見出しより前に書く。

### 値の書き方

量は単位を付けた文字列で書く。単位のない数や、種類の違う単位は誤りになる。

| 量 | 単位 | 例 |
| --- | --- | --- |
| 質量 | `kg`, `t`, `lb` | `"19.5t"` |
| 力 | `N`, `kN`, `lbf` | `"128kN"` |
| 長さ | `m`, `km`, `ft`, `nm` (海里) | `"9km"` |
| 面積 | `m2`, `ft2` | `"48.5m2"` |
| 角度 | `deg`, `rad` | `"35deg"` |
| 角速度 | `deg/s`, `rad/s` | `"210deg/s"` |
| 流量 | `kg/s` | `"2.8kg/s"` |
| 時間 | `s`, `min` | `"90s"` |
| 速さ | `m/s`, `km/h`, `kt` | `"280m/s"` |
| 飛行速度 | 速さの単位と `mach` | `"0.93mach"` |
| 加速度 | `m/s2`, `g` | `"20g"` |

- 負の値を書けるのは、長さと角度だけ。値の範囲が決まっている項目は、以下の章の表に範囲を示す。範囲の外の値は誤りになる。
- 下限と上限のように 2 つの値を並べる項目は、小さい方を先に書く。
- 地図上の位置は `[東, 北]` で、マップの中央が `[0, 0]`。単位のない数はメートルで、`["9km", -400]` のように単位も付けられる。
- ミッションでは、位置の代わりに、マップの `places` にある地点の名前を `at = "strait"` のように書ける。
- 方位は北から時計回りの角度。
- モデルの位置と方向は `[右, 上, 後ろ]` のメートルで、単位を付けない。機首の方向は `[0, 0, -1]`。
- プレイヤーに見せる文は、1 つの文字列か、`{ ja = "海", en = "Sea" }` のような言語ごとの表。表示する言語が無ければ英語、それも無ければ書かれている文が使われる。
- 色は赤、緑、青を 2 桁ずつの 16 進数で書いた `"#rrggbb"`。

### 継承 `extends`

`extends = "std:gannet"` と書いた定義は、親のすべてを引き継ぎ、書いた項目だけを変えた新しい定義になる。
親は他のパックの定義でもよく、親がさらに別の定義を継承していてもよい。

重ね方は次のとおり。

- 表は項目ごとに重ねる。書いていない項目は親のまま残る。
- 数、文字列、配列は丸ごと置き換える。
- 親に無い項目は加わる。
- 値が `{ remove = true }` の項目は消える。親に無い項目を消そうとすると誤りになる。
- 種類が変わる表は、重ねずに丸ごと置き換える。種類とは、`type`、`block`、または `{ destroyed = [...] }` のように項目の名前で選ぶ形 (誘導の方式、条件、動作、開始位置、目印) のこと。
- `file` で指すファイルは、それを書いた定義の隣にあるものが使われる。

```toml in=missile
[motion]
max_load = 20                       # この値だけが変わる

[components.seeker]
range = "12km"                      # 部品の他の値は親のまま残る

[components]
warhead = { remove = true }         # 部品を消す

[logic]
"seeker.on" = { block = "present", input = "launch.track" }   # block が変わるので丸ごと置き換わる
```

### 変更 `patch`

`patch = "std:gannet"` と書いたファイルは、新しい定義を作らず、既存の定義そのものを変える。
変更は、その定義を使うすべてのミッションと、それを継承するすべての定義に及ぶ。
重ね方は `extends` と同じ。

- ファイル名は自由で、ID にはならない。
- 1 つの定義を複数のパックが変える場合は、`requires` で必要とされるパックが先、それ以外は名前の順に重なる。
- `patch` と、`extends` や `abstract` は同時に書けない。

```toml file=my_mod/units/patch_gannet.toml
patch = "std:gannet"
description = { ja = "海面近くを飛ぶ対艦ミサイル", en = "Sea skimming anti-ship missile" }
```

### ひな型 `abstract`

`abstract = true` の定義は、継承されるためだけにある。
必須の項目が欠けていてもよく、ミッションや発射装置からは使えない。
この印は、継承した定義には引き継がれない。

```toml file=my_mod/units/base_building.toml
abstract = true
class = "structure"
signature = { front = "80m2", side = "80m2", rear = "80m2" }
motion = { type = "fixed" }
```

```toml file=my_mod/units/bunker.toml
extends = "my_mod:base_building"
name = { ja = "掩体壕", en = "Bunker" }
health = 400
```

### エディターの補完

ファイルの先頭に次の形の行を書くと、VS Code の拡張機能 Even Better TOML などが、項目の補完、説明の表示、誤りの指摘をする。
パスはそのファイルから見た `schemas/` の場所で、`unit.json`、`model.json`、`map.json`、`mission.json`、`pack.json` がある。

```text
#:schema ../../../schemas/unit.json
```

### 表の見方

以下の章の表で、「既定」は項目を書かなかったときの値を表す。
「必須」の項目は、継承元にも無ければ誤りになる。

## パック `pack.toml`

<!-- fields: PackInfo -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `name` | 文 | 必須 | パックの名前 |
| `description` | 文 | 空 | 説明 |
| `version` | 文字列 | 必須 | 版 |
| `author` | 文字列 | 空 | 作者 |
| `requires` | パック名の配列 | `[]` | 先に読み込むパック。ここに書いたパックと、それらが必要とするパックの定義だけを使える |

## ユニット `units/`

世界に存在するものは、機体、艦船、ミサイル、チャフ、建物のどれも「ユニット」で、動き方 `motion`、部品 `components`、信号をつなぐ論理 `logic` からなる。

<!-- fields: Unit -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `name` | 文 | 必須 | 名前 |
| `description` | 文 | 空 | 説明 |
| `class` | 分類 | 必須 | センサーと射撃管制が目標を選ぶときの分類 |
| `model` | モデルの ID | なし | 表示するモデル。無ければ見えない |
| `health` | 数 | `1` | 破壊されるまでに耐える損傷。0 より大きい |
| `size` | 長さ | 下記 | 弾と爆発が当たる体の幅。0 より大きい |
| `signature` | 表 | 必須 | レーダー反射断面積 |
| `motion` | 表 | 必須 | 動き方。`type` で選ぶ |
| `components` | 名前付きの表 | 空 | 部品。`type` で選ぶ。名前は信号名やミッションの指示で使う |
| `logic` | 名前付きの表 | 空 | 論理ブロック。`block` で選ぶ。名前は出力する信号の名前になる |

`size` を書かなければ、ミサイルは 0.5 m、雲は 1 m、動かないものは 10 m になる。
機体は `hull` の点から、艦船は全長、幅、喫水から体の大きさが決まるので、`size` は使われない。

`class` に使える分類:

<!-- variants: Class -->
| 分類 | 意味 |
| --- | --- |
| `aircraft` | 航空機 |
| `ship` | 艦船 |
| `vehicle` | 車両 |
| `structure` | 建物 |
| `missile` | ミサイル |
| `decoy` | おとり |

`signature` は 3 方向から見たレーダー反射断面積で、間の方向ではなだらかに変わる:

<!-- fields: Signature -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `front` | 面積 | 必須 | 正面 |
| `side` | 面積 | 必須 | 側面 |
| `rear` | 面積 | 必須 | 後方 |

### 動き方 `type = "aircraft"`

固定翼機。飛行の係数は、`performance` に書いた性能を満たすように計算で求められる。
満たせない性能は誤りになり、推力に対して速すぎる場合は、出せる最も高い速さが示される。
全長と質量に対して大きすぎる主翼や、面積に対して翼幅が狭すぎる主翼も誤りになる。

<!-- fields: Motion.aircraft -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `center` | モデルの位置 | 必須 | 重心 |
| `length` | 長さ | 必須 | 全長。5 m から 100 m |
| `mass` | 表 | 必須 | 質量 |
| `wing` | 表 | 必須 | 主翼 |
| `engine` | 表 | 必須 | エンジン全体 |
| `performance` | 表 | 必須 | 性能の目標 |
| `legs` | 表の配列 | 必須 | 脚。3 本以上が要り、重心は前後の脚の間にある |
| `hull` | モデルの位置の配列 | 必須 | 機体の最も外側の点。地面に触れると擦れるか壊れる。1 つ以上 |
| `overrides` | 表 | 空 | 計算で求める代わりに直接与える係数 |

`mass`:

<!-- fields: MassLimits -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `empty` | 質量 | 必須 | 搭載品を含み燃料を除く質量。0 より大きい |
| `fuel` | 質量 | 必須 | 満載の燃料。0 より大きい |

`wing`:

<!-- fields: Wing -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `area` | 面積 | 必須 | 翼面積。0 より大きい |
| `span` | 長さ | 必須 | 翼幅。3 m から 100 m で、`length` の 10 分の 1 以上 |
| `stall` | 角度 | 必須 | 揚力が最大になる迎角。0 度より大きく 45 度以下 |

`engine`:

<!-- fields: Engine -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `dry` | 力 | 必須 | 海面で静止しているときの、再燃焼なしの推力。0 より大きい |
| `reheat` | 力 | 必須 | 再燃焼ありの推力。`dry` 以上 |
| `dry_flow` | 流量 | 必須 | 再燃焼なしの燃料流量 |
| `reheat_flow` | 流量 | 必須 | 再燃焼ありの燃料流量 |
| `spool` | 時間 | 必須 | 推力がレバーに追いつく時間。0 より大きい |

`performance` は、断りがなければ燃料が半分のときの値。速さ、高度、横転の速さは 0 より大きい:

<!-- fields: Performance -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `dry_speed` | 飛行速度 | 必須 | 海面近くの再燃焼なしの水平速度 |
| `sea_speed` | 飛行速度 | 必須 | 海面近くの再燃焼ありの水平速度。マッハ 0.85 と `dry_speed` より速い |
| `high_speed` | 飛行速度 | 必須 | 高度 `altitude` の再燃焼ありの水平速度。マッハ数で `sea_speed` より速い |
| `altitude` | 長さ | 必須 | `high_speed` の高度 |
| `landing_speed` | 飛行速度 | 必須 | 燃料が 4 分の 1 でフラップを下ろしたときの進入速度。失速速度の 1.2 倍 |
| `roll_rate` | 角速度 | 必須 | 最大荷重を出せる最も低い速度での横転の速さ |
| `max_load` | 数 | 必須 | 最大の荷重倍数 (g)。1 より大きい |
| `min_load` | 数 | 必須 | 最小の荷重倍数 (g)。0 以下 |

`legs` の 1 本:

<!-- fields: Leg -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `at` | モデルの位置 | 必須 | 地上で静止しているときのタイヤの最下点 |
| `steers` | 真偽 | `false` | 地上で操向する |
| `brakes` | 真偽 | `false` | ブレーキがある |

`overrides` の係数は、どれも 0 より大きい:

<!-- fields: Overrides -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `lift_max` | 数 | 計算値 | 最大揚力係数 |
| `drag_subsonic` | 数 | 計算値 | 亜音速の抗力係数 |
| `drag_transonic` | 数 | 計算値 | 遷音速の抗力係数 |
| `drag_supersonic` | 数 | 計算値 | 超音速の抗力係数 |

```toml in=aircraft
[motion]
type = "aircraft"
center = [0.0, 2.25, 11.35]
length = "19m"
mass = { empty = "17.5t", fuel = "7.0t" }
wing = { area = "48.5m2", span = "12.6m", stall = "21deg" }
engine = { dry = "128kN", reheat = "216kN", dry_flow = "2.8kg/s", reheat_flow = "11.5kg/s", spool = "2.2s" }
legs = [
    { at = [0.0, 0.0, 6.28], steers = true },
    { at = [-1.72, 0.0, 12.08], brakes = true },
    { at = [1.72, 0.0, 12.08], brakes = true },
]
hull = [[0.0, 1.75, 0.2], [-6.3, 2.35, 13.9], [6.3, 2.35, 13.9], [0.0, 1.05, 12.9]]

[motion.performance]
dry_speed = "0.9mach"
sea_speed = "1.1mach"
high_speed = "2.1mach"
altitude = "11km"
landing_speed = "140kt"
roll_rate = "180deg/s"
max_load = 7.5
min_load = -3
```

### 動き方 `type = "ship"`

水上の船。モデルは喫水線が高さ 0 になるように作る。
`draft` に少し余裕を加えた深さより浅い海には入らず、針路の先に陸や浅瀬があれば避け、避けられなければ手前で止まる。
長さ、速さ、時間は、どれも 0 より大きい。

<!-- fields: Motion.ship -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `length` | 長さ | 必須 | 全長 |
| `beam` | 長さ | 必須 | 幅 |
| `draft` | 長さ | 必須 | 喫水 |
| `center` | モデルの位置 | 必須 | 船体の中央。ここを中心に旋回し、兵器もここを狙う |
| `max_speed` | 速さ | 必須 | 最大の速さ |
| `response` | 時間 | 必須 | 停止から、指示された速さの 9 割に達する時間 |
| `turning_radius` | 長さ | 必須 | 舵を一杯に切ったときの旋回半径 |
| `sinks_in` | 時間 | `"90s"` | 破壊されてから沈んで消えるまでの時間 |

```toml in=ship
[motion]
type = "ship"
length = "150m"
beam = "17m"
draft = "5m"
center = [0.0, 0.0, 75.0]
max_speed = "30kt"
response = "60s"
turning_radius = "600m"
```

### 動き方 `type = "missile"`

ミサイルや爆弾。向かう先は論理の出力 `steer` で決まり、`steer` が空なら操舵せずに落ちていく。
舵で出せる荷重は、速さの 2 乗と空気の濃さに比例して増え、`max_load` で頭打ちになる。
急な旋回は速さを奪う。

<!-- fields: Motion.missile -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `center` | モデルの位置 | `[0, 0, 0]` | モデルが回る中心 |
| `stages` | 表の配列 | `[]` | 推進の段。発射から順に燃える。無ければ爆弾のように落ちる |
| `drag` | 数 | 必須 | 抗力面積を質量で割った値 (m2/kg)。0 から 0.05 |
| `max_load` | 数 | 必須 | 横方向の最大の荷重倍数 (g)。0 以上 |
| `corner_speed` | 速さ | `"300m/s"` | 海面近くで `max_load` を出せるようになる速さ。0 より大きい |
| `stall_speed` | 速さ | `"80m/s"` | これより遅いと舵が効かない |
| `response` | 時間 | `"0.2s"` | 望む加速度の変化に機体の大半が追いつく時間 |
| `lifetime` | 時間 | 必須 | 飛行を終えるまでの時間。弾頭があれば自爆する。0 より大きい |

`stages` の 1 段:

<!-- fields: Stage -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `acceleration` | 加速度 | 必須 | 推力を質量で割った値。`"0g"` なら燃えずに進む |
| `time` | 時間 | 必須 | 燃える時間。0 より大きい |
| `speed` | 飛行速度 | なし | 推力を絞って保つ速さ。0 より大きい。無ければ燃え切るまで全力 |

```toml in=missile
[motion]
type = "missile"
stages = [
    { acceleration = "6g", time = "3s" },
    { acceleration = "1g", time = "200s", speed = "280m/s" },
]
drag = 0.00005
max_load = 12
corner_speed = "250m/s"
response = "0.3s"
lifetime = "210s"
```

### 動き方 `type = "cloud"`

チャフのように空中に浮かび、広がって消えるもの。
放ったユニットの速さはすぐに失われ、ほとんどその場に漂う。

<!-- fields: Motion.cloud -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `sink` | 速さ | 必須 | 最後に落ち着く、沈む速さ |
| `slowing` | 時間 | `"0.4s"` | 最初の速さの大半を空気に奪われる時間 |
| `bloom` | 時間 | 必須 | 広がって `signature` の大きさになるまでの時間 |
| `lifetime` | 時間 | 必須 | 消えるまでの時間。後半は反射がしだいに弱まる。0 より大きい |

```toml file=my_mod/units/chaff_heavy.toml
name = { ja = "大型チャフ", en = "Heavy chaff" }
class = "decoy"
signature = { front = "60m2", side = "60m2", rear = "60m2" }
motion = { type = "cloud", sink = "1.5m/s", bloom = "2s", lifetime = "40s" }
```

### 動き方 `type = "fixed"`

地面に立って動かないもの。項目はない。

<!-- fields: Motion.fixed -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |

### 部品に共通の項目

- `mount` は、部品を取り付けるモデルの取り付け位置 (`mounts` の名前)。取り付け位置のある部品は、近くの爆発で壊れることがある。無ければユニットの中心にあり、前を向く。
- `type = "fixed"` のユニットの中心は地面の高さにある。レーダーとデータリンクには、地面から十分に高い `mount` を付ける。低いと、陸に遮られて遠くまで届かない。モデルが無ければ `mount` も無い。
- 部品の信号とスイッチは、部品の名前を付けて論理から使う。名前が `seeker` のレーダーなら `seeker.track` や `seeker.on`。
- ミッションの `switches` では、どの部品も入れるか切ることができる。

### 部品 `type = "radar"`

電波の反射で目標を見つける。見え方は「探知と情報の共有」を参照。

- 信号: `track` (追っている目標)、`jam` (最も強い妨害電波の方向)
- スイッチ: `on` (入れるか切る)、`cue` (最初に探す場所の目標)

`track` は、最初は最も強く映る目標で、数倍強い別の目標が現れるまで同じ目標を追う。
近くに並んだ反射は 1 つに混ざり、その間の位置に見える。このため、チャフは追われている目標の位置をずらしたり、追跡を奪ったりする。

`azimuth` が `"180deg"` のアンテナは、`period` ごとに 1 回転する。
それより狭いアンテナは、取り付け位置がモデルの動く部分 (`part`) にあれば目標の方を向き、無ければ正面を向いたままになる。
向く先は、`cue` の目標、ユニットの目標、最も近い敵の順に選ばれる。

<!-- fields: Component.radar -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `mount` | 取り付け位置 | なし | 取り付け位置 |
| `band` | 名前 | 必須 | 周波数帯の名前。同じ名前の妨害装置と警報装置が作用する |
| `range` | 長さ | 必須 | 1 m2 の目標を見つけられる距離。0 より大きい |
| `azimuth` | 角度 | `"180deg"` | 見える範囲の、取り付け位置の向きから左右の片側の幅。0 度より大きく 180 度以下 |
| `elevation` | 角度 2 つ | `["-90deg", "90deg"]` | 見える範囲の、取り付け位置の向きから測った下端と上端。-90 度から 90 度 |
| `turn_rate` | 角速度 | `"60deg/s"` | 目標の方を向くアンテナの、向きを変える速さ |
| `beam` | 角度 | `"3deg"` | ビームの幅。狭いほど方向を正確に測り、目標から離れた妨害電波に強い。0 度より大きく 180 度以下 |
| `period` | 時間 | `"0.5s"` | 同じ目標を見る間隔 |
| `detects` | 分類の配列 | `[]` | 探す目標の分類。空ならすべて。おとりは目標と見分けられず、常に見える |
| `minimum_speed` | 速さ | なし | 近づくか遠ざかる速さがこれより小さい反射を、遅いほど強く抑える。漂うチャフの大半を消すが、横切って飛ぶ目標も見失いやすい。0 なら、書かないときと同じで何も抑えない |
| `role` | 役割 | `"search"` | 使い道。警報装置が知らせる危険の度合いも決まる |
| `on` | 真偽 | `true` | 最初から動いている |

`role` に使える役割:

<!-- variants: RadarRole -->
| 役割 | 意味 |
| --- | --- |
| `search` | 捜索。最も軽い警告 |
| `fire` | 射撃管制。撃たれる前触れとして警告される |
| `seeker` | ミサイルの誘導。最も重い警告。見つけた目標は、積んでいるユニットだけが使い、陣営には知らされない |

周波数帯の名前は自由に決められる。標準パックは、遠くを見る捜索レーダーに `X` より低い `S` を、射撃管制、シーカー、機上レーダー、水上レーダーに `X` を使う。
標準の妨害装置と警報装置を働かせるには、大文字も含めて同じ名前にする。

```toml in=ship
[components.air_radar]
type = "radar"
band = "S"
range = "60km"
elevation = ["-5deg", "70deg"]
period = "2s"
beam = "2deg"
detects = ["aircraft", "missile"]
minimum_speed = "30m/s"
```

### 部品 `type = "jammer"`

敵のレーダーに雑音を送り、自分と、レーダーから見て近い方向にいる味方を隠す。
近づくと反射の方が強くなり、見破られる。
シーカーは `jam` の信号で妨害電波の源へ向かうことができる。

- スイッチ: `on` (入れるか切る)

<!-- fields: Component.jammer -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `mount` | 取り付け位置 | なし | 取り付け位置 |
| `band` | 名前 | 必須 | 妨害する周波数帯 |
| `range` | 長さ | 必須 | こちらを見るレーダーの中で、妨害電波がレーダー自身の雑音と同じ強さになる距離。0 より大きい |
| `azimuth` | 角度 | `"180deg"` | 妨害できる範囲の、取り付け位置の向きから左右の片側の幅。0 度より大きく 180 度以下 |
| `on` | 真偽 | `false` | 最初から動いている |

```toml in=aircraft
[components.jammer]
type = "jammer"
band = "X"
range = "40km"
azimuth = "60deg"
```

### 部品 `type = "warning"`

自分を照らす敵のレーダーを知らせる。
レーダーの役割が重いものほど危険とみなし、同じ役割なら強く聞こえるものを選ぶ。
自動操縦の回避は、この部品の警告で始まる。

- 信号: `threat` (最も危険なレーダーの方向)

<!-- fields: Component.warning -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `mount` | 取り付け位置 | なし | 取り付け位置 |
| `bands` | 名前の配列 | 必須 | 聞こえる周波数帯 |
| `reach` | 数 | `3` | レーダーが聞こえる距離。そのレーダーの `range` の何倍かで表す。0 より大きい |

```toml in=aircraft
[components.warning]
type = "warning"
bands = ["S", "X"]
reach = 2.5
```

### 部品 `type = "datalink"`

同じ陣営で、同じ名前の網にいるユニットと探知を共有する。
ミサイルに付けると、発射した後も、発射したユニットが見ている目標の動きを受け取れる。
1 つのユニットに、網ごとに 1 つずつ、いくつでも付けられる。
標準のミサイルは網 `tactical` だけを聞くので、別の網を使うユニットから放つなら、`tactical` のデータリンクをもう 1 つ付ける。

- 信号: `track` (割り当てられた目標。発射されたユニットなら、発射時の目標)

<!-- fields: Component.datalink -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `mount` | 取り付け位置 | なし | 取り付け位置 |
| `net` | 名前 | 必須 | 網の名前。標準パックのユニットはすべて `tactical` を使う |
| `range` | 長さ | 必須 | 届く距離。相手の `range` と比べて短い方が使われる。0 より大きい |
| `delay` | 時間 | `"0s"` | このユニットが測ってから、相手が受け取るまでの遅れ |

```toml in=ship
[components.link]
type = "datalink"
net = "tactical"
range = "80km"
delay = "0.5s"
```

### 部品 `type = "launcher"`

別のユニットを放つ。ミサイル、チャフのほか、どのユニットでもよい。
放たれたユニットは、放った側の速度を引き継ぎ、取り付け位置の向きに出る。

<!-- fields: Component.launcher -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `unit` | ユニットの ID | 必須 | 放つもの |
| `count` | 整数 | 必須 | 搭載数。5000 以下。ミッションの `loads` で減らせる |
| `mounts` | 取り付け位置の配列 | `[]` | 順に使う取り付け位置 |
| `against` | 分類の配列 | `[]` | 自動操縦と射撃管制が、この発射装置を使う目標の分類。空ならすべて |
| `turret` | 表 | なし | 発射の前に目標の方を向く砲塔。無ければ取り付け位置の向きのまま放つ |
| `shown` | 真偽 | `false` | 搭載しているものを `mounts` に表示する |
| `interval` | 時間 | `"0.5s"` | 発射の最短の間隔 |
| `needs_target` | 真偽 | `true` | 目標がなければ放たない |
| `range` | 長さ 2 つ | 制限なし | 目標までの最短と最長の距離 |
| `speed` | 速さ | `"0m/s"` | 取り付け位置の向きに加える速さ |

```toml in=aircraft
[components.chaff]
type = "launcher"
unit = "my_mod:chaff_heavy"
count = 30
interval = "0.3s"
needs_target = false
speed = "20m/s"
```

`needs_target = false` で `decoy` のユニットを放つ発射装置を、自動操縦はチャフの散布に使う。

`turret` は、発射装置と機関砲の向きの変え方で、角度は取り付け位置の向きから測る:

<!-- fields: Turret -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `rate` | 角速度 | `"1rad/s"` | 左右と上下それぞれの、向きを変える速さ。0 より大きい |
| `azimuth` | 角度 2 つ | `["-180deg", "180deg"]` | 左 (負) と右の限界。-180 度から 180 度で、取り付け位置の向きを間に含む |
| `elevation` | 角度 2 つ | `["-90deg", "90deg"]` | 下 (負) と上の限界。-90 度から 90 度 |

砲塔のある発射装置は、目標の方を向き終えてから放つ。目標が上下の限界の外にあれば、限界まで向けて放つ。

### 部品 `type = "gun"`

近距離の連射。射撃管制の `weapons` に書かれたものだけが撃つ。
命中の割合は、散らばり、距離、目標の見かけの大きさ、目標の位置の誤差から決まる。

<!-- fields: Component.gun -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `mount` | 取り付け位置 | なし | 取り付け位置 |
| `range` | 長さ | 必須 | 射程。0 より大きい |
| `rate` | 数 | 必須 | 1 秒間の発射数。0 より大きい |
| `rounds` | 整数 | 必須 | 弾数 |
| `damage` | 数 | 必須 | 1 発の損傷。0 以上 |
| `spread` | 角度 | 必須 | 弾の散らばりの標準偏差。0 より大きい |
| `burst` | 時間 | `"0.5s"` | 1 回の連射の長さ。0 より大きい。目標に届く間は続けて繰り返す |
| `turret` | 表 | 下記 | 向きの変え方。書かなければ `turret` の表の既定になる |

### 部品 `type = "fire_control"`

ユニットが知っている敵を、人の操作なしに発射装置と機関砲で攻撃する。働き方は「射撃管制」を参照。

<!-- fields: Component.fire_control -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `mount` | 取り付け位置 | なし | 取り付け位置 |
| `weapons` | 部品名の配列 | 必須 | 使う発射装置と機関砲 |
| `engages` | 分類の配列 | 必須 | 攻撃する目標の分類。重要なものから順に書く |
| `reaction` | 時間 | 必須 | 最初の探知から最初の発射までの時間 |
| `salvo` | 整数 | `1` | 結果が分かる前に 1 つの目標へ放つ数。1 以上 |
| `channels` | 整数 | `1` | 発射装置が同時に攻撃する目標の数。1 以上。機関砲は、これとは別に 1 門ごとに目標を選ぶ |
| `directors` | 部品名の配列 | `[]` | 目標を照らすレーダー。1 基が 1 つの目標を受け持ち、その間だけ電波を出す。書いた場合、発射装置は動くものが目標を向くまで放たない |
| `director_turret` | 表 | 下記 | `directors` の向きの変え方。書かなければ `turret` の表の既定になる |

```toml in=ship
[components.director]
type = "radar"
band = "X"
range = "30km"
azimuth = "4deg"
elevation = ["-4deg", "4deg"]
role = "fire"
period = "0.2s"
on = false

[components.launcher]
type = "launcher"
unit = "std:shrike"
count = 16
against = ["aircraft", "missile"]
interval = "4s"
range = ["2.5km", "20km"]
speed = "30m/s"
turret = { rate = "45deg/s", azimuth = ["-150deg", "150deg"], elevation = ["5deg", "80deg"] }

[components.gun_fore]
type = "gun"
range = "2km"
rate = 50
rounds = 1200
damage = 8
spread = "0.6deg"
burst = "1s"
turret = { rate = "100deg/s", azimuth = ["-120deg", "120deg"], elevation = ["-15deg", "80deg"] }

[components.defence]
type = "fire_control"
weapons = ["launcher", "gun_fore"]
engages = ["missile", "aircraft"]
reaction = "6s"
salvo = 2
directors = ["director"]
director_turret = { rate = "60deg/s", azimuth = ["-170deg", "170deg"], elevation = ["-10deg", "80deg"] }
```

### 部品 `type = "warhead"`

目標の近くか衝突で爆発する。ミサイル (`type = "missile"`) に付ける。1 つのミサイルで働く弾頭は、最初に書いた 1 つ。
起爆の条件は「信管と爆発」を参照。

- スイッチ: `detonate` (真になると爆発する)

<!-- fields: Component.warhead -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `damage` | 数 | 必須 | 爆発の中心の損傷。`radius` に向けて一定の割合で減る。0 以上 |
| `radius` | 長さ | 必須 | 損傷が 0 になる距離。0 より大きい |
| `fuse` | 長さ | 必須 | 爆発する、敵のユニットまでの距離。0 以上 |
| `against` | 分類の配列 | `[]` | `fuse` の距離で反応する敵の分類。空ならすべて。他の敵には、触れたときだけ反応する |
| `arming` | 時間 | `"1s"` | 発射から、爆発できるようになるまでの時間 |

```toml in=missile
[components.warhead]
type = "warhead"
damage = 300
radius = "30m"
fuse = "10m"
against = ["ship"]
arming = "2s"
```

## 兵器の論理 `logic`

論理は、部品の信号を受け取り、新しい信号を作る小さなブロックの集まり。
ブロックの名前が、そのブロックの出力の名前になる。
書く順番は結果に影響しない。
次のものは誤りになる: 無い信号を読む、型が合わない、信号が輪になってつながる、出力が他のブロックにもユニットにも使われない。

論理はどのユニットにも書けるが、`steer` はミサイルだけにある。
ミサイルを誘導するには、最後のブロックに `steer` という名前を付ける。
標準の `std:gannet` と `std:shrike` は、データリンク、シーカー、終末の飛び方を組み合わせた、より大きな例になる。

```mermaid
flowchart LR
    launch[launch.track] --> target[target: select]
    seeker[seeker.track] --> target
    launch --> cue[seeker.cue: select]
    launch --> distance[distance: range]
    distance --> near[near: compare]
    near --> on[seeker.on: latch]
    target --> course[course: guide]
    course --> steer[steer: skim]
```

```toml in=missile
[components.seeker]
type = "radar"
band = "X"
range = "3km"
azimuth = "35deg"
role = "seeker"
detects = ["ship"]
on = false

[logic]
# シーカーが捉えた目標、無ければ発射時の目標へ向かう。
target = { block = "select", first = ["seeker.track", "launch.track"] }
course = { block = "guide", input = "target", law = { pro_nav = 3.5 } }
steer = { block = "skim", input = "course", height = "6m" }
# 目標に近づくまで電波を出さず、一度入れたら入れたままにする。
distance = { block = "range", input = "launch.track" }
near = { block = "compare", input = "distance", below = "9km" }
"seeker.on" = { block = "latch", input = "near" }
# 発射時の目標の近くから探し始める。
"seeker.cue" = { block = "select", first = ["launch.track"] }
```

### 信号

信号には 4 つの型がある。
値の無い信号は「空」で、断りがなければ、空を受け取ったブロックは空を出す。

| 型 | 内容 |
| --- | --- |
| 目標 | 位置と速度、または方向だけ |
| 数 | SI 単位の数 (m, s, m/s, rad) |
| 真偽 | 真か偽 |
| 加速度 | 望む加速度 |

入力に使える信号:

<!-- signals -->
| 信号 | 型 | 内容 |
| --- | --- | --- |
| `self.time` | 数 | 現れてからの時間 |
| `self.altitude` | 数 | 海面からの高度 |
| `self.height` | 数 | 真下の地面か水面からの高さ |
| `self.speed` | 数 | 速さ |
| `launch.track` | 目標 | 発射時の目標を、最後に分かった針路と速さで動かし続けたもの。データリンクで新しい情報が届けば、それに置き換わる。目標を付けて発射されなければ空 |
| `<radar>.track` | 目標 | レーダーが追っている目標。直前に見えていなければ空 |
| `<radar>.jam` | 目標 | 最も強い妨害電波の方向 |
| `<warning>.threat` | 目標 | 最も危険なレーダーの方向 |
| `<datalink>.track` | 目標 | 割り当てられた目標を、このユニットが今知っているとおりに表したもの。知らなければ空 |

`<radar>` などは、その種類の部品に付けた名前に置き換える。
このほか、他のブロックの名前も入力に書ける。

ユニットに作用する出力:

<!-- switches -->
| 出力 | 型 | 作用 |
| --- | --- | --- |
| `steer` | 加速度 | ミサイルの操舵。空なら操舵しない |
| `<radar>.on` | 真偽 | レーダーを入れるか切る |
| `<radar>.cue` | 目標 | レーダーがこの近くで最初の反射を探す。向きを変えるアンテナは、こちらを向く |
| `<jammer>.on` | 真偽 | 妨害装置を入れるか切る |
| `<warhead>.detonate` | 真偽 | 真になると爆発する |

`.` を含む名前は、`"seeker.on" = ...` のように引用符で囲む。囲まなければ、TOML では表 `seeker` の中の `on` を意味する。

### ブロック

<!-- variants: Block -->
| `block` | 項目 | 出力 | 働き |
| --- | --- | --- | --- |
| `select` | `first`: 同じ型の信号の配列 | 入力と同じ型 | 値のある最初の入力。どれも空なら空 |
| `range` | `input`: 目標 | 数 | 目標までの距離。方向だけの目標には空を返す |
| `compare` | `input`: 数, `above`: 下限, `below`: 上限 | 真偽 | 数が限界の間にあるか。限界は片方だけでもよい。単位を付けるなら、入力と同じ種類の量にする。単位のない数は SI 単位とみなす。空には偽を返す |
| `present` | `input`: 任意の型 | 真偽 | 値があるか |
| `all` | `inputs`: 真偽の配列 | 真偽 | すべて真か。空は偽とみなす |
| `any` | `inputs`: 真偽の配列 | 真偽 | どれかが真か。空は偽とみなす |
| `not` | `input`: 真偽 | 真偽 | 逆。空には真を返す |
| `latch` | `input`: 真偽 | 真偽 | 入力が一度真になったら、真であり続ける |
| `when` | `condition`: 真偽, `then`: 信号, `otherwise`: 同じ型の信号 (省略可) | `then` と同じ型 | 条件で 2 つの信号を選ぶ。空の条件は偽とみなす。`otherwise` が無ければ、偽のとき空 |
| `hold` | `input`: 任意の型, `time`: 時間 | 入力と同じ型 | 入力が空になった後も、最後の値をしばらく保つ。目標は最後の針路と速さで動き続ける |
| `guide` | `input`: 目標, `law`: 誘導の方式 | 加速度 | 目標へ向かう加速度。目標が無ければ空 |
| `skim` | `input`: 加速度, `height`: 長さ | 加速度 | 上下の成分を、水面や地面からの高さを保つものに置き換え、前方の地面が高ければ先に上がる。空なら、その高さでまっすぐ飛ぶ |
| `clear` | `input`: 加速度, `height`: 長さ | 加速度 | 水面や地面からの高さがこれを下回りそうなときだけ、上向きの加速度を加える。空なら空 |

- `compare` の `self.time` には時間、`self.altitude`、`self.height`、`range` の出力には長さ、`self.speed` には速さを書く。`mach` は使えない。
- `hold` の `time` は 0 より大きい。`skim` と `clear` の `height` は 0 以上。
- `skim` は、`"2500m"` のような高いところを飛ぶのにも使える。降りる速さは、飛ぶ速さの 4 分の 1 まで。
- `clear` は、ミサイルが水平に戻れるように、降りる速さを抑える。急降下では経路が平らになり、目標を飛び越す。真上から目標に突入するなら、`guide` の出力をそのまま使う。

`law` に使える方式。値は 0 より大きい:

<!-- variants: Law -->
| 方式 | 意味 |
| --- | --- |
| `pro_nav` | 比例航法。動く目標の前方で出会う。値は航法定数で、大きいほど強く曲がる。目標を通り過ぎると曲がらない |
| `pursuit` | 目標そのものへ向かう。値は、向きのずれ 1 ラジアンあたりの曲がる速さ (ラジアン毎秒)。通り過ぎると引き返す |

`pro_nav` は、目標と違う向きに放たれたミサイルを目標の方へ向けない。そのようなミサイルは、シーカーが目標を捉えるまで `pursuit` で飛ばす。

信号を組み合わせる例。妨害を受けたら妨害電波の源へ向かい、見失ってもしばらくは最後の動きを追う。目標が見えるまでは低く飛び、見えたら水面だけを避けて突入する:

```toml in=missile
[components.seeker]
type = "radar"
band = "X"
range = "9km"
role = "seeker"

[logic]
last_seen = { block = "hold", input = "seeker.track", time = "4s" }
target = { block = "select", first = ["seeker.track", "seeker.jam", "last_seen", "launch.track"] }
course = { block = "guide", input = "target", law = { pro_nav = 4 } }
low = { block = "skim", input = "course", height = "15m" }
dive = { block = "clear", input = "course", height = "3m" }
seen = { block = "present", input = "seeker.track" }
late = { block = "compare", input = "self.time", above = "20s" }
ready = { block = "all", inputs = ["seen", "late"] }
attack = { block = "latch", input = "ready" }
steer = { block = "when", condition = "attack", then = "dive", otherwise = "low" }
```

## 戦闘の仕組み

### 探知と情報の共有

- 反射は、レーダーの `range` の 4 乗と `signature` に比例し、距離の 4 乗に反比例して弱まる。`range` は 1 m2 の目標に対する値で、16 m2 なら 2 倍、0.0625 m2 なら半分の距離で見える。
- レーダーは、水平線の向こうと、陸に隠れたものを見ない。水平線までの距離は双方の高さで決まるので、低く飛ぶほど見つかりにくい。
- 測った位置と速さには誤差がある。近いほど、ビームが狭いほど小さく、続けて見るほど正確になる。
- ユニットは、自分のレーダーで見つけたものと、データリンクで受け取ったものだけを知っている。測り直されない情報は、しばらくすると失われる。
- データリンクは、`search` と `fire` のレーダーの探知を、見るたびに送る。相手が同じ陣営で同じ `net` にいて、双方の `range` の短い方の距離の中にあり、水平線や陸に遮られていなければ届く。受け取ったものを、さらに他へ中継することはない。
- 網の名前は陣営ごとに分かれているので、敵と味方が同じ名前を使っても混ざらない。
- 警報装置は、自分を照らすレーダーを、その `range` の `reach` 倍の距離まで聞く。反射の小さいユニットは、見つかる前に気づく。

### 射撃管制

射撃管制は、そのユニットが知っている敵を、危険な順に攻撃する。

1. `engages` にある分類の敵を候補にする。ミッションの `attack` で指示された相手は、分類にかかわらず候補になり、`engages` の先頭の分類と同じ重さで数える。`hold_fire` なら、指示された相手だけが残る。
2. 早く到達するものほど危険とみなす。`engages` で先に書いた分類は、より危険に数える。
3. 初めて知ってから `reaction` がたち、情報が新しい敵だけを撃つ。
4. 発射装置は、`channels` の数まで目標を受け持つ。残りがあり、`against` に合い、ミサイルが届く頃にも `range` の中にいて、砲塔の限界の中にある目標を選ぶ。同じ陣営の他のユニットが攻撃している目標は選ばない。
5. 1 つの目標に `salvo` 発まで放ち、すべてが当たるか外れるまで待ってから、次を放つ。はるかに危険な敵が現れたら、そちらに移る。
6. `directors` を書いた場合は、動いているレーダーの数までしか目標を受け持てない。照らされた側の警報装置には `fire` の警告が出る。
7. 機関砲は 1 門ずつ、届く範囲で最も危険な目標を選び、向き終えてから連射する。

射撃管制のないユニットでは、機関砲は撃たない。
発射装置は、機体では操縦する人か自動操縦が、艦船では `attack` の指示を受けた自動操縦が使う。

### 自動操縦

人が操縦していないユニットは、ミッションの `orders` に従う。

機体は次のように動く。

- 地上にいれば、`route` か `attack` があるときだけ離陸する。
- `route` を、経路の速さと高度で飛び、地面を避ける。高度を書かなければ 1000 m で飛ぶ。経路が終われば最後の点の周りを、経路が無ければその場を回って待つ。
- `attack` の相手を自分で探しには行かない。経路の途中でレーダーかデータリンクによって知ると、攻撃に移る。このため、自分のレーダーか、同じ網にいる味方のレーダーの `detects` に、相手の分類が含まれていなければならない。
- 攻撃では海面近くまで降りて近づき、相手の分類に合う発射装置を、`range` の最も長い距離より十分に近づいてから使う。残りのミサイルは、指示された相手の数で分ける。
- 放った後は離れて結果を待ち、相手が残っていれば再び攻撃する。使える兵器がなくなり、経路が繰り返しでなければ、経路の最後の点へ向かう。
- 警報装置が `fire` か `seeker` の警告を出すと、低く降りて逃げ、チャフを撒き、妨害装置を入れる。`search` の警告には反応しない。発射の直前なら、`fire` の警告だけでは攻撃をやめない。警報装置が無ければ、回避もしない。
- 妨害装置は、警告があるときと、`switches` で入れたときだけ動く。

艦船は次のように動く。

- `route` を経路の速さで進み、浅瀬を避ける。経路が無ければ、開始時の針路と速さを保つ。
- `attack` の相手を知り、射程に入ると、射撃管制に属さない発射装置から放つ。射撃管制に属するものは、射撃管制が使う。

プレイヤーが操縦している間、機体は `orders` に従わない。

### 信管と爆発

ミサイルは、次のどれかで飛行を終える。

- 敵のユニットに触れる。
- `against` に合う敵のユニットから `fuse` の距離の中を通り、最も近づいた点に達する。
- 水面か地面に当たる。
- `lifetime` がたつ。
- 論理の `detonate` が真になる。

そのとき、発射から `arming` がたっていれば弾頭が爆発し、たっていなければ爆発せずに消える。
`fuse` と `detonate` は、`arming` がたつまで働かない。

信管は、味方、雲、陣営のないマップの建物には反応しない。
爆発は、敵味方と建物の区別なく、`radius` の中のすべてに損傷を与える。雲は損傷を受けない。

### 損傷

- 損傷は、爆発の中心から体の表面までの距離で決まる。中心で `damage`、`radius` で 0 になり、その間は一定の割合で減る。
- 損傷の合計が `health` に達すると、ユニットは破壊される。機体は墜落し、艦船は `sinks_in` の時間をかけて沈み、他は消える。
- `mount` のある部品は、爆発のたびに、取り付け位置で受けた損傷に応じた確率で壊れる。損傷が 60 以上なら必ず壊れ、30 なら半分の確率になる。`mounts` が複数ある発射装置は、その平均で決まる。
- 壊れた部品は直らない。レーダーは見えなくなり、発射装置と機関砲は撃てなくなる。`mount` のない部品と、機関砲の弾による損傷では、部品は壊れない。

## モデル `models/`

GLB ファイルと、その部分の意味。GLB は定義と同じ場所に置く。

<!-- fields: Model -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `file` | ファイル名 | 必須 | 定義の隣にある GLB ファイル |
| `mounts` | 名前付きの表 | 空 | 取り付け位置。一部の名前には決まった意味がある |
| `animations` | 名前付きの表 | 空 | 動く部分 |
| `flames` | 名前付きの表 | 空 | 噴射の炎 |
| `hidden` | 部分の名前の配列 | `[]` | 常に表示しない部分 |
| `hidden_from_cockpit` | 部分の名前の配列 | `[]` | 操縦席からの視界を遮るため、操縦席では表示しない部分 |

部分の名前は GLB のノードの名前。
モデルの大きさは定義では変えられないので、GLB を実際の寸法 (メートル) で作る。

`mounts` の 1 つ:

<!-- fields: Mount -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `at` | モデルの位置 | 必須 | 位置。搭載したユニットは、モデルの原点がここに来るように下がる |
| `direction` | モデルの方向 | `[0, 0, -1]` | 発射装置が放つ方向、機関砲の正面。`[0, 0, 0]` は誤りになる |
| `part` | 部分の名前 | なし | 取り付け位置を載せて動く部分。搭載したユニットと炎も一緒に動く |

決まった意味のある取り付け位置:

| 名前 | 意味 |
| --- | --- |
| `eye` | 操縦席の視点 |
| `nozzle` | エンジンの煙が出る位置。無ければ最初の炎の位置から出る |
| `funnel` で始まる名前 | 艦船の煙突。薄い排気が昇る |

`animations` の 1 つは、入力に比例して部分を蝶番の周りに回す。
蝶番の軸は GLB のノードの extras にある `hinge_axis` で、無ければ左右の軸。
1 つの部分に複数の動きを付けると、角度が足し合わされる。
砲塔などは、ユニットの部品の名前が、モデルの `animations` の `input` に書かれた名前と同じときだけ動く。`std:tank` の砲塔を動かす部品の名前は `gun`。

<!-- fields: Animation -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `parts` | 部分の名前の配列 | 必須 | 動かす部分 |
| `input` | 入力の名前 | 必須 | 動きを決める値 |
| `from` | 数 2 つ | `[0, 1]` | 2 つの角度に対応する入力の値 |
| `to` | 角度 2 つ | 必須 | 2 つの角度 |

使える入力:

| 入力 | 使えるユニット | 範囲 |
| --- | --- | --- |
| `elevator`, `aileron`, `rudder` | 固定翼機 | -1 から 1 |
| `flaps`, `gear`, `airbrake` | 固定翼機 | 0 (格納) から 1 (展開) |
| `power`, `reheat` | 固定翼機。`power` はミサイルにもある | 0 から 1 |
| `speed` | 艦船 | 0 から 1 |
| `helm` | 艦船 | -1 から 1 |
| `<部品>.azimuth`, `<部品>.elevation` | 部品のあるユニット | 部品の向き (ラジアン) |
| `<部品>.scan` | 部品のあるユニット | 回転するアンテナの回転数 |

`flames` の 1 つ:

<!-- fields: Flame -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `mount` | 取り付け位置 | 必須 | 炎が出る位置 |
| `input` | 入力の名前 | 必須 | 炎の大きさを決める値 |
| `length` | 長さ | 必須 | 最大の長さ |
| `radius` | 長さ | 必須 | 最大の半径 |

```toml file=my_mod/models/boat/model.toml
file = "boat.glb"
hidden_from_cockpit = ["crew"]

[mounts]
bridge = { at = [0.0, 6.0, 9.0] }
gun = { at = [0.0, 3.0, 2.5], direction = [0, 0, -1], part = "turret" }
exhaust = { at = [0.0, 1.0, 21.0], direction = [0, 0, 1] }

[animations]
rudder = { parts = ["rudder"], input = "helm", from = [-1, 1], to = ["-30deg", "30deg"] }
turret = { parts = ["turret"], input = "gun.azimuth", from = [-3.14159, 3.14159], to = ["-180deg", "180deg"] }

[flames]
exhaust = { mount = "exhaust", input = "speed", length = "0.8m", radius = "0.2m" }
```

## マップ `maps/`

<!-- fields: Map -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `name` | 文 | 必須 | 名前 |
| `description` | 文 | 空 | 説明 |
| `size` | 長さ | 必須 | すべての陸地を含む正方形の一辺。中心は `[0, 0]` で、外側には海が続く |
| `depth` | 長さ | `"45m"` | 陸から離れた海の深さ |
| `layers` | 名前付きの表 | 空 | 地形の層。書いた順に重なり、後の層は前の層の上に作用する |
| `ground` | 表 | 下記 | 地面と海の色 |
| `forests` | 名前付きの表 | 空 | 森 |
| `airfields` | 名前付きの表 | 空 | 飛行場。周りの地面をならし、進入路を空ける |
| `objects` | 名前付きの表 | 空 | 建物など、マップに属するユニット |
| `places` | 名前付きの位置 | 空 | 名前を付けた地点。このマップを使うミッションは、位置を書くところに名前を書ける |
| `environment` | 表 | 下記 | 光と天気 |

継承したマップに加えた層は最後に重なり、置き換えた層は元の順番に残る。

次の条件を満たさないマップは誤りになる。

- `size` と `depth` は 0 より大きい。陸地と飛行場は、すべて `size` の正方形の中にある。
- 飛行場どうしは、滑走路の周りの平らな土地の間が 700 m 以上離れ、高い方が低い方の進入路を塞がない。
- 各項目の値は、以下の表に書かれた範囲にある。

### 地形の層

`type = "island"` は、入り組んだ海岸と山のある島:

<!-- fields: Layer.island -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `at` | 位置 | 必須 | 中心 |
| `radius` | 長さ | 必須 | おおよその半径。0 より大きい |
| `peak` | 長さ | 必須 | 山のおおよその高さ。0 以上 |
| `seed` | 整数 | `0` | 島を動かさずに形を変える数 |
| `roughness` | 数 | `0.9` | 海岸の入り組み方。0 から 1 |

海岸は `roughness` に応じて `radius` の外にもはみ出すので、`size` の端から余裕を取る。

`type = "plateau"` は、周りになだらかにつながる平らな土地:

<!-- fields: Layer.plateau -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `at` | 位置 | 必須 | 中心 |
| `radius` | 長さ | 必須 | 平らな部分の半径。0 より大きい |
| `height` | 長さ | 必須 | 高さ |
| `blend` | 長さ | 必須 | 周りにつながるまでの距離。0 より大きい |

`type = "heightmap"` は、画像の明るさで高さを表す地形。画像の範囲では、前の層の地形を置き換える:

<!-- fields: Layer.heightmap -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `file` | ファイル名 | 必須 | 定義の隣にある、8 ビットか 16 ビットのグレースケールの PNG。上端が北で、縦横とも 4 画素以上 |
| `at` | 位置 | 必須 | 画像の中心 |
| `size` | 長さ 2 つ | 必須 | 東西と南北の大きさ。0 より大きい |
| `height` | 長さ 2 つ | 必須 | 黒と白が表す高さ。同じ高さにはできない |
| `blend` | 長さ | 短い辺の 1 割 | 画像の縁の内側で、周りの地形につなげる幅。0 より大きく、短い辺の半分以下 |

海の中に島を置く画像では、黒の高さをマップの `depth` に合わせると、縁が海底になめらかにつながる。

```toml in=map
[layers.scan]
type = "heightmap"
file = "island.png"
at = ["3km", "-2km"]
size = ["8km", "8km"]
height = ["-45m", "820m"]
blend = "500m"
```

### 色 `ground`

<!-- fields: Ground -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `beach` | 色 | `"#c4b68c"` | 砂浜 |
| `low` | 色 | `"#627a42"` | 低地 |
| `forest` | 色 | `"#3e5834"` | 森の地面 |
| `high` | 色 | `"#8e887e"` | 高地 |
| `cliff` | 色 | `"#766e64"` | 崖 |
| `tree_line` | 長さ | `"520m"` | 植物が無くなる高さ |
| `sea_deep` | 色 | `"#1c527a"` | 海の暗い色 |
| `sea_bright` | 色 | `"#2c6c92"` | 海の明るい色 |
| `sea_shallow` | 色 | `"#5aa3a2"` | 岸の近くで、底が透けて見える浅い海の色 |

### 森 `forests`

<!-- fields: Forest -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `at` | 位置 | 必須 | 中心 |
| `radius` | 長さ | 必須 | 半径。0 より大きい |
| `density` | 数 | 必須 | 1 平方キロメートルあたりの木の数。0 から 3000 |

### 飛行場 `airfields`

<!-- fields: Airfield -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `name` | 文 | 必須 | 名前 |
| `at` | 位置 | 必須 | 滑走路の中央 |
| `heading` | 角度 | 必須 | 離陸する方位 |
| `length` | 長さ | `"2600m"` | 滑走路の長さ。400 m 以上 |
| `width` | 長さ | `"48m"` | 滑走路の幅。15 m から 120 m |
| `elevation` | 長さ | 必須 | 海面からの高さ。0 より大きい |

### 建物 `objects`

マップの建物は陣営に属さず、ミッションから名前で参照することはできない。破壊の目標や守る対象にする建物は、ミッションの `units` に置く。

<!-- fields: Object -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `unit` | ユニットの ID | 必須 | 置くユニット |
| `at` | 位置 | 必須 | 位置。`airfield` があれば、滑走路の中央から `[右, 離陸の方向]` に測る |
| `heading` | 角度 | `"0deg"` | 方位。`airfield` があれば、滑走路の方位から測る |
| `airfield` | 飛行場の名前 | なし | 位置の基準にする飛行場 |

### 光と天気 `environment`

<!-- fields: Environment -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `sun_heading` | 角度 | `"228deg"` | 太陽の方位 |
| `sun_elevation` | 角度 | `"46deg"` | 太陽の高さ。`"-90deg"` から `"90deg"`。負なら地平線の下で、空のわずかな明かりだけになる |
| `sun_color` | 色 | `"#fff9ee"` | 日光の色 |
| `visibility` | 長さ | `"42km"` | 霞ですべてが見えなくなる距離。100 m から 100 km。レーダーには影響しない |
| `haze` | 色 | `"#b3c9de"` | 遠くのものと、水平線近くの空の色 |
| `sky` | 色 | `"#265492"` | 真上の空の色 |
| `clouds` | 数 | `0.12` | 雲が空を覆う割合。0 から 1 |
| `cloud_base` | 長さ | `"1300m"` | 雲の下端の高度。0 より大きい |
| `cloud_top` | 長さ | `"2600m"` | 雲の上端の高度。`cloud_base` より高い |

```toml file=my_mod/maps/two_islands.toml
name = { ja = "二つの島", en = "Two islands" }
size = "40km"

[layers.home]
type = "island"
at = ["-8km", 0]
radius = "4.5km"
peak = "240m"
seed = 3

[layers.far]
type = "island"
at = ["10km", "4km"]
radius = "4km"
peak = "600m"

[layers.terrace]
type = "plateau"
at = ["10km", "4km"]
radius = "300m"
height = "150m"
blend = "500m"

[ground]
beach = "#d8cda4"

[forests.far]
at = ["10km", "4km"]
radius = "2km"
density = 300

[airfields.home]
name = { ja = "西飛行場", en = "West airfield" }
at = ["-8km", 0]
heading = "10deg"
elevation = "12m"

[objects.bunker]
unit = "my_mod:bunker"
airfield = "home"
at = [180, -300]
heading = "90deg"

[places]
strait = [0, "2km"]
north_sea = [0, "24km"]

[environment]
clouds = 0.5
visibility = "30km"
```

## ミッション `missions/`

<!-- fields: Mission -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `name` | 文 | 必須 | 名前 |
| `briefing` | 文 | 空 | 説明 |
| `order` | 整数 | `0` | 一覧での順番。小さいものが先で、同じなら名前の順 |
| `map` | マップの ID | 必須 | マップ |
| `environment` | 表 | 空 | マップの `environment` のうち、置き換える項目。項目と範囲はマップと同じ |
| `player` | ユニットの名前 | 必須 | プレイヤーが操縦するユニット。最初から存在する固定翼機に限る |
| `player_must_survive` | 真偽 | `true` | プレイヤーのユニットが破壊されると、ミッションは失敗する |
| `sides` | 名前付きの表 | 必須 | 陣営 |
| `units` | 名前付きの表 | 必須 | ユニット |
| `routes` | 名前付きの表 | 空 | 経路 |
| `zones` | 名前付きの表 | 空 | 区域 |
| `objectives` | 名前付きの表 | 空 | 目標 |
| `triggers` | 名前付きの表 | 空 | 出来事への反応 |

ミッションの中では、`units`、`routes` などに付けた名前で互いを参照する。
`start`、`routes`、`zones`、`mark` の位置には、マップの `places` にある名前も書ける。

### 陣営 `sides`

<!-- fields: Side -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `name` | 文 | 必須 | 名前 |
| `color` | 色 | 必須 | 表示の色 |
| `enemies` | 陣営の名前の配列 | `[]` | 敵対する陣営。片方に書けば、互いに敵になる。自分自身は書けない |

### ユニット `units`

<!-- fields: Placement -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `unit` | ユニットの ID | 必須 | 置くユニット |
| `side` | 陣営の名前 | 必須 | 陣営 |
| `name` | 文 | なし | ユニットの名前の代わりに表示する名前 |
| `start` | 表 | 必須 | 開始位置 |
| `orders` | 表 | 空 | 人が操縦していないときにすること。「自動操縦」を参照 |
| `loads` | 発射装置の名前と整数の表 | 空 | 発射装置の搭載数。ユニットの定義の `count` より増やすことはできない。書かなければ `count` のまま |
| `waits` | 真偽 | `false` | きっかけの `spawn` で現れるまで存在しない。`spawn` するきっかけが無ければ誤りになる |

`start` は次のどちらか:

- `{ runway = "home" }`: 飛行場の滑走路で、離陸の準備ができた状態。固定翼機だけが使える。1 本の滑走路から始められるのは 1 機だけ。`waits` の機体は同じ滑走路でもよいが、前の機体が離陸した後 (`airborne`) に `spawn` する。
- 次の項目の表:

<!-- fields: StartPoint -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `at` | 位置 | 必須 | 位置。マップの端から 200 km 以内 |
| `heading` | 角度 | `"0deg"` | 方位 |
| `altitude` | 長さ | `"0m"` | 航空機の、海面からの高度。0 以上 |
| `speed` | 速さ | `"0m/s"` | 速さ。固定翼機は空中から始まるので 60 m/s 以上 |

艦船は水面に、`type = "fixed"` のユニットは地面に置かれ、`altitude` は使われない。
艦船は全長にわたって `draft` に 3 m を加えた深さのある海に、`type = "fixed"` のユニットは陸に置く。

`orders` は、きっかけの `order` で後から丸ごと置き換えられる:

<!-- fields: Orders -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `route` | 経路の名前 | なし | たどる経路 |
| `attack` | ユニットの名前の配列 | `[]` | 探知したら、使えるすべての兵器で攻撃する相手。同じ陣営のユニットは書けない |
| `hold_fire` | 真偽 | `false` | 射撃管制は `attack` の相手以外を撃たない |
| `switches` | 部品名と真偽の表 | 空 | 指示を受けた時点で、部品を入れるか切る。切った発射装置や機関砲は使われない。論理の `on` と、射撃管制の `directors` は、これより優先する |

### 経路 `routes`

<!-- fields: Route -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `points` | 位置の配列 | 必須 | 順に通る点。1 つ以上 |
| `repeat` | 真偽 | `false` | 最後の点の後、最初の点に戻る。戻らなければ、機体は最後の点の周りを回り、艦船は止まる |
| `speed` | 速さ | 必須 | 速さ。0 より大きい |
| `altitude` | 長さ | なし | 航空機の、海面からの高度。0 より大きい。無ければ 1000 m |

### 区域 `zones`

<!-- fields: Zone -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `at` | 位置 | 必須 | 中心 |
| `radius` | 長さ | 必須 | 半径。0 より大きい |
| `altitude` | 長さ 2 つ | なし | 海面からの高度の下限と上限。無ければすべての高度 |

### 目標 `objectives`

必須の目標がすべて達成されるとミッションは成功し、1 つでも失敗すると失敗になる。
必須の目標が無いミッションは、動作の `end` か、プレイヤーの損失でだけ終わる。
必須の目標には、それを `complete` するきっかけが要る。`{ end = { success = true } }` で成功するミッションでは、無くてもよい。
達成か失敗が決まった目標と、ミッションの成否は、後から変わらない。

<!-- fields: Objective -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `text` | 文 | 必須 | プレイヤーに見せる文 |
| `required` | 真偽 | `true` | 成功に必要か |
| `hidden` | 真偽 | `false` | きっかけの `reveal`、`complete`、`fail` があるまで見せない |
| `mark` | 目印 | なし | プレイヤーに示す場所 |

`mark` は次のどちらか:

<!-- variants: Mark -->
| 形 | 意味 |
| --- | --- |
| `{ zone = "strait" }` | 区域 |
| `{ at = [0, 0] }` | 位置 |

### きっかけ `triggers`

条件が真になると、動作を順に行う。

<!-- fields: Trigger -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `when` | 条件 | 必須 | 待つ条件 |
| `delay` | 時間 | `"0s"` | 条件が真になってから動作までの時間 |
| `repeat` | 真偽 | `false` | 条件がいったん偽になってから再び真になるたびに行う。無ければ一度だけ |
| `do` | 動作の配列 | 必須 | 行う動作 |

条件:

<!-- variants: Condition -->
| 形 | 真になるとき |
| --- | --- |
| `"start"` | 常に真。開始時に動作を行う |
| `{ all = ["start", { time = "30s" }] }` | 中の条件がすべて真 |
| `{ any = [{ airborne = "viper" }, { time = "30s" }] }` | 中の条件のどれかが真 |
| `{ not = { airborne = "viper" } }` | 中の条件が偽 |
| `{ time = "30s" }` | 開始からその時間がたった |
| `{ destroyed = ["ship"] }` | 書いたユニットがすべて破壊された |
| `{ side_destroyed = "red" }` | それまでに現れた、陣営のユニットがすべて破壊された。ミサイルとおとりは数えない |
| `{ inside = { unit = "viper", zone = "strait" } }` | ユニットが区域の中にいる |
| `{ detected = { unit = "viper", by = "red" } }` | 陣営 `by` がユニットを一度でも探知した |
| `{ launched = { by = "viper", class = "missile" } }` | ユニットがその分類のものを一度でも放った |
| `{ spent = { unit = "viper", launcher = "gannet" } }` | ユニットの発射装置が空になり、放ったものもすべて消えた |
| `{ airborne = "viper" }` | 地上にいた航空機が飛んでいる |
| `{ landed = { unit = "viper", airfield = "home" } }` | 一度飛んだ航空機が、滑走路の上で止まっている |
| `{ done = "begin" }` | 別のきっかけが動作を行った |
| `{ complete = "sink" }` | 目標が達成された |

`side_destroyed` は、最初の部隊が全滅し、次の部隊がまだ `waits` で待っているときにも真になる。次の部隊を出すきっかけの `done` と `all` で組み合わせると、すべての部隊を待てる。
`airborne` と `landed` は、固定翼機だけに使える。

動作:

<!-- variants: Action -->
| 形 | 働き |
| --- | --- |
| `{ message = { text = "...", from = "..." } }` | プレイヤーに無線の文を見せる。`from` は省略できる |
| `{ spawn = ["reserve"] }` | `waits = true` のユニットを出現させる |
| `{ reveal = "land" }` | 隠れた目標を見せる |
| `{ complete = "sink" }` | 目標を達成にする |
| `{ fail = "sink" }` | 目標を失敗にする |
| `{ order = { unit = "ship", orders = { route = "home" } } }` | ユニットへの指示を置き換える。まだ現れていないユニットは、現れたときに従う |
| `{ end = { success = false } }` | 目標にかかわらず、ミッションを成功か失敗で終える |

```toml file=my_mod/missions/patrol.toml
name = { ja = "海峡の哨戒", en = "Strait patrol" }
briefing = { ja = "海峡を通る敵艦を沈める。", en = "Sink the hostile ship in the strait." }
order = 210
map = "my_mod:two_islands"
player = "viper"

[environment]
sun_elevation = "15deg"

[sides]
blue = { name = { ja = "青軍", en = "Blue" }, color = "#4f9dff", enemies = ["red"] }
red = { name = { ja = "赤軍", en = "Red" }, color = "#ff5a4f" }

[units.viper]
unit = "my_mod:interceptor"
side = "blue"
start = { runway = "home" }
loads = { chaff = 20 }
orders = { route = "sortie", attack = ["ship"] }

[units.ship]
unit = "std:destroyer"
side = "red"
start = { at = "north_sea", heading = "180deg", speed = "10kt" }
orders = { route = "south" }

[units.reserve]
unit = "std:destroyer"
side = "red"
name = { ja = "増援", en = "Reserve" }
start = { at = ["6km", "30km"], heading = "180deg" }
waits = true

[routes.sortie]
points = ["strait", "north_sea", "strait"]
speed = "230m/s"
altitude = "200m"

[routes.south]
points = [[0, "14km"], "north_sea"]
repeat = true
speed = "14kt"

[zones.strait]
at = "strait"
radius = "4km"
altitude = ["0m", "500m"]

[objectives.sink]
text = { ja = "敵艦を沈める", en = "Sink the hostile ship" }
mark = { at = "north_sea" }

[objectives.unseen]
text = { ja = "探知されずに近づく", en = "Approach without being detected" }
required = false

[triggers.begin]
when = "start"
do = [{ message = { text = { ja = "離陸を許可する。", en = "Cleared for takeoff." } } }]

[triggers.seen]
when = { all = [{ detected = { unit = "viper", by = "red" } }, { not = { complete = "sink" } }] }
do = [{ fail = "unseen" }, { order = { unit = "ship", orders = { attack = ["viper"] } } }]

[triggers.passing]
when = { inside = { unit = "viper", zone = "strait" } }
do = [{ message = { text = { ja = "海峡を通過。低く飛べ。", en = "Passing the strait. Stay low." } } }]

[triggers.reinforce]
when = { any = [{ launched = { by = "viper", class = "missile" } }, { time = "5min" }] }
delay = "20s"
do = [{ spawn = ["reserve"] }]

[triggers.sunk]
when = { destroyed = ["ship"] }
do = [{ complete = "sink" }]

# ミサイルを使い切っても敵艦が残っていれば失敗になる。
[triggers.missed]
when = { all = [{ spent = { unit = "viper", launcher = "gannet" } }, { not = { destroyed = ["ship"] } }] }
delay = "5s"
do = [{ fail = "sink" }]
```

## Mod を確かめる

`kazakiri-check` は、`packs/` のすべてのパックを読み込み、見つかった誤りをまとめて報告する。

```bash
cargo run -p kazakiri-check
cargo run -p kazakiri-check -- path/to/packs
```

調べることは次のとおり。

- ファイルの置き場所、項目の名前、値の型と単位と範囲、必須の項目
- 他の定義、モデルの取り付け位置、部品、陣営、区域などへの参照
- モデルと画像のファイルがあるか、モデルの定義に書いた部分の名前が GLB にあるか
- ユニットを計算に使える形にできるか (性能の目標、論理の信号)
- マップの値が範囲の中にあり、地形を作れるか
- ミッションが成り立つか。ユニットの開始位置が、海か陸か、滑走路の上か、マップの近くか、また、どの必須の目標も達成でき、待っているユニットがすべて現れるか
- ミッションを始められるか

誤りは、ファイルと行、項目、理由、近い名前か使える名前の順に書かれる。

```text
packs/my_mod/units/gannet_long.toml:5: motion.lifetme: unknown name "lifetme"; did you mean "lifetime"?
packs/my_mod/units/interceptor.toml:5: components.gannet.unit: there is no unit "my_mod:ganet_long"; did you mean "my_mod:gannet_long"?
packs/my_mod/units/interceptor.toml:6: components.gannet.range: the second value must be above the first, found "60km" and "5km"
```

継承元や変更のファイルに書かれた値の誤りは、値が書かれているファイルと、その値を使う定義の両方が示される。
誤りのある定義を使う側には、それだけを理由とする誤りは示されない。

```text
packs/my_mod/units/patch_gannet.toml:2: health: expected a number, found the text "much" (in unit "std:gannet" of packs/std/units/gannet.toml)
```

誤りがなければ、読み込んだ数を表示して終了コード 0 で終わる。誤りがあれば 0 以外で終わる。
ゲームも起動時に同じ検査を行い、誤りがあれば起動せずに表示する。ただし、ミッションを始める検査は選んだミッションについてだけ行い、開始位置が海か陸かは `kazakiri-check` だけが調べる。

エディター用の `schemas/` は、プログラムの型から作られる。型を変えたら次のコマンドで作り直す。

```bash
cargo run -p kazakiri-check -- --schemas schemas
```
