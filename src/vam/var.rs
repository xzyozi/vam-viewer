use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read, Seek};
use std::path::{Path, PathBuf};
use zip::ZipArchive;

use crate::error::{Result, ViewerError};

/// `.var` パッケージ内の `meta.json` の主要フィールド。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VarMeta {
    pub license_type: String,
    pub creator_name: String,
    pub package_name: String,
    pub standard_reference_version_option: String,
    pub script_version: String,
    pub description: String,
    pub credits: String,
    pub instructions: String,
    pub promotional_link: String,
    pub program_version: String,
    pub content_list: Vec<String>,
    pub dependencies: HashMap<String, serde_json::Value>,
}

/// VaM のパッケージ参照文字列（例: `Creator.Pack.latest:/Custom/...`）を分解した構造体。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageRef {
    pub creator: String,
    pub package: String,
    pub version: String,
    pub internal_path: String,
}

/// VaM 内で使用されるアセット参照（`SELF:/...`, `Creator.Pack.Ver:/...`, ローカル相対パス）を統一表現する。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssetRef {
    SelfPackage { internal_path: String },
    Package(PackageRef),
    Local { path: String },
}

impl AssetRef {
    /// 任意のアセット参照文字列をパースする。
    pub fn parse(raw: &str) -> Self {
        let trimmed = raw.trim();
        if let Some(rest) = trimmed.strip_prefix("SELF:/") {
            return Self::SelfPackage {
                internal_path: rest.trim_start_matches('/').to_string(),
            };
        }
        if let Some(pkg_ref) = PackageRef::parse(trimmed) {
            return Self::Package(pkg_ref);
        }
        Self::Local {
            path: trimmed.trim_start_matches('/').to_string(),
        }
    }
}

impl PackageRef {
    /// `Creator.Package.Version:/internal/path` 形式の参照をパースする。
    pub fn parse(raw: &str) -> Option<Self> {
        let (pkg_part, internal_path) = raw.split_once(":/")?;
        let mut segments = pkg_part.splitn(3, '.');
        let creator = segments.next()?.trim();
        let package = segments.next()?.trim();
        let version = segments.next()?.trim();
        if creator.is_empty() || package.is_empty() || version.is_empty() {
            return None;
        }
        Some(Self {
            creator: creator.to_string(),
            package: package.to_string(),
            version: version.to_string(),
            internal_path: internal_path.trim_start_matches('/').to_string(),
        })
    }
}

/// ディスク展開を行わず、`.var` (ZIP) のメタデータとエントリ一覧を参照するハンドル。
#[derive(Debug, Clone)]
pub struct VarPackageIndex {
    pub path: PathBuf,
    pub meta: VarMeta,
    pub entries: Vec<String>,
}

impl VarPackageIndex {
    /// ファイルシステム上の `.var` を開き、`meta.json` とエントリ一覧のみをオンメモリで読み込む。
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let file = File::open(&path)?;
        Self::open_reader(path, BufReader::new(file))
    }

    /// 任意の `Read + Seek` ストリーム（ZIP内にネストされた `.var` 等）から `.var` を解析する。
    pub fn open_reader<R: Read + Seek>(path: PathBuf, reader: R) -> Result<Self> {
        let mut archive = ZipArchive::new(reader)?;

        let mut entries = Vec::with_capacity(archive.len());
        for i in 0..archive.len() {
            let entry = archive.by_index(i)?;
            if !entry.is_dir() {
                entries.push(entry.name()?.into_owned());
            }
        }

        let meta = match archive.by_name("meta.json") {
            Ok(mut meta_file) => {
                let mut buf = String::new();
                meta_file.read_to_string(&mut buf)?;
                serde_json::from_str::<VarMeta>(&buf)?
            }
            Err(zip::result::ZipError::FileNotFound) => VarMeta::default(),
            Err(e) => return Err(ViewerError::Zip(e)),
        };

        Ok(Self {
            path,
            meta,
            entries,
        })
    }

    /// 指定された内包エントリをディスクに展開せずバイト列として直接読み込む。
    pub fn read_entry_bytes(&self, internal_path: &str) -> Result<Vec<u8>> {
        let file = File::open(&self.path)?;
        Self::read_entry_from_reader(BufReader::new(file), internal_path)
    }

    /// 任意の `Read + Seek` ストリームから指定エントリのバイト列を直接読み込む。
    pub fn read_entry_from_reader<R: Read + Seek>(
        reader: R,
        internal_path: &str,
    ) -> Result<Vec<u8>> {
        let normalized = internal_path.replace('\\', "/");
        let mut archive = ZipArchive::new(reader)?;
        let mut entry = archive
            .by_name(&normalized)
            .map_err(|_| ViewerError::AssetNotFound(normalized.clone()))?;
        let mut buf = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut buf)?;
        Ok(buf)
    }

    /// 拡張子（小文字、ドットなし）に一致する内包エントリ一覧を返す。
    pub fn entries_with_ext(&self, ext: &str) -> Vec<&str> {
        let target = ext.trim_start_matches('.').to_ascii_lowercase();
        self.entries
            .iter()
            .filter(|name| {
                Path::new(name)
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case(&target))
            })
            .map(String::as_str)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn parse_package_ref_and_asset_ref_works() {
        let parsed = PackageRef::parse("Creator.MyPack.latest:/Custom/Morphs/test.vmi").unwrap();
        assert_eq!(parsed.creator, "Creator");
        assert_eq!(parsed.package, "MyPack");
        assert_eq!(parsed.version, "latest");
        assert_eq!(parsed.internal_path, "Custom/Morphs/test.vmi");

        assert_eq!(
            AssetRef::parse("SELF:/Custom/Morphs/a.vmi"),
            AssetRef::SelfPackage {
                internal_path: "Custom/Morphs/a.vmi".to_string()
            }
        );
        assert_eq!(
            AssetRef::parse("Custom/Atom/Person/Morphs/b.vmi"),
            AssetRef::Local {
                path: "Custom/Atom/Person/Morphs/b.vmi".to_string()
            }
        );
    }

    #[test]
    fn parse_package_ref_rejects_invalid() {
        assert!(PackageRef::parse("Local/Custom/file.vmi").is_none());
        assert!(PackageRef::parse("BadFormat:/a").is_none());
    }

    #[test]
    fn var_package_reads_in_memory_without_extracting() {
        let temp_dir = std::env::temp_dir();
        let var_path = temp_dir.join("vam_viewer_test_pkg.var");
        {
            let file = File::create(&var_path).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            zip.start_file("meta.json", opts).unwrap();
            zip.write_all(br#"{"creatorName":"TestCreator","packageName":"SamplePack"}"#)
                .unwrap();
            zip.start_file("Custom/Morphs/smile.vmi", opts).unwrap();
            zip.write_all(br#"{"displayName":"Smile"}"#).unwrap();
            zip.finish().unwrap();
        }

        let pkg = VarPackageIndex::open(&var_path).unwrap();
        assert_eq!(pkg.meta.creator_name, "TestCreator");
        assert_eq!(pkg.meta.package_name, "SamplePack");
        assert_eq!(pkg.entries_with_ext("vmi"), vec!["Custom/Morphs/smile.vmi"]);

        let bytes = pkg.read_entry_bytes("Custom/Morphs/smile.vmi").unwrap();
        assert!(String::from_utf8_lossy(&bytes).contains("Smile"));

        let _ = std::fs::remove_file(var_path);
    }
}
