# パックの書き方

ゲームの内容 (機体、艦船、兵器、建物、モデル、マップ、ミッション) は、すべて `packs/` の中のパックに書かれている。
標準の内容 `packs/std` もパックの 1 つで、Mod は標準パックと同じことができる。
書き方の見本として `packs/example` が付属する。

この文書の TOML の例はすべて、テストが読み込んで検査している。

## はじめての Mod

長く飛ぶ対艦ミサイルと、それを積んだ機体を作り、訓練のミッションで使う。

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
lifetime = "400s"
```

3. `packs/my_mod/units/interceptor.toml` を作る。標準の機体の発射装置 `gannet` が放つものを、新しいミサイルに変える。

```toml file=my_mod/units/interceptor.toml
extends = "std:interceptor"
name = { ja = "長距離型迎撃機", en = "Long range interceptor" }

[components.gannet]
unit = "my_mod:gannet_long"
count = 2
```

4. `packs/my_mod/missions/long_shot.toml` を作る。訓練のミッションを引き継ぎ、プレイヤーの機体を変える。

```toml file=my_mod/missions/long_shot.toml
extends = "std:training"
name = { ja = "長距離型の訓練", en = "Long range training" }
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
- パック、定義、項目の名前には、英小文字、数字、`_`、`-` だけを使う。
- 他のパックの定義を参照、継承、変更するには、`pack.toml` の `requires` にそのパックを書く。
- `.` で始まるファイルとフォルダーは読み込まれない。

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

- 地図上の位置は `[東, 北]` で、マップの中央が `[0, 0]`。単位のない数はメートルで、`["9km", -400]` のように単位も付けられる。
- 方位は北から時計回りの角度。
- モデルの位置と方向は `[右, 上, 後ろ]` のメートルで、単位を付けない。機首の方向は `[0, 0, -1]`。
- プレイヤーに見せる文は、1 つの文字列か、`{ ja = "海", en = "Sea" }` のような言語ごとの表。表示する言語が無ければ英語、それも無ければ書かれている文が使われる。
- 色は `"#rrggbb"`。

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
| `health` | 数 | `1` | 破壊されるまでに耐える損傷 |
| `signature` | 表 | 必須 | レーダー反射断面積 |
| `motion` | 表 | 必須 | 動き方。`type` で選ぶ |
| `components` | 名前付きの表 | 空 | 部品。`type` で選ぶ。名前は信号名やミッションの指示で使う |
| `logic` | 名前付きの表 | 空 | 論理ブロック。`block` で選ぶ。名前は出力する信号の名前になる |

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

`signature` は 3 方向から見たレーダー反射断面積:

<!-- fields: Signature -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `front` | 面積 | 必須 | 正面 |
| `side` | 面積 | 必須 | 側面 |
| `rear` | 面積 | 必須 | 後方 |

### 動き方 `type = "aircraft"`

固定翼機。飛行の係数は、`performance` に書いた性能を満たすように計算で求められる。
満たせない性能 (推力に対して速すぎるなど) は、読み込み時の誤りになる。

<!-- fields: Motion.aircraft -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `center` | モデルの位置 | 必須 | 重心 |
| `length` | 長さ | 必須 | 全長 |
| `mass` | 表 | 必須 | 質量 |
| `wing` | 表 | 必須 | 主翼 |
| `engine` | 表 | 必須 | エンジン全体 |
| `performance` | 表 | 必須 | 性能の目標 |
| `legs` | 表の配列 | 必須 | 脚。3 本以上が要り、重心は前後の脚の間にある |
| `hull` | モデルの位置の配列 | 必須 | 機体の最も外側の点。地面に触れると擦れるか壊れる |
| `overrides` | 表 | 空 | 計算で求める代わりに直接与える係数 |

`mass`:

<!-- fields: MassLimits -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `empty` | 質量 | 必須 | 搭載品を含み燃料を除く質量 |
| `fuel` | 質量 | 必須 | 満載の燃料 |

