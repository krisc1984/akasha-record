//! `persona` — 玩家 Persona（玩家侧角色卡）。
//!
//! SillyTavern 兼容层约定：角色卡文本里凡是出现 `{{user}}` 占位符，都会在
//! prompt 渲染阶段替换为**玩家自己**的名字。为此我们需要一份"玩家角色卡"
//! 存于每个世界目录下，字段名沿用 SillyTavern 的 `persona` 概念，但只保留
//! 我们真正会用到的最小子集。
//!
//! # 落盘位置
//! `<world>/persona.json` —— 见 [`WorldPaths::persona`]。
//!
//! # 生命周期
//! - 首次导入含 `{{user}}` 的角色卡时**自动创建**默认 Persona
//!   （名字 = `"You"`、description 空、由用户之后在 UI 里填写）；
//! - 已存在时**不会覆盖**，由用户在 UI 层显式编辑；
//! - 卡里没有 `{{user}}` 时不创建 —— 避免制造无意义的空文件。

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::layout::WorldPaths;

/// 玩家 Persona。字段命名对齐 SillyTavern，但序列化时会全部输出（无 `data`
/// 包裹层），因为我们只需要给 Coding Agent 一份直观的玩家档案。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Persona {
    /// 玩家在故事中的显示名字。默认 `"You"` —— 中文玩家可自行改为"你"或真名。
    pub name: String,
    /// 玩家描述（外貌、性格、背景等）。首次自动创建时为空，由 UI 引导填写。
    pub description: String,
    /// 玩家扮演的角色定位（如"访客"/"学徒"/"敌对势力"）。
    pub role: String,
    /// 头像文件路径（相对世界目录）。可选。
    pub avatar_path: Option<String>,
    /// 自由扩展字段 —— 让上层塞入 UI 状态而不改 schema。
    pub extensions: serde_json::Map<String, serde_json::Value>,
}

impl Default for Persona {
    fn default() -> Self {
        Self {
            name: "You".to_string(),
            description: String::new(),
            role: String::new(),
            avatar_path: None,
            extensions: serde_json::Map::new(),
        }
    }
}

impl Persona {
    /// 构造一份"待用户填写"的默认 Persona。
    pub fn new_default() -> Self {
        Self::default()
    }

    /// 便利：给一个自定义名字（例如中文玩家想直接用"你"）。
    pub fn with_name(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }

    /// `<world>/persona.json` 是否已存在。
    pub fn exists(paths: &WorldPaths) -> bool {
        paths.persona().is_file()
    }

    /// 读取 `<world>/persona.json`。
    pub fn load(paths: &WorldPaths) -> Result<Self, PersonaError> {
        Self::load_from(paths.persona())
    }

    pub fn load_from(path: impl AsRef<Path>) -> Result<Self, PersonaError> {
        let bytes = fs::read(path.as_ref())?;
        let persona: Self = serde_json::from_slice(&bytes)?;
        Ok(persona)
    }

    /// 原子写入 `<world>/persona.json`。
    pub fn save(&self, paths: &WorldPaths) -> Result<(), PersonaError> {
        paths.ensure_dirs()?;
        self.save_to(paths.persona())
    }

    pub fn save_to(&self, path: impl AsRef<Path>) -> Result<(), PersonaError> {
        let path = path.as_ref();
        let json = serde_json::to_vec_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }
}

#[derive(Debug, Error)]
pub enum PersonaError {
    #[error("persona.json I/O 失败：{0}")]
    Io(#[from] io::Error),
    #[error("persona.json 序列化/反序列化失败：{0}")]
    Serde(#[from] serde_json::Error),
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn defaults_have_you_name() {
        let p = Persona::new_default();
        assert_eq!(p.name, "You");
        assert!(p.description.is_empty());
    }

    #[test]
    fn with_name_overrides_default() {
        let p = Persona::with_name("旅人");
        assert_eq!(p.name, "旅人");
    }

    #[test]
    fn roundtrip_save_load() {
        let dir = tempdir().unwrap();
        let paths = WorldPaths::new(dir.path());
        let mut p = Persona::with_name("旅人");
        p.description = "初出茅庐的剑客".into();
        p.role = "访客".into();
        p.save(&paths).unwrap();
        assert!(Persona::exists(&paths));

        let round = Persona::load(&paths).unwrap();
        assert_eq!(round.name, "旅人");
        assert_eq!(round.description, "初出茅庐的剑客");
        assert_eq!(round.role, "访客");
    }

    #[test]
    fn exists_is_false_before_save() {
        let dir = tempdir().unwrap();
        let paths = WorldPaths::new(dir.path());
        assert!(!Persona::exists(&paths));
    }
}
