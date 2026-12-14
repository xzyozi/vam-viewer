# vam-viewer

Virt-A-Mate（VaM）系ファイル特化型の軽量 3D ビューア（Rust / `wgpu` / `egui`）。

## 概要

重量級の Virt-A-Mate（VaM）本体を起動・常駐させることなく、高速な起動と低負荷で 3D 素体・モーフ・テクスチャ・髪型等をプレビュー・確認することを目指したスタンドアロン 3D ビューアです。

- **壁打ち・仕様議論**: [GitHub Issue #1](https://github.com/xzyozi/vam-viewer/issues/1)
- **プロジェクト状態**: [PROJECT.md](PROJECT.md)

### スコープ外（意図的に扱わない機能）

- ソフトボディ物理演算、クロス（衣装）シミュレーション、髪の物理計算
- 全身アニメーションタイムライン、関節リグ（IK）制御
- Custom Unity Asset（`.assetbundle`）の汎用描画

## 動作要件

- **OS**: Windows 10 / Windows 11（64bit / x64）
- **GPU**: DirectX 12 対応 GPU（`wgpu` による描画）
- **ランタイム依存**: なし（単一実行バイナリ）
- **ローカルデータ**: 描画時の VaM 起動は不要ですが、ベース素体や標準アセット参照用にインストール済みのローカル VaM フォルダが必要です（本リポジトリおよびバイナリには VaM / DAZ 著作物を一切同梱しません）。

## 開発・ビルド手順

```powershell
# ビルド確認
cargo check --all-targets

# フォーマット・静的解析・テスト（品質ゲート QG-001〜003）
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets

# 起動
cargo run
```

## リポジトリ構成

- `src/app.rs`: `eframe` / `egui` UI およびアプリケーション状態管理
- `src/renderer/`: `wgpu` 3D オフスクリーンレンダラ、WGSL シェーダー、オービットカメラ
- `src/vam/`: `.var`（ZIP ストリーム）、`.vap`/`.vaj`/`.vam` プリセット、`.vmi`/`.vmb` モーフ、`.vab` メッシュ解析
- `src/cache/`: ローカル VaM ベース素体キャッシュ管理・プロキシメッシュ生成
- `src/exporter/`: Wavefront `.obj` 等へのエクスポート機能
- `docs/`: 設計書・環境仕様書・運用ガイドライン

## ドキュメント

- [基本設計書 (VAM-BD-001)](docs/design/VAM-BD-001_基本設計書.md)
- [環境・開発基盤仕様書 (VAM-ENV-001)](docs/setup/VAM-ENV-001_環境・開発基盤仕様書.md)
- [ドキュメントガバナンス](docs/README.md)
- [用語集](CONTEXT.md)
- [Git Flow 運用規約](docs/setup/git_flow_and_branch_policy.md)