`wing`:

<!-- fields: Wing -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `area` | 面積 | 必須 | 翼面積 |
| `span` | 長さ | 必須 | 翼幅 |
| `stall` | 角度 | 必須 | 揚力が最大になる迎角 |

`engine`:

<!-- fields: Engine -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `dry` | 力 | 必須 | 海面で静止しているときの、再燃焼なしの推力 |
| `reheat` | 力 | 必須 | 再燃焼ありの推力。`dry` 以上 |
| `dry_flow` | 流量 | 必須 | 再燃焼なしの燃料流量 |
| `reheat_flow` | 流量 | 必須 | 再燃焼ありの燃料流量 |
| `spool` | 時間 | 必須 | 推力がレバーに追いつく時間 |

`performance` は、断りがなければ燃料が半分のときの値:

<!-- fields: Performance -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `dry_speed` | 飛行速度 | 必須 | 海面近くの再燃焼なしの水平速度 |
| `sea_speed` | 飛行速度 | 必須 | 海面近くの再燃焼ありの水平速度 |
| `high_speed` | 飛行速度 | 必須 | 高度 `altitude` の再燃焼ありの水平速度 |
| `altitude` | 長さ | 必須 | `high_speed` の高度 |
| `landing_speed` | 飛行速度 | 必須 | 燃料が 4 分の 1 でフラップを下ろしたときの進入速度。失速速度の 1.2 倍 |
| `roll_rate` | 角速度 | 必須 | 最大荷重を出せる最も低い速度での横転の速さ |
| `max_load` | 数 | 必須 | 最大の荷重倍数 (g) |
| `min_load` | 数 | 必須 | 最小の荷重倍数 (g)。0 以下 |

`legs` の 1 本:

<!-- fields: Leg -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `at` | モデルの位置 | 必須 | 地上で静止しているときのタイヤの最下点 |
| `steers` | 真偽 | `false` | 地上で操向する |
| `brakes` | 真偽 | `false` | ブレーキがある |

`overrides`:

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

<!-- fields: Motion.ship -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `length` | 長さ | 必須 | 全長 |
| `beam` | 長さ | 必須 | 幅 |
| `draft` | 長さ | 必須 | 喫水 |
| `center` | モデルの位置 | 必須 | 旋回の中心 |
| `max_speed` | 速さ | 必須 | 最大の速さ |
| `response` | 時間 | 必須 | 停止から最大の速さの大半に達する時間 |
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

ミサイル。向かう先は信号 `steer` で決まり、`steer` が空なら操舵しない。

<!-- fields: Motion.missile -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `center` | モデルの位置 | `[0, 0, 0]` | モデルが回る中心 |
| `stages` | 表の配列 | 必須 | 推進の段。発射から順に燃える |
| `drag` | 数 | 必須 | 抗力面積を質量で割った値 (m2/kg) |
| `max_load` | 数 | 必須 | 横方向の最大の荷重倍数 (g) |
| `stall_speed` | 速さ | `"80m/s"` | これより遅いと舵が効かない |
| `lifetime` | 時間 | 必須 | 自爆するまでの飛行時間 |

`stages` の 1 段:

<!-- fields: Stage -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `acceleration` | 加速度 | 必須 | 推力による加速度 |
| `time` | 時間 | 必須 | 燃える時間 |
| `speed` | 飛行速度 | なし | 推力を絞って保つ速さ。無ければ燃え切るまで全力 |

```toml in=missile
[motion]
type = "missile"
stages = [
    { acceleration = "6g", time = "3s" },
    { acceleration = "3g", time = "200s", speed = "280m/s" },
]
drag = 0.0006
max_load = 12
lifetime = "240s"
```

### 動き方 `type = "cloud"`

チャフのように空中に浮かび、広がって消えるもの。

