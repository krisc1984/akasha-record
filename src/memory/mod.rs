//! `memory` — 跨会话记忆文件（design.md §13.1）
//!
//! 六个 Markdown 文件 + 一个 JSON 索引，位于 `worlds/<id>/memory/`：
//! - `project.md`    — 世界项目笔记
//! - `reference.md`  — 引用来源
//! - `feedback.md`   — 玩家反馈池
//! - `user.md`       — 玩家/操作者档案
//! - `story_plan.md` — 剧情大纲
//! - `.worldbook_index.json` — 世界书标签索引（design.md §13.2）
//!
//! Phase 1 只暴露读写 API；Phase 3 起接入自动摘要与索引更新。

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::persistence::layout::{filenames, WorldPaths};

/// 六个记忆文件的枚举视图。
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct MemoryFiles {
    pub project: String,
    pub reference: String,
    pub feedback: String,
    pub user: String,
    pub story_plan: String,
}

impl MemoryFiles {
    pub fn load(paths: &WorldPaths) -> io::Result<Self> {
        Ok(Self {
            project: read_or_empty(paths.memory_file(filenames::MEM_PROJECT))?,
            reference: read_or_empty(paths.memory_file(filenames::MEM_REFERENCE))?,
            feedback: read_or_empty(paths.memory_file(filenames::MEM_FEEDBACK))?,
            user: read_or_empty(paths.memory_file(filenames::MEM_USER))?,
            story_plan: read_or_empty(paths.memory_file(filenames::MEM_STORY_PLAN))?,
        })
    }

    pub fn save(&self, paths: &WorldPaths) -> io::Result<()> {
        fs::create_dir_all(paths.memory_dir())?;
        fs::write(paths.memory_file(filenames::MEM_PROJECT), &self.project)?;
        fs::write(paths.memory_file(filenames::MEM_REFERENCE), &self.reference)?;
        fs::write(paths.memory_file(filenames::MEM_FEEDBACK), &self.feedback)?;
        fs::write(paths.memory_file(filenames::MEM_USER), &self.user)?;
        fs::write(paths.memory_file(filenames::MEM_STORY_PLAN), &self.story_plan)?;
        Ok(())
    }
}

/// 世界书标签索引（`.worldbook_index.json`）。
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct WorldbookIndex {
    /// 关键词 → 条目 id 列表。
    #[serde(default)]
    pub keys: std::collections::BTreeMap<String, Vec<String>>,
    /// 条目 id → 摘要一句话。
    #[serde(default)]
    pub summaries: std::collections::BTreeMap<String, String>,
}

impl WorldbookIndex {
    pub fn load(paths: &WorldPaths) -> io::Result<Self> {
        let path = paths.memory_file(filenames::MEM_WORLDBOOK_INDEX);
        if !path.exists() {
            return Ok(Self::default());
        }
        let bytes = fs::read(path)?;
        let idx: Self = serde_json::from_slice(&bytes).map_err(io_from_serde)?;
        Ok(idx)
    }

    pub fn save(&self, paths: &WorldPaths) -> io::Result<()> {
        fs::create_dir_all(paths.memory_dir())?;
        let path = paths.memory_file(filenames::MEM_WORLDBOOK_INDEX);
        let bytes = serde_json::to_vec_pretty(self).map_err(io_from_serde)?;
        fs::write(path, bytes)
    }
}

fn read_or_empty(path: impl AsRef<Path>) -> io::Result<String> {
    match fs::read_to_string(path.as_ref()) {
        Ok(s) => Ok(s),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(e),
    }
}

fn io_from_serde(e: serde_json::Error) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e)
}
