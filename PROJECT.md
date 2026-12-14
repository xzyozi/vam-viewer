# PROJECT.md — vam-viewer

## プロジェクト概要

- **リポジトリ**: `xzyozi/vam-viewer`
- **目的**: Virt-A-Mate（VaM）系ファイル特化型・軽量3Dビューアを Rust（`wgpu` + `egui` / `eframe`）で構築・運用する。
- **現在の状態**: `active`（Phase 1 基盤構築・仕様壁打ち中）
- **作業ブランチ**: `feat/viewer-foundation`（ベース: `main`）
- **壁打ちIssue**: [Issue #1](https://github.com/xzyozi/vam-viewer/issues/1)

## ドキュメント索引

- [基本設計書 (VAM-BD-001)](docs/design/VAM-BD-001_基本設計書.md)
- [環境・開発基盤仕様書 (VAM-ENV-001)](docs/setup/VAM-ENV-001_環境・開発基盤仕様書.md)
- [ドキュメントガバナンス](docs/README.md)
- [用語集](CONTEXT.md)
- [Git Flow 運用規約](docs/setup/git_flow_and_branch_policy.md)

## 次のアクション

1. Issue #1 にて VaM ローカル環境・実ファイル仕様・MVP境界の壁打ちを完了させる。
2. 壁打ち結果をもとに詳細設計書（DD）・データ構造仕様書（DS）を作成する。
3. Phase 1（ベース素体キャッシュ・`.var` インデックス・3Dビューポート描画）を実装する。