<!-- fields: Motion.cloud -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `sink` | 速さ | 必須 | 沈む速さ |
| `bloom` | 時間 | 必須 | 広がって `signature` の大きさになるまでの時間 |
| `lifetime` | 時間 | 必須 | 消えるまでの時間 |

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

- `mount` は、部品を取り付けるモデルの取り付け位置 (`mounts` の名前)。取り付け位置のある部品は、近くへの命中で壊れることがある。
- 各部品は、自分の名前を付けた信号を出す。名前が `seeker` のレーダーなら `seeker.track`。
- スイッチのある部品は、ミッションの `switches` と、同じ名前の信号 (`seeker.on` など) で操作できる。

### 部品 `type = "radar"`

電波の反射で目標を見つける。

- 信号: `track` (最も強く映る目標)、`jam` (最も強い妨害電波の方向)
- スイッチ: `on`

<!-- fields: Component.radar -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `mount` | 取り付け位置 | なし | 取り付け位置 |
| `band` | 名前 | 必須 | 周波数帯の名前。同じ名前の妨害装置と警報装置が作用する |
| `range` | 長さ | 必須 | 1 m2 の目標を見つけられる距離 |
| `azimuth` | 角度 | `"180deg"` | 見える範囲の左右の片側の幅 |
| `elevation` | 角度 2 つ | `["-90deg", "90deg"]` | 見える範囲の下端と上端 |
| `period` | 時間 | `"0.5s"` | 同じ目標を見る間隔 |
| `detects` | 分類の配列 | `[]` | 探す目標の分類。空ならすべて |
| `minimum_speed` | 速さ | なし | 近づくか遠ざかる速さがこれより小さい反射を、地面の反射として捨てる |
| `role` | 役割 | `"search"` | 警報装置に知らせる脅威の度合い |
| `on` | 真偽 | `true` | 最初から動いている |

`role` に使える役割:

<!-- variants: RadarRole -->
| 役割 | 意味 |
| --- | --- |
| `search` | 捜索 |
| `fire` | 射撃管制 |
| `seeker` | ミサイルの誘導 |

```toml in=ship
[components.air_radar]
type = "radar"
band = "s"
range = "60km"
elevation = ["-5deg", "70deg"]
period = "2s"
detects = ["aircraft", "missile"]
minimum_speed = "30m/s"
```

### 部品 `type = "jammer"`

妨害電波で目標を隠す。

- スイッチ: `on`

<!-- fields: Component.jammer -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `mount` | 取り付け位置 | なし | 取り付け位置 |
| `band` | 名前 | 必須 | 妨害する周波数帯 |
| `range` | 長さ | 必須 | こちらを見るレーダーの中で、妨害電波がレーダー自身の雑音と同じ強さになる距離 |
| `azimuth` | 角度 | `"180deg"` | 妨害できる範囲の左右の片側の幅 |
| `on` | 真偽 | `false` | 最初から動いている |

```toml in=aircraft
[components.jammer]
type = "jammer"
band = "x"
range = "40km"
azimuth = "60deg"
```

### 部品 `type = "warning"`

自分を照らすレーダーを知らせる。

- 信号: `threat` (最も危険なレーダーの方向)

<!-- fields: Component.warning -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `mount` | 取り付け位置 | なし | 取り付け位置 |
| `bands` | 名前の配列 | 必須 | 聞こえる周波数帯 |
| `reach` | 数 | `3` | レーダーが聞こえる距離。そのレーダーの `range` の何倍かで表す |

```toml in=aircraft
[components.warning]
type = "warning"
bands = ["s", "x"]
reach = 2.5
```

### 部品 `type = "datalink"`

同じ網にいるユニットの探知を共有する。

- 信号: `track` (割り当てられた目標)

<!-- fields: Component.datalink -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `mount` | 取り付け位置 | なし | 取り付け位置 |
| `net` | 名前 | 必須 | 網の名前 |
| `range` | 長さ | 必須 | 届く距離 |
| `delay` | 時間 | `"0s"` | 届くまでの遅れ |

