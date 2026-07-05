//! `card` — `card.json`（SillyTavern chara_card_v2 兼容）
//!
//! 参见 <https://github.com/malfoyslastname/character-card-spec-v2>。
//!
//! # 示例
//! ```
//! use akasha_record::persistence::card::CharacterCardV2;
//! use akasha_record::persistence::WorldPaths;
//! # let dir = tempfile::tempdir().unwrap();
//! # let paths = WorldPaths::new(dir.path());
//! # paths.ensure_dirs().unwrap();
//! let mut card = CharacterCardV2::empty("Alice");
//! card.data.description = "银发少女".into();
//! card.save(&paths).unwrap();
//! let round = CharacterCardV2::load(&paths).unwrap();
//! assert_eq!(round.data.name, "Alice");
//! ```

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::layout::WorldPaths;

/// SillyTavern chara_card_v2 顶层结构。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterCardV2 {
    pub spec: String,           // 固定 "chara_card_v2"
    pub spec_version: String,   // "2.0"
    pub data: CharacterData,
}

/// V2 的 data 段。允许所有字段缺省，最大程度兼容第三方角色卡。
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct CharacterData {
    pub name: String,
    pub description: String,
    pub personality: String,
    pub scenario: String,
    pub first_mes: String,
    pub mes_example: String,
    pub creator_notes: String,
    pub system_prompt: String,
    pub post_history_instructions: String,
    pub tags: Vec<String>,
    pub creator: String,
    pub character_version: String,
    pub alternate_greetings: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character_book: Option<serde_json::Value>,
    pub extensions: serde_json::Map<String, serde_json::Value>,
}

impl CharacterCardV2 {
    pub fn empty(name: impl Into<String>) -> Self {
        Self {
            spec: "chara_card_v2".to_string(),
            spec_version: "2.0".to_string(),
            data: CharacterData {
                name: name.into(),
                ..Default::default()
            },
        }
    }

    /// 校验 spec 字段是否为 `chara_card_v2`。
    pub fn is_spec_valid(&self) -> bool {
        self.spec == "chara_card_v2"
    }

    /// 读取 `<world>/card.json`。
    pub fn load(paths: &WorldPaths) -> Result<Self, CardError> {
        Self::load_from(paths.card())
    }

    pub fn load_from(path: impl AsRef<Path>) -> Result<Self, CardError> {
        let bytes = fs::read(path.as_ref())?;
        let card: Self = serde_json::from_slice(&bytes)?;
        Ok(card)
    }

    /// 原子写入 `<world>/card.json`。
    pub fn save(&self, paths: &WorldPaths) -> Result<(), CardError> {
        paths.ensure_dirs()?;
        self.save_to(paths.card())
    }

    pub fn save_to(&self, path: impl AsRef<Path>) -> Result<(), CardError> {
        let path = path.as_ref();
        let json = serde_json::to_vec_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }
}

#[derive(Debug, Error)]
pub enum CardError {
    #[error("card.json I/O 失败：{0}")]
    Io(#[from] io::Error),
    #[error("card.json 序列化/反序列化失败：{0}")]
    Serde(#[from] serde_json::Error),
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn roundtrip_and_spec() {
        let dir = tempdir().unwrap();
        let paths = WorldPaths::new(dir.path());
        let mut card = CharacterCardV2::empty("Ada");
        card.data.description = "神秘的银发少女".into();
        card.data.tags = vec!["mystery".into(), "sci-fi".into()];
        card.save(&paths).unwrap();

        let round = CharacterCardV2::load(&paths).unwrap();
        assert!(round.is_spec_valid());
        assert_eq!(round.data.name, "Ada");
        assert_eq!(round.data.description, "神秘的银发少女");
        assert_eq!(round.data.tags, vec!["mystery", "sci-fi"]);
    }
}
