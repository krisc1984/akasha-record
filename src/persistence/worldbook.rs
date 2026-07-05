//! `worldbook` — SillyTavern World Info 兼容的世界书条目。
//!
//! 目录布局：
//!
//! ```text
//! <world>/worldbook/
//!   0001-<slug>.json
//!   0002-<slug>.json
//!   ...
//! ```
//!
//! `slug` 建议使用小写 kebab-case，仅用于人类阅读；实际匹配以 `keys` 字段为准。

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::layout::WorldPaths;

/// SillyTavern World Info 条目结构。保留 Phase 1 必需字段。
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WorldbookEntry {
    pub uid: String,
    pub keys: Vec<String>,
    pub secondary_keys: Vec<String>,
    pub content: String,
    pub comment: String,
    pub constant: bool,
    pub selective: bool,
    pub order: i32,
    pub position: i32,
    pub disable: bool,
    pub probability: u32,
    pub extensions: serde_json::Map<String, serde_json::Value>,
}

impl WorldbookEntry {
    /// 从任意 `keys` 首个元素生成 slug，例：`"Arcadia"` → `"arcadia"`。
    pub fn preferred_slug(&self) -> String {
        let raw = self
            .keys
            .first()
            .map(String::as_str)
            .unwrap_or(&self.uid);
        slugify(raw)
    }
}

/// 世界书访问器 —— 面向 `worldbook/` 目录做增删改查。
pub struct Worldbook<'p> {
    paths: &'p WorldPaths,
}

impl<'p> Worldbook<'p> {
    pub fn new(paths: &'p WorldPaths) -> Self {
        Self { paths }
    }

    /// 读取目录中所有条目，按文件名字典序排序。
    pub fn list(&self) -> Result<Vec<(PathBuf, WorldbookEntry)>, WorldbookError> {
        let dir = self.paths.worldbook_dir();
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let mut entries: Vec<(PathBuf, WorldbookEntry)> = Vec::new();
        for dirent in fs::read_dir(&dir)? {
            let dirent = dirent?;
            let path = dirent.path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            let bytes = fs::read(&path)?;
            let entry: WorldbookEntry = serde_json::from_slice(&bytes)?;
            entries.push((path, entry));
        }
        entries.sort_by(|a, b| a.0.file_name().cmp(&b.0.file_name()));
        Ok(entries)
    }

    /// 用给定 `index`（四位十进制）和 slug 保存一条 entry。
    pub fn save_indexed(
        &self,
        index: u32,
        entry: &WorldbookEntry,
    ) -> Result<PathBuf, WorldbookError> {
        fs::create_dir_all(self.paths.worldbook_dir())?;
        let filename = format!("{index:04}-{}", entry.preferred_slug());
        let path = self.paths.worldbook_entry(&filename);
        let json = serde_json::to_vec_pretty(entry)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        fs::rename(&tmp, &path)?;
        Ok(path)
    }

    /// 追加一条 entry —— 自动分配下一个 index。
    pub fn append(&self, entry: &WorldbookEntry) -> Result<PathBuf, WorldbookError> {
        let next = self.list()?.len() as u32 + 1;
        self.save_indexed(next, entry)
    }

    /// 删除指定文件（由 [`list`] 返回的 path）。
    pub fn remove(&self, path: impl AsRef<Path>) -> Result<(), WorldbookError> {
        fs::remove_file(path)?;
        Ok(())
    }
}

fn slugify(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_dash = false;
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        out.push_str("entry");
    }
    out
}

#[derive(Debug, Error)]
pub enum WorldbookError {
    #[error("worldbook I/O 失败：{0}")]
    Io(#[from] io::Error),
    #[error("worldbook 序列化/反序列化失败：{0}")]
    Serde(#[from] serde_json::Error),
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn make_entry(name: &str) -> WorldbookEntry {
        WorldbookEntry {
            uid: name.to_string(),
            keys: vec![name.to_string()],
            content: format!("关于 {name} 的设定。"),
            ..Default::default()
        }
    }

    #[test]
    fn append_and_list_are_ordered() {
        let dir = tempdir().unwrap();
        let paths = WorldPaths::new(dir.path());
        paths.ensure_dirs().unwrap();
        let book = Worldbook::new(&paths);

        book.append(&make_entry("Arcadia")).unwrap();
        book.append(&make_entry("Mana Well")).unwrap();
        book.append(&make_entry("Twin Moons")).unwrap();

        let entries = book.list().unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].1.keys[0], "Arcadia");
        assert_eq!(entries[1].1.keys[0], "Mana Well");
        assert_eq!(entries[2].1.keys[0], "Twin Moons");
    }

    #[test]
    fn slug_normalization() {
        assert_eq!(slugify("Mana Well"), "mana-well");
        assert_eq!(slugify("龙之谷 Alpha"), "alpha");
        assert_eq!(slugify("---"), "entry");
    }
}