```toml in=ship
[components.link]
type = "datalink"
net = "fleet"
range = "80km"
delay = "0.5s"
```

### 部品 `type = "launcher"`

別のユニットを放つ。ミサイル、チャフのほか、どのユニットでもよい。

<!-- fields: Component.launcher -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `unit` | ユニットの ID | 必須 | 放つもの |
| `count` | 整数 | 必須 | 搭載数。ミッションの `loads` で変えられる |
| `mounts` | 取り付け位置の配列 | `[]` | 順に使う取り付け位置 |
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

### 部品 `type = "gun"`

近距離の連射。射撃管制から使われる。

<!-- fields: Component.gun -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `mount` | 取り付け位置 | なし | 取り付け位置 |
| `range` | 長さ | 必須 | 射程 |
| `rate` | 数 | 必須 | 1 秒間の発射数 |
| `rounds` | 整数 | 必須 | 弾数 |
| `damage` | 数 | 必須 | 1 発の損傷 |
| `spread` | 角度 | 必須 | 弾の散らばりの標準偏差 |
| `azimuth` | 角度 | `"180deg"` | 取り付け位置の向きから左右に撃てる片側の幅 |

### 部品 `type = "fire_control"`

陣営が探知した敵を、人の操作なしに攻撃する。

<!-- fields: Component.fire_control -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `mount` | 取り付け位置 | なし | 取り付け位置 |
| `weapons` | 部品名の配列 | 必須 | 使う発射装置と機関砲 |
| `engages` | 分類の配列 | 必須 | 攻撃する目標の分類。重要なものから順に書く |
| `reaction` | 時間 | 必須 | 最初の探知から最初の発射までの時間 |
| `salvo` | 整数 | `1` | 結果が分かる前に 1 つの目標へ放つ数 |
| `channels` | 整数 | `1` | 同時に攻撃する目標の数 |

```toml in=ship
[components.gun_fore]
type = "gun"
range = "2km"
rate = 50
rounds = 1200
damage = 8
spread = "0.4deg"
azimuth = "120deg"

[components.defence]
type = "fire_control"
weapons = ["gun_fore"]
engages = ["missile", "aircraft"]
reaction = "6s"
```

### 部品 `type = "warhead"`

目標の近くか衝突で爆発する。

- スイッチ: `detonate`

<!-- fields: Component.warhead -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `damage` | 数 | 必須 | 爆発の中心の損傷 |
| `radius` | 長さ | 必須 | 損傷が 0 になる距離 |
| `fuse` | 長さ | 必須 | 爆発する、敵のユニットまでの距離 |
| `arming` | 時間 | `"1s"` | 発射から、爆発できるようになるまでの時間 |

```toml in=missile
[components.warhead]
type = "warhead"
damage = 300
radius = "30m"
fuse = "10m"
arming = "2s"
```

## 兵器の論理 `logic`

論理は、部品の信号を受け取り、新しい信号を作る小さなブロックの集まり。
ブロックの名前が、そのブロックの出力の名前になる。
書く順番は結果に影響しないが、信号が輪になってつながると誤りになる。

```mermaid
flowchart LR
    launch[launch.track] --> target[target: select]
    seeker[seeker.track] --> target
    launch --> distance[distance: range]
    distance --> on[seeker.on: compare]
    target --> course[course: guide]
    course --> steer[steer: skim]
```

