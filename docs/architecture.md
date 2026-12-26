# 設計

## 全体

```mermaid
flowchart LR
    packs[packs/ の TOML と GLB] --> data[crates/data]
    data --> terrain[crates/terrain]
    data --> sim[crates/sim]
    terrain --> sim
    sim --> game[crates/game]
    terrain --> game
    data --> check[crates/check]
    sim --> check
```

| クレート | 役割 |
| --- | --- |
| `kazakiri-data` | パックを探し、継承と差分を合成し、型に読み込む。`Library` に全定義が入る |
| `kazakiri-terrain` | マップの定義から標高を求める。描画、接地、電波の見通しが同じ関数を使う |
| `kazakiri-sim` | 世界を固定刻みで進める。描画に依存しない |
| `kazakiri` (`crates/game`) | Bevy による画面、入力、表示 |
| `kazakiri-check` | 全パックを読み込んで誤りを報告する |

## 座標と単位

- 世界座標は f64 で、+X が東、+Y が上、-Z が北。海面が y = 0。機体軸は +X が右、+Y が上、-Z が前。
- モデル座標は +X が右、+Y が上、+Z が後ろ。ユニットの位置は、動き方ごとに決まる中心点 (`Kind::center`) の位置を指す。
- データの地図上の位置は `[東, 北]`、方位は北から時計回り。内部はすべて SI 単位とラジアン。

## データの読み込み

- 定義は `<種類>s/<名前>.toml` か `<種類>s/<名前>/<種類>.toml` に置き、ID は `<パック>:<名前>` になる。
- `extends` は親の定義に差分を重ねる。`patch` は既存の定義に差分を重ねる。表は項目ごとに合成し、それ以外の値は置き換える。形 (`type`、`block`、条件や動作の種類など) が変わる表は丸ごと置き換える。`{ remove = true }` は項目を消す。
- 型から作った JSON Schema が、項目の名前と値の検査、差分の合成、エディター用の `schemas/` の元になる。型に項目を足せば、これらは自動で従う。
- 値の範囲は、型の項目に `schemars` の属性で書く。数には `range` か `exclusiveMinimum`、単位付きの量には `extend("above" = "0m", "least" = ..., "most" = ..., "rising" = ...)` を使う。単位付きの量の範囲は JSON Schema では表せないので、エディター用の `schemas/` では説明の文になる。
- 合成した内容は、すべての値の書かれたファイルと行を覚えている。誤りはまとめて `Problem` として報告される。
- `Library::check` が定義どうしの参照を検査する。新しい種類の部品、条件、動作が名前や ID を持つなら、`crates/data/src/check.rs` に足す。始められても成り立たないミッションは `crates/data/src/sense.rs` が、地形に合わない開始位置は `kazakiri-check` が見つける。
- ミッションの位置に書かれたマップの地点の名前は、合成の後、型に読み込む前に座標へ置き換える (`crates/data/src/place.rs`)。読み込んだ後のミッションは座標だけを持つ。ミッションに位置の項目を足すなら、そこにも足す。
- 変えたくなる項目は、順番ではなく名前で指せるように、配列ではなく名前付きの表にする。
- 型として読めた定義を、`Kinds::new` が組み合わせて検査する (取り付け位置、信号名、信号の型、性能目標の実現性)。見つけた誤りは、項目の場所とともに `Mistakes` として返す。

## シミュレーション

`World::step` が 1 刻みを進める。センサー、論理、判断は数刻みに 1 回で足りるため、まとめて間引く。

```mermaid
flowchart TD
    c[Command を反映] --> s[sense: レーダー、警報、データリンク、陣営の情報]
    s --> t[think: 論理ブロック]
    t --> p[steer: 自動操縦]
    p --> d[defend: 射撃管制と機関砲]
    d --> m[機体、艦船、ミサイルの移動]
    m --> e[settle: 信管、損傷、消滅]
    e --> g[progress: ミッションのきっかけ]
    g --> o[Event を渡す]
```

- `Unit` は 1 つのユニットの状態、`Kind` はその定義を計算用に整えたもの、`Equipment` は取り付け位置を持つ部品。
- 部品の状態は `EquipmentState` にあり、`Kind::equipment` と同じ順に並ぶ。
- モデルの動きに使う値は `Unit::input` が名前で返す。
- `Picture` は陣営が探知した情報、`Contact` はその 1 件。

## 画面

- `Screen` が一覧とミッションを切り替える。ミッション中だけ存在するものには `DespawnOnExit(Screen::Mission)` を付ける。
- 1 コマは `Stage` の順に進む。`View` でカメラと描画の原点を決め、`Place` で世界を置き、`Display` で計器を描く。
- `Session` が実行中の `World` を持ち、2 つの刻みの間を補間した位置を返す。
