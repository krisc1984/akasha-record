//! `meta` — `world.json` 元数据结构（design.md §12.2）

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::layout::WorldPaths;

/// 世界目录顶层描述（`world.json`）。
///
/// 保持极简：仅存放引擎必需的元数据，具体世界观内容分散在 `worldbook/`、
/// `memory/`、`card.json` 等文件中。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldMeta {
    /// 世界唯一 id（UUID v4 建议）。目录名可与此不同。
    pub id: String,
    /// 世界显示名。
    pub name: String,
    /// 简短描述，会被拼接进 AGENTS.md 顶部。
    #[serde(default)]
    pub description: String,
    /// 版本号（语义化建议）。
    #[serde(default = "default_version")]
    pub version: String,
    /// 因果随机种子。
    #[serde(default)]
    pub seed: u64,
    /// 创建时间（RFC3339）。
    pub created_at: String,
    /// 上次更新时间（RFC3339）。
    pub updated_at: String,
    /// AGENTS.md 内的模板变体（例如 `default` / `dark-fantasy` / `slice-of-life`）。
    #[serde(default = "default_agents_profile")]
    pub agents_profile: String,
    /// 默认 Coding Agent 后端标识（`mock` / `opencode` / `claude-code` / ...）。
    #[serde(default = "default_backend")]
    pub default_backend: String,
    /// SillyTavern 兼容标记。
    #[serde(default)]
    pub sillytavern_compat: bool,
    /// 供扩展存放任意 key/value（用户脚本、DLC 元数据等）。
    #[serde(default)]
    pub extensions: serde_json::Map<String, serde_json::Value>,
}

fn default_version() -> String {
    "0.1.0".to_string()
}

fn default_agents_profile() -> String {
    "default".to_string()
}

fn default_backend() -> String {
    "mock".to_string()
}

impl WorldMeta {
    /// 创建一个"空白世界"元数据，`created_at` / `updated_at` 都是当前时间。
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        let now = chrono::Utc::now().to_rfc3339();
        Self {
            id: id.into(),
            name: name.into(),
            description: String::new(),
            version: default_version(),
            seed: rand::random(),
            created_at: now.clone(),
            updated_at: now,
            agents_profile: default_agents_profile(),
            default_backend: default_backend(),
            sillytavern_compat: false,
            extensions: Default::default(),
        }
    }

    /// 读取 `<world>/world.json`。
    pub fn load(paths: &WorldPaths) -> Result<Self, WorldMetaError> {
        Self::load_from(paths.world_meta())
    }

    /// 从任意路径读取。
    pub fn load_from(path: impl AsRef<Path>) -> Result<Self, WorldMetaError> {
        let bytes = fs::read(path.as_ref()).map_err(WorldMetaError::Io)?;
        let meta = serde_json::from_slice::<Self>(&bytes)?;
        Ok(meta)
    }

    /// 原子写入 `<world>/world.json`（tmp + rename）。
    pub fn save(&self, paths: &WorldPaths) -> Result<(), WorldMetaError> {
        paths.ensure_dirs()?;
        self.save_to(paths.world_meta())
    }

    /// 原子写入到指定路径。
    pub fn save_to(&self, path: impl AsRef<Path>) -> Result<(), WorldMetaError> {
        let path = path.as_ref();
        let json = serde_json::to_vec_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    /// 将 `updated_at` 刷新为当前时间。
    pub fn touch(&mut self) {
        self.updated_at = chrono::Utc::now().to_rfc3339();
    }
}

#[derive(Debug, Error)]
pub enum WorldMetaError {
    #[error("world.json I/O 失败：{0}")]
    Io(#[from] io::Error),
    #[error("world.json 序列化/反序列化失败：{0}")]
    Serde(#[from] serde_json::Error),
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn roundtrip() {
        let dir = tempdir().unwrap();
        let paths = WorldPaths::new(dir.path());
        let mut meta = WorldMeta::new("world-1", "测试世界");
        meta.description = "一句话简介".into();
        meta.save(&paths).unwrap();

        let round = WorldMeta::load(&paths).unwrap();
        assert_eq!(round.id, "world-1");
        assert_eq!(round.name, "测试世界");
        assert_eq!(round.description, "一句话简介");
        assert_eq!(round.default_backend, "mock");
    }
}