```toml in=missile
[components.seeker]
type = "radar"
band = "x"
range = "9km"
azimuth = "35deg"
role = "seeker"
on = false

[logic]
# シーカーが捉えた目標、無ければ発射時に教わった目標へ向かう。
target = { block = "select", first = ["seeker.track", "launch.track"] }
course = { block = "guide", input = "target", law = { pro_nav = 3.5 } }
steer = { block = "skim", input = "course", height = "6m" }
# 目標に近づくまで電波を出さない。
distance = { block = "range", input = "launch.track" }
"seeker.on" = { block = "compare", input = "distance", below = "9km" }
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

| 信号 | 型 | 内容 |
| --- | --- | --- |
| `self.time` | 数 | 現れてからの時間 |
| `self.altitude` | 数 | 海面からの高度 |
| `self.speed` | 数 | 速さ |
| `launch.track` | 目標 | 発射時の目標。最後に分かった針路と速さで動かし続けたもの。発射されたユニットだけにある |
| `<レーダー>.track` | 目標 | 最も強く映る目標 |
| `<レーダー>.jam` | 目標 | 最も強い妨害電波の方向 |
| `<警報装置>.threat` | 目標 | 最も危険なレーダーの方向 |
| `<データリンク>.track` | 目標 | 割り当てられた目標 |
| `<ブロックの名前>` | ブロックによる | 他のブロックの出力 |

ユニットに作用する出力:

| 出力 | 型 | 作用 |
| --- | --- | --- |
| `steer` | 加速度 | ミサイルの操舵 |
| `<部品>.<スイッチ>` | 真偽 | 部品の操作。`seeker.on`、`warhead.detonate` など |

`.` を含む名前は、TOML では引用符で囲む。

### ブロック

<!-- variants: Block -->
| `block` | 項目 | 出力 | 働き |
| --- | --- | --- | --- |
| `select` | `first`: 信号の配列 | 入力と同じ型 | 値のある最初の入力 |
| `range` | `input`: 目標 | 数 | 目標までの距離 |
| `compare` | `input`: 数, `above`: 下限, `below`: 上限 | 真偽 | 数が限界の間にあるか。限界は片方だけでもよく、単位を付けられる。空には偽を返す |
| `present` | `input`: 任意の型 | 真偽 | 値があるか |
| `all` | `inputs`: 真偽の配列 | 真偽 | すべて真か |
| `any` | `inputs`: 真偽の配列 | 真偽 | どれかが真か |
| `not` | `input`: 真偽 | 真偽 | 逆 |
| `latch` | `input`: 真偽 | 真偽 | 入力が一度真になったら、真であり続ける |
| `when` | `condition`: 真偽, `then`: 信号, `otherwise`: 信号 (省略可) | `then` と同じ型 | 条件で 2 つの信号を選ぶ。`otherwise` が無ければ空 |
| `guide` | `input`: 目標, `law`: 誘導の方式 | 加速度 | 目標へ向かう加速度 |
| `skim` | `input`: 加速度, `height`: 長さ | 加速度 | 上下の成分を、水面や地面からの高さを保つものに置き換える |

`law` に使える方式:

<!-- variants: Law -->
| 方式 | 意味 |
| --- | --- |
| `pro_nav` | 比例航法。値は航法定数 |
| `pursuit` | 目標へまっすぐ向かう。値は強さ |

信号を組み合わせる例。妨害を受けたら妨害電波の源へ向かい、発射から 20 秒たつまでは低く飛ぶ:

```toml in=missile
[components.seeker]
type = "radar"
band = "x"
range = "9km"

