use std::path::PathBuf;
use thiserror::Error;

/// vam-viewer 全体で使用する統一エラー型。
#[derive(Debug, Error)]
pub enum ViewerError {
    #[error("I/Oエラー: {0}")]
    Io(#[from] std::io::Error),

    #[error("ZIPアーカイブ(.var)解析エラー: {0}")]
    Zip(#[from] zip::result::ZipError),

    #[error("JSON解析エラー: {0}")]
    Json(#[from] serde_json::Error),

    #[error("バイナリデータ境界エラー: {context} (必要サイズ: {required}, 実際: {actual})")]
    BinaryBounds {
        context: String,
        required: usize,
        actual: usize,
    },

    #[error("不正なファイル形式または未対応バージョン: {0}")]
    InvalidFormat(String),

    #[error("VaMインストールディレクトリが未設定または無効です: {0}")]
    InvalidVamDirectory(PathBuf),

    #[error("アセットが見つかりません: {0}")]
    AssetNotFound(String),
}

pub type Result<T> = std::result::Result<T, ViewerError>;
