---
title: "環境・開発基盤仕様書"
document_type: "environment_specification"
document_number: "VAM-ENV-001"
document_role: "normative"
ssot_scope: "environment"
status: "draft"
version: "0.1"
created_at: "2026-12-14"
updated_at: "2026-12-14"
author: "xzyozi"
owner: "xzyozi"
purpose: "vam-viewerの開発・検証・実行環境およびCI/CD品質ゲートを定義するため"
related_documents:
  - "ドキュメントガバナンス（相対パス: ../README.md）"
  - "VAM-BD-001 基本設計書（相対パス: ../design/VAM-BD-001_基本設計書.md）"
---

# 環境・開発基盤仕様書
**vam-viewer（Rust / wgpu / egui 開発・ビルド・CI基盤）**

---

## 1. 目的・対象範囲

- **目的**: `vam-viewer` のビルド・静的解析・テスト・配布バイナリの再現性を担保する開発基盤と品質ゲートを定める。
- **対象環境**: ローカル開発環境（Windows 10/11 x64）、CI 検証環境（GitHub Actions）、実行環境（Windows 10/11 x64）
- **対象範囲**: Rust ツールチェーン、依存クレート管理、品質ゲート、ドキュメント検証
- **対象外**: ローカル VaM 本体のインストール手順

## 2. ハード要件・制約

- **必須プラットフォーム・ハードウェア**:
  - 実行対象: Windows 10 / Windows 11（64bit / x64）
  - GPU: DirectX 12 対応 GPU（`wgpu` の Vulkan/Metal 等バックエンドも利用可能な設計とする）
- **ネットワーク・アクセス制約**: ビルド時のクレート取得を除き、アプリ実行時は完全オフラインで動作すること。
- **配布制約**: 外部ランタイム（Python / .NET / Blender 等）を要求しない単一実行バイナリ構成とすること。

## 4. 適用する環境要素

### 4.1 言語・ランタイム・実行基盤

- **言語**: Rust 安定版（Stable toolchain）
- **最小構成検証**: 開発初期環境基準 `rustc 1.94.1` 以上（`Cargo.toml` の `edition = "2024"` または互換エディション）

### 4.2 ツールチェーン・依存関係

- **パッケージマネージャ**: `cargo`（正本: `Cargo.toml` / `Cargo.lock`）
- **主要クレート**: `eframe` (`wgpu`), `egui`, `wgpu`, `zip`, `serde`, `serde_json`, `byteorder`, `bytemuck`, `glam`, `thiserror`, `tracing`

### 4.3 ビルド・パッケージング・配布

- **リリースビルド**: `cargo build --release` により単一 `.exe` バイナリを生成する。
- **データ非同梱**: リポジトリおよびリリースバイナリには VaM / DAZ 著作物を含めない。

### 4.4 CI/CD・品質ゲート

CI 契約（`.github/workflows/ci.yml`）に基づき、`.github/ci.sh` にて Rust の静的解析・テストを実行する。ドキュメント規約は `.github/workflows/validate-docs.yml` および `validate-mermaid.yml` で検証する。

| ゲートID | 検証種別 | 実行コマンドまたはワークフロー | 適用条件 | 合格基準 |
| :--- | :--- | :--- | :--- | :--- |
| QG-001 | フォーマット検査 | `cargo fmt --all -- --check` | 全PR・Push（`.github/ci.sh`） | 差分ゼロ |
| QG-002 | 静的解析・型検査 | `cargo clippy --all-targets -- -D warnings` | 全PR・Push（`.github/ci.sh`） | 警告・エラーゼロ |
| QG-003 | 単体テスト | `cargo test --all-targets` | 全PR・Push（`.github/ci.sh`） | 全テスト合格 |
| QG-004 | 文書・図検証 | `validate_docs.py` / `validateMermaidMarkdown.mjs` | `docs/**`・`README.md` 変更時 | エラーゼロ |

### 4.5 設定・秘密情報

- ローカル VaM パス等のユーザー設定はローカル設定ファイルへ保存し、Git 管理対象に含めない。
- 秘密情報・個人パスをテストフィクスチャやリポジトリへ含めない。

### 4.6 再現性・サプライチェーン

- バイナリプロジェクトであるため `Cargo.lock` をリポジトリへコミットし、依存クレートのバージョンを固定する。

## 5. 検証方法

| 確認項目 | 確認方法 | 合格条件 | 証跡 |
| :--- | :--- | :--- | :--- |
| QG-001〜003 | ローカルで `cargo fmt` / `clippy` / `test` 実行および CI | 終了コード 0 | CI 実行ログ |
| QG-004 | `python .github/scripts/validate_docs.py docs README.md` | エラー 0 件 | コマンド出力 |

## 7. 関連文書

- **基本設計書**: [VAM-BD-001 基本設計書](../design/VAM-BD-001_基本設計書.md)
- **ドキュメント検証運用**: [ドキュメント検証スクリプト運用](./doc_validation.md)

## 8. 作成完了チェック

- [x] `document_role`、`ssot_scope`、`status`、`owner` を Frontmatter へ設定した。
- [x] 目的、対象範囲、対象外、ハード要件・制約を記載した。
- [x] 品質ゲート `QG-001`〜`QG-004` を 4.4 に記載した。
- [x] 検証方法と合格条件を記載した。
- [x] 秘密情報や利用者固有の認証情報を記載していない。

## 9. 改訂履歴 (Change Log)

| 版数 | 改訂日 | 変更者 | 変更内容・変更理由 (Why) |
| :--- | :--- | :--- | :--- |
| Rev.0.1 | 2026-12-14 | xzyozi | Rustプロジェクト向け環境仕様の初版ドラフト作成 |