[logic]
target = { block = "select", first = ["seeker.track", "seeker.jam", "launch.track"] }
course = { block = "guide", input = "target", law = { pro_nav = 4 } }
low = { block = "skim", input = "course", height = "15m" }
seen = { block = "present", input = "seeker.track" }
late = { block = "compare", input = "self.time", above = "20s" }
ready = { block = "all", inputs = ["seen", "late"] }
attack = { block = "latch", input = "ready" }
steer = { block = "when", condition = "attack", then = "course", otherwise = "low" }
```

## モデル `models/`

GLB ファイルと、その部分の意味。GLB は定義と同じ場所に置く。

<!-- fields: Model -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `file` | ファイル名 | 必須 | 定義の隣にある GLB ファイル |
| `mounts` | 名前付きの表 | 空 | 取り付け位置。操縦席の視点は `eye` |
| `animations` | 名前付きの表 | 空 | 動く部分 |
| `flames` | 名前付きの表 | 空 | 噴射の炎 |
| `hidden` | 部分の名前の配列 | `[]` | 常に表示しない部分 |
| `hidden_from_cockpit` | 部分の名前の配列 | `[]` | 操縦席からの視界を遮るため、操縦席では表示しない部分 |

部分の名前は GLB のノードの名前。

`mounts` の 1 つ:

<!-- fields: Mount -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `at` | モデルの位置 | 必須 | 位置 |
| `direction` | モデルの方向 | `[0, 0, -1]` | 発射装置が放つ方向、機関砲の正面 |
| `part` | 部分の名前 | なし | 取り付け位置を載せて動く部分 |

`animations` の 1 つは、入力に比例して部分を蝶番の周りに回す。
蝶番の軸は GLB のノードの extras にある `hinge_axis` で、無ければ左右の軸。
1 つの部分に複数の動きを付けると、角度が足し合わされる。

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
| `places` | 名前付きの位置 | 空 | 名前を付けた地点 |
| `environment` | 表 | 下記 | 光と天気 |

継承したマップに加えた層は最後に重なり、置き換えた層は元の順番に残る。

### 地形の層

`type = "island"` は、入り組んだ海岸と山のある島:

<!-- fields: Layer.island -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `at` | 位置 | 必須 | 中心 |
| `radius` | 長さ | 必須 | おおよその半径 |
| `peak` | 長さ | 必須 | 山のおおよその高さ |
| `seed` | 整数 | `0` | 島を動かさずに形を変える数 |
| `roughness` | 数 | `0.9` | 海岸の入り組み方。0 から 1 |

`type = "plateau"` は、周りになだらかにつながる平らな土地:

<!-- fields: Layer.plateau -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `at` | 位置 | 必須 | 中心 |
| `radius` | 長さ | 必須 | 平らな部分の半径 |
| `height` | 長さ | 必須 | 高さ |
| `blend` | 長さ | 必須 | 周りにつながるまでの距離 |

`type = "heightmap"` は、画像の明るさで高さを表す地形:

<!-- fields: Layer.heightmap -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `file` | ファイル名 | 必須 | 定義の隣にあるグレースケールの PNG |
| `at` | 位置 | 必須 | 中心 |
| `size` | 長さ 2 つ | 必須 | 東西と南北の大きさ |
| `height` | 長さ 2 つ | 必須 | 黒と白が表す高さ |

```toml in=map only=load
[layers.scan]
type = "heightmap"
file = "island.png"
at = ["3km", "-2km"]
size = ["8km", "8km"]
height = ["-45m", "820m"]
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

### 森 `forests`

<!-- fields: Forest -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `at` | 位置 | 必須 | 中心 |
| `radius` | 長さ | 必須 | 半径 |
| `density` | 数 | 必須 | 1 平方キロメートルあたりの木の数 |

### 飛行場 `airfields`

<!-- fields: Airfield -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `name` | 文 | 必須 | 名前 |
| `at` | 位置 | 必須 | 滑走路の中央 |
| `heading` | 角度 | 必須 | 離陸する方位 |
| `length` | 長さ | `"2600m"` | 滑走路の長さ |
| `width` | 長さ | `"48m"` | 滑走路の幅 |
| `elevation` | 長さ | 必須 | 海面からの高さ |

### 建物 `objects`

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
| `sun_elevation` | 角度 | `"46deg"` | 太陽の高さ |
| `sun_color` | 色 | `"#fff9ee"` | 日光の色 |
| `visibility` | 長さ | `"42km"` | 霞ですべてが見えなくなる距離 |
| `haze` | 色 | `"#b3c9de"` | 霞の色 |
| `sky` | 色 | `"#265492"` | 空の色 |
| `clouds` | 数 | `0.3` | 雲が空を覆う割合。0 から 1 |
| `cloud_base` | 長さ | `"1300m"` | 雲の下端の高度 |
| `cloud_top` | 長さ | `"2600m"` | 雲の上端の高度 |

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
| `environment` | 表 | 空 | マップの `environment` のうち、置き換える項目 |
| `player` | ユニットの名前 | 必須 | プレイヤーが操縦するユニット。最初から存在するものに限る |
| `sides` | 名前付きの表 | 必須 | 陣営 |
| `units` | 名前付きの表 | 必須 | ユニット |
| `routes` | 名前付きの表 | 空 | 経路 |
| `zones` | 名前付きの表 | 空 | 区域 |
| `objectives` | 名前付きの表 | 空 | 目標 |
| `triggers` | 名前付きの表 | 空 | 出来事への反応 |

