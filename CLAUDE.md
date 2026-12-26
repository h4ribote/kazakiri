# CLAUDE.md

このリポジトリで作業するときの規則。配置と使い方は `README.md`、設計は `docs/architecture.md`、データの書き方は `docs/modding.md` に書かれている。

## 設計上の規則

- 内容 (ユニット、モデル、マップ、ミッション) は `packs/` のデータに書く。標準パックの ID や部品名を Rust のコードに書かない (テストは除く)。標準の内容も Mod も、同じ読み込み処理だけを通る。
- 新しい種類の動き、部品、論理ブロック、地形の層、条件、動作は、`crates/data` の型と、それを処理する 1 か所に足す。`docs/modding.md` も同時に直す。
- `crates/sim` は Bevy、時計、ファイル、乱数の外部ソースに依存しない。操作は `Command`、出来事は `Event` で受け渡す。同じ種と同じ操作からは同じ結果が出る。結果に影響する箇所で、順序の決まらない `HashMap` を走査しない。
- 画面、自動操縦、ミサイルは、陣営の `Picture` と部品の信号だけを使い、敵の実際の位置を読まない。実際の位置を使えるのは、センサー、信管、損傷、ミッションの判定。
- 画面側で世界座標に置くものは、`Stage::View` で原点が決まった後の `Stage::Place` 以降で置く。
- データの誤りは、ファイル、項目、使える名前を付けた読み込み時の誤りにする。既定値で黙って進めない。

## 検査

変えた場所に応じて実行し、すべて合格してから完了とする。

| 変えた場所 | コマンド |
| --- | --- |
| すべて | `cargo test --workspace` と `cargo clippy --workspace --all-targets` (警告 0) |
| `packs/` | `cargo run -p kazakiri-check` |
| 描画、カメラ | `tools/shot.sh <出力先> [--mission <ID>] [--camera <東>,<北>,<高度>,<方位>,<仰角>] [--after <秒>]` の画像を目で見る |
| `art/`, `tools/modelgen` | `tools/check-models.sh` |

## 大きなファイル

GLB、PNG、フォントは Git LFS で管理される。他の形式を加えるときは、先に `.gitattributes` に加える。

## モデルを作る作業

1. `tools/new-workspace.sh <作業名>` で `work/<作業名>` を作り、その中だけで作る。
2. 画像を目で確認してから、定義と画像を `art/<名前>/` に、`--game` の GLB を `packs/<パック>/models/<名前>/` に置き、`tools/check-models.sh` を実行する。
3. `tools/modelgen` を改良したら、全モデルを作り直して `modelgen compare` で他のモデルの見た目が変わらないことを確かめる。
