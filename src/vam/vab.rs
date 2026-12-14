use crate::cache::MeshData;
use crate::error::{Result, ViewerError};

/// `.vab`（VaM独自バイナリメッシュ：髪型・衣装等）のパース予定インターフェース。
/// バイナリ仕様の詳細確定（Issue #1）後に Phase 3 で実装を埋める。
pub fn parse_vab(_bytes: &[u8], name: &str) -> Result<MeshData> {
    Err(ViewerError::InvalidFormat(format!(
        ".vab パーサは Phase 3 で実装予定です (対象: {name})"
    )))
}