ミッションの中では、`units`、`routes` などに付けた名前で互いを参照する。

### 陣営 `sides`

<!-- fields: Side -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `name` | 文 | 必須 | 名前 |
| `color` | 色 | 必須 | 表示の色 |
| `enemies` | 陣営の名前の配列 | `[]` | 敵対する陣営。片方に書けば、互いに敵になる |

### ユニット `units`

<!-- fields: Placement -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `unit` | ユニットの ID | 必須 | 置くユニット |
| `side` | 陣営の名前 | 必須 | 陣営 |
| `name` | 文 | なし | ユニットの名前の代わりに表示する名前 |
| `start` | 表 | 必須 | 開始位置 |
| `orders` | 表 | 空 | 人の操作なしにすること |
| `loads` | 部品名と整数の表 | 空 | 発射装置の搭載数、機関砲の弾数。書かなければユニットの定義のまま |
| `waits` | 真偽 | `false` | きっかけの `spawn` で現れるまで存在しない |

`start` は次のどちらか:

- `{ runway = "home" }`: 飛行場の滑走路で、離陸の準備ができた状態。固定翼機だけが使える。
- 次の項目の表:

<!-- fields: StartPoint -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `at` | 位置 | 必須 | 位置 |
| `heading` | 角度 | `"0deg"` | 方位 |
| `altitude` | 長さ | `"0m"` | 航空機の、海面からの高度 |
| `speed` | 速さ | `"0m/s"` | 速さ |

`orders` は、きっかけの `order` で後から変えられる:

<!-- fields: Orders -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `route` | 経路の名前 | なし | たどる経路 |
| `attack` | ユニットの名前の配列 | `[]` | 探知したら、使えるすべての兵器で攻撃する相手 |
| `hold_fire` | 真偽 | `false` | `attack` の相手以外には撃たない |
| `switches` | 部品名と真偽の表 | 空 | 部品を入れるか切る |

### 経路 `routes`

<!-- fields: Route -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `points` | 位置の配列 | 必須 | 順に通る点 |
| `repeat` | 真偽 | `false` | 最後の点の後、最初の点に戻る |
| `speed` | 速さ | 必須 | 速さ |
| `altitude` | 長さ | なし | 航空機の、海面からの高度 |

### 区域 `zones`

<!-- fields: Zone -->
| 項目 | 値 | 既定 | 意味 |
| --- | --- | --- | --- |
| `at` | 位置 | 必須 | 中心 |
| `radius` | 長さ | 必須 | 半径 |
| `altitude` | 長さ 2 つ | なし | 海面からの高度の下限と上限。無ければすべての高度 |

### 目標 `objectives`

必須の目標がすべて達成されるとミッションは成功し、1 つでも失敗すると失敗になる。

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
| `{ detected = { unit = "viper", by = "red" } }` | 陣営 `by` がユニットを探知した |
| `{ launched = { by = "viper", class = "missile" } }` | ユニットがその分類のものを放った |
| `{ airborne = "viper" }` | 地上にいた航空機が飛んだ |
| `{ landed = { unit = "viper", airfield = "home" } }` | 航空機が滑走路の上で止まった |
| `{ done = "begin" }` | 別のきっかけが動作を行った |
| `{ complete = "sink" }` | 目標が達成された |

動作:

