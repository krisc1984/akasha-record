//! `chat_log` — 追加式 `chat_log.json`（design.md §12.4）
//!
//! Phase 1 采用最小 schema：顶层是数组，每条 entry 一行对话/事件。整份文件
//! 每次追加时原子重写，够简单也够安全；后续 Phase 会引入分片与压缩。

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::layout::WorldPaths;

/// 一条聊天/事件日志。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatLogEntry {
    /// RFC3339 时间戳。
    pub ts: String,
    /// 说话者标识（`"player"` / `"reply_agent"` / `"system"` / `<npc_name>`）。
    pub actor: String,
    /// 事件类型（`"narration"` / `"dialogue"` / `"system"` / `"choice"`）。
    pub kind: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl ChatLogEntry {
    pub fn new(actor: impl Into<String>, kind: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            ts: chrono::Utc::now().to_rfc3339(),
            actor: actor.into(),
            kind: kind.into(),
            text: text.into(),
            extra: Default::default(),
        }
    }
}

/// 顶层容器 —— 允许未来扩展元数据字段而不破坏数组结构。
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct ChatLog {
    #[serde(default)]
    pub entries: Vec<ChatLogEntry>,
}

impl ChatLog {
    /// 读取 `<world>/chat_log.json`。文件不存在时返回空 log。
    pub fn load(paths: &WorldPaths) -> Result<Self, ChatLogError> {
        Self::load_from(paths.chat_log())
    }

    pub fn load_from(path: impl AsRef<Path>) -> Result<Self, ChatLogError> {
        let path = path.as_ref();
        if !path.exists() {
            return Ok(Self::default());
        }
        let bytes = fs::read(path)?;
        // 兼容两种历史形态：
        //   1. 直接是 [entry, entry, ...]
        //   2. { "entries": [...] }
        if let Ok(entries) = serde_json::from_slice::<Vec<ChatLogEntry>>(&bytes) {
            return Ok(Self { entries });
        }
        let log: Self = serde_json::from_slice(&bytes)?;
        Ok(log)
    }

    pub fn save(&self, paths: &WorldPaths) -> Result<(), ChatLogError> {
        paths.ensure_dirs()?;
        self.save_to(paths.chat_log())
    }

    pub fn save_to(&self, path: impl AsRef<Path>) -> Result<(), ChatLogError> {
        let path = path.as_ref();
        let json = serde_json::to_vec_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    /// 追加一条日志到内存 log。
    pub fn push(&mut self, entry: ChatLogEntry) {
        self.entries.push(entry);
    }

    /// 追加并立即持久化 —— 便于 System 循环内单次调用即完成落盘。
    pub fn append_and_save(
        &mut self,
        paths: &WorldPaths,
        entry: ChatLogEntry,
    ) -> Result<(), ChatLogError> {
        self.push(entry);
        self.save(paths)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[derive(Debug, Error)]
pub enum ChatLogError {
    #[error("chat_log.json I/O 失败：{0}")]
    Io(#[from] io::Error),
    #[error("chat_log.json 序列化/反序列化失败：{0}")]
    Serde(#[from] serde_json::Error),
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn append_and_replay() {
        let dir = tempdir().unwrap();
        let paths = WorldPaths::new(dir.path());
        paths.ensure_dirs().unwrap();

        let mut log = ChatLog::load(&paths).unwrap();
        assert!(log.is_empty());

        log.append_and_save(&paths, ChatLogEntry::new("player", "dialogue", "你好。"))
            .unwrap();
        log.append_and_save(
            &paths,
            ChatLogEntry::new("reply_agent", "narration", "夜风吹过。"),
        )
        .unwrap();

        let replay = ChatLog::load(&paths).unwrap();
        assert_eq!(replay.len(), 2);
        assert_eq!(replay.entries[0].actor, "player");
        assert_eq!(replay.entries[1].text, "夜风吹过。");
    }

    #[test]
    fn compat_bare_array() {
        let dir = tempdir().unwrap();
        let paths = WorldPaths::new(dir.path());
        paths.ensure_dirs().unwrap();
        let bare = serde_json::json!([
            {"ts": "2026-01-01T00:00:00Z", "actor": "system", "kind": "system", "text": "开始"}
        ]);
        std::fs::write(paths.chat_log(), serde_json::to_vec(&bare).unwrap()).unwrap();

        let log = ChatLog::load(&paths).unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(log.entries[0].actor, "system");
    }
}
