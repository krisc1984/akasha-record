//! `import` — 从外部资源导入世界数据（design.md §12.6 / Phase 3）。
//!
//! Phase 3 首个交付：导入 SillyTavern 角色卡（V2 JSON）与世界书（World Info
//! JSON），写入目标世界目录。Phase 3 后续会扩展为小说提取 / SillyTavern PNG
//! embedded card 等；此模块只暴露最小 API。

use std::fs;
use std::path::Path;

use serde::Deserialize;
use thiserror::Error;

use crate::persistence::{
    CharacterCardV2, WorldPaths, Worldbook, WorldbookEntry,
};

/// 从磁盘上的 chara_card_v2 JSON 导入到当前世界的 `card.json`。
pub fn import_character_card_json(
    src: impl AsRef<Path>,
    dest: &WorldPaths,
) -> Result<CharacterCardV2, ImportError> {
    let bytes = fs::read(src.as_ref())?;
    let card: CharacterCardV2 = serde_json::from_slice(&bytes)?;
    if !card.is_spec_valid() {
        return Err(ImportError::WrongSpec(card.spec.clone()));
    }
    card.save(dest)
        .map_err(|e| ImportError::Other(e.to_string()))?;
    Ok(card)
}

/// 支持两种 SillyTavern World Info 布局：
/// 1. 顶层 `{ "entries": { "0": {...}, "1": {...} } }`
/// 2. 顶层 `[ {...}, {...} ]`
#[derive(Deserialize)]
#[serde(untagged)]
enum SillyTavernWorldInfo {
    Named { entries: serde_json::Value },
    Array(Vec<WorldbookEntry>),
}

/// 从任意 SillyTavern World Info-shape 的 JSON 值抽出条目列表。
///
/// 内嵌于 `chara_card_v2` 的 `character_book` 字段与独立的 World Info 文件
/// 走同一份解析逻辑 —— 该 helper 是二者共享入口。
pub fn entries_from_worldinfo_value(
    value: serde_json::Value,
) -> Result<Vec<WorldbookEntry>, ImportError> {
    let parsed: SillyTavernWorldInfo = serde_json::from_value(value)?;
    let entries: Vec<WorldbookEntry> = match parsed {
        SillyTavernWorldInfo::Array(list) => list,
        SillyTavernWorldInfo::Named { entries } => match entries {
            serde_json::Value::Object(map) => map
                .into_iter()
                .filter_map(|(_, v)| serde_json::from_value(v).ok())
                .collect(),
            serde_json::Value::Array(arr) => arr
                .into_iter()
                .filter_map(|v| serde_json::from_value(v).ok())
                .collect(),
            _ => return Err(ImportError::Other("unexpected entries format".into())),
        },
    };
    Ok(entries)
}

/// 从 SillyTavern World Info JSON 导入到目标世界的 `worldbook/`。
///
/// 返回导入的条目数。
pub fn import_worldbook_json(
    src: impl AsRef<Path>,
    dest: &WorldPaths,
) -> Result<usize, ImportError> {
    let bytes = fs::read(src.as_ref())?;
    let value: serde_json::Value = serde_json::from_slice(&bytes)?;
    let entries = entries_from_worldinfo_value(value)?;

    let book = Worldbook::new(dest);
    for entry in &entries {
        book.append(entry)
            .map_err(|e| ImportError::Other(e.to_string()))?;
    }
    Ok(entries.len())
}

#[derive(Debug, Error)]
pub enum ImportError {
    #[error("import I/O 失败：{0}")]
    Io(#[from] std::io::Error),
    #[error("import JSON 解析失败：{0}")]
    Serde(#[from] serde_json::Error),
    #[error("非法 spec：{0}")]
    WrongSpec(String),
    #[error("导入失败：{0}")]
    Other(String),
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn import_v2_card_roundtrip() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("card.json");
        let card = CharacterCardV2::empty("Ada");
        fs::write(&src, serde_json::to_vec_pretty(&card).unwrap()).unwrap();

        let dest_dir = tempdir().unwrap();
        let dest = WorldPaths::new(dest_dir.path());
        dest.ensure_dirs().unwrap();

        let imported = import_character_card_json(&src, &dest).unwrap();
        assert_eq!(imported.data.name, "Ada");
        assert!(dest.card().exists());
    }

    #[test]
    fn import_worldbook_named_entries() {
        let src_dir = tempdir().unwrap();
        let src = src_dir.path().join("wi.json");
        let payload = serde_json::json!({
            "entries": {
                "0": { "keys": ["Arcadia"], "content": "浮空之城" },
                "1": { "keys": ["Mana Well"], "content": "魔力之井" }
            }
        });
        fs::write(&src, serde_json::to_vec_pretty(&payload).unwrap()).unwrap();

        let dest_dir = tempdir().unwrap();
        let dest = WorldPaths::new(dest_dir.path());
        dest.ensure_dirs().unwrap();

        let n = import_worldbook_json(&src, &dest).unwrap();
        assert_eq!(n, 2);
        let entries = Worldbook::new(&dest).list().unwrap();
        assert_eq!(entries.len(), 2);
    }

    #[test]
    fn import_worldbook_bare_array() {
        let src_dir = tempdir().unwrap();
        let src = src_dir.path().join("wi.json");
        let payload = serde_json::json!([
            { "keys": ["A"], "content": "aaa" },
            { "keys": ["B"], "content": "bbb" }
        ]);
        fs::write(&src, serde_json::to_vec_pretty(&payload).unwrap()).unwrap();

        let dest_dir = tempdir().unwrap();
        let dest = WorldPaths::new(dest_dir.path());
        dest.ensure_dirs().unwrap();

        let n = import_worldbook_json(&src, &dest).unwrap();
        assert_eq!(n, 2);
    }
}