<!-- variants: Action -->
| 形 | 働き |
| --- | --- |
| `{ message = { text = "...", from = "..." } }` | プレイヤーに無線の文を見せる。`from` は省略できる |
| `{ spawn = ["reserve"] }` | `waits = true` のユニットを出現させる |
| `{ reveal = "land" }` | 隠れた目標を見せる |
| `{ complete = "sink" }` | 目標を達成にする |
| `{ fail = "sink" }` | 目標を失敗にする |
| `{ order = { unit = "ship", orders = { route = "home" } } }` | ユニットへの指示を置き換える |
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
loads = { gannet = 1 }

[units.ship]
unit = "std:destroyer"
side = "red"
start = { at = [0, "16km"], heading = "180deg", speed = "10kt" }
orders = { route = "south" }

[units.reserve]
unit = "std:destroyer"
side = "red"
name = { ja = "増援", en = "Reserve" }
start = { at = ["2km", "18km"], heading = "180deg" }
waits = true

[routes.south]
points = [[0, "8km"], [0, "16km"]]
repeat = true
speed = "14kt"

[zones.strait]
at = [0, "2km"]
radius = "4km"
altitude = ["0m", "500m"]

[objectives.sink]
text = { ja = "敵艦を沈める", en = "Sink the hostile ship" }
mark = { zone = "strait" }

[objectives.unseen]
text = { ja = "探知されずに近づく", en = "Approach without being detected" }
required = false

[triggers.begin]
when = "start"
do = [{ message = { text = { ja = "離陸を許可する。", en = "Cleared for takeoff." } } }]

[triggers.seen]
when = { all = [{ detected = { unit = "viper", by = "red" } }, { not = { complete = "sink" } }] }
do = [{ fail = "unseen" }, { order = { unit = "ship", orders = { attack = ["viper"] } } }]

[triggers.reinforce]
when = { any = [{ launched = { by = "viper", class = "missile" } }, { time = "5min" }] }
delay = "20s"
do = [{ spawn = ["reserve"] }]

[triggers.sunk]
when = { destroyed = ["ship"] }
do = [{ complete = "sink" }]

[triggers.lost]
when = { destroyed = ["viper"] }
do = [{ end = { success = false } }]
```

## Mod を確かめる

`kazakiri-check` は、`packs/` のすべてのパックを読み込み、見つかった誤りをまとめて報告する。

```bash
cargo run -p kazakiri-check
cargo run -p kazakiri-check -- path/to/packs
```

調べることは次のとおり。

- 項目の名前、値の型と単位、必須の項目
- 他の定義、モデルの取り付け位置、部品、陣営、区域などへの参照
- モデルと画像のファイルがあるか、モデルの定義に書いた部分の名前が GLB にあるか
- ユニットを計算に使える形にできるか (性能の目標、論理の信号)
- 地形を作れるか、ミッションを始められるか

誤りは、ファイルと行、項目、理由、近い名前か使える名前の順に書かれる。

```text
packs/my_mod/units/gannet_long.toml:5: motion.lifetme: unknown name "lifetme"; did you mean "lifetime"?
packs/my_mod/units/interceptor.toml:5: components.gannet.unit: there is no unit "my_mod:ganet_long"; did you mean "my_mod:gannet_long"?
```

継承元や変更のファイルに書かれた値の誤りは、値が書かれているファイルと、その値を使う定義の両方が示される。

```text
packs/my_mod/units/patch_gannet.toml:2: health: expected a number, found the text "much" (in unit "std:gannet" of packs/std/units/gannet.toml)
```

誤りがなければ、読み込んだ数を表示して終了コード 0 で終わる。誤りがあれば 0 以外で終わる。
ゲームも起動時に同じ読み込みを行い、誤りがあれば起動せずに表示する。

エディター用の `schemas/` は、プログラムの型から作られる。型を変えたら次のコマンドで作り直す。

```bash
cargo run -p kazakiri-check -- --schemas schemas
```
