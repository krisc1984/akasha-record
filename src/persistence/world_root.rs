//! `world_root` — 一次性加载/保存一整个世界目录。
//!
//! [`WorldRoot`] 聚合 [`WorldMeta`]、[`CharacterCardV2`]、`Vec<WorldbookEntry>`、
//! [`ChatLog`] 以及可选 [`WorldSnapshot`]，方便 UI 层与 ECS 层以整体的方式访问。

use std::fs;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::{
    card::{CardError, CharacterCardV2},
    chat_log::{ChatLog, ChatLogError},
    layout::WorldPaths,
    meta::{WorldMeta, WorldMetaError},
    snapshot::WorldSnapshot,
    worldbook::{Worldbook, WorldbookEntry, WorldbookError},
};

/// 完整世界的运行时视图。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldRoot {
    pub meta: WorldMeta,
    pub card: CharacterCardV2,
    pub worldbook: Vec<WorldbookEntry>,
    pub chat_log: ChatLog,
    #[serde(default)]
    pub snapshot: WorldSnapshot,
}

impl WorldRoot {
    /// 从世界目录一次性加载所有资产。
    /// 若某个可选文件缺失，会退化为该结构体的 `Default` 值（`chat_log`、`snapshot`）。
    pub fn load(paths: &WorldPaths) -> Result<Self, WorldRootError> {
        let meta = WorldMeta::load(paths)?;
        let card = if paths.card().exists() {
            CharacterCardV2::load(paths)?
        } else {
            CharacterCardV2::empty(&meta.name)
        };
        let worldbook = Worldbook::new(paths)
            .list()?
            .into_iter()
            .map(|(_, e)| e)
            .collect();
        let chat_log = ChatLog::load(paths)?;
        let snapshot = if paths.snapshot().exists() {
            let bytes = fs::read(paths.snapshot())?;
            serde_json::from_slice::<WorldSnapshot>(&bytes)?
        } else {
            WorldSnapshot::default()
        };
        Ok(Self {
            meta,
            card,
            worldbook,
            chat_log,
            snapshot,
        })
    }

    /// 保存除 `chat_log`（已按需追加）之外的资产。
    ///
    /// 这样调用者可以在游戏循环中频繁 `save()` 而不影响持续追加的对话日志。
    pub fn save_static(&self, paths: &WorldPaths) -> Result<(), WorldRootError> {
        paths.ensure_dirs()?;
        self.meta.save(paths)?;
        self.card.save(paths)?;

        // 世界书：整体重写（覆盖式 —— Phase 1 简单实现）
        let dir = paths.worldbook_dir();
        // 先清空老的 .json（保留其它文件如 README）
        if dir.exists() {
            for dirent in fs::read_dir(&dir)? {
                let dirent = dirent?;
                let p = dirent.path();
                if p.extension().and_then(|s| s.to_str()) == Some("json") {
                    fs::remove_file(p)?;
                }
            }
        }
        let book = Worldbook::new(paths);
        for (i, entry) in self.worldbook.iter().enumerate() {
            book.save_indexed((i + 1) as u32, entry)?;
        }

        // snapshot：仅当有实际内容时写入
        if self.snapshot.is_meaningful() {
            let json = serde_json::to_vec_pretty(&self.snapshot)?;
            let path = paths.snapshot();
            let tmp = path.with_extension("json.tmp");
            fs::write(&tmp, json)?;
            fs::rename(&tmp, path)?;
        }
        Ok(())
    }

    /// 保存全部（含 chat_log）。
    pub fn save_all(&self, paths: &WorldPaths) -> Result<(), WorldRootError> {
        self.save_static(paths)?;
        self.chat_log.save(paths)?;
        Ok(())
    }

    /// 新建一个"空世界"：仅有 meta 与空白 card。
    pub fn empty(id: impl Into<String>, name: impl Into<String>) -> Self {
        let meta = WorldMeta::new(id, name);
        let card = CharacterCardV2::empty(&meta.name);
        Self {
            meta,
            card,
            worldbook: Vec::new(),
            chat_log: ChatLog::default(),
            snapshot: WorldSnapshot::default(),
        }
    }
}

#[derive(Debug, Error)]
pub enum WorldRootError {
    #[error(transparent)]
    Meta(#[from] WorldMetaError),
    #[error(transparent)]
    Card(#[from] CardError),
    #[error(transparent)]
    Worldbook(#[from] WorldbookError),
    #[error(transparent)]
    ChatLog(#[from] ChatLogError),
    #[error("snapshot I/O 失败：{0}")]
    Io(#[from] std::io::Error),
    #[error("snapshot 序列化失败：{0}")]
    Serde(#[from] serde_json::Error),
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn save_and_load_roundtrip() {
        let dir = tempdir().unwrap();
        let paths = WorldPaths::new(dir.path());
        paths.ensure_dirs().unwrap();

        let mut root = WorldRoot::empty("w-1", "测试");
        root.card.data.description = "银发少女".into();
        root.worldbook.push(WorldbookEntry {
            uid: "a".into(),
            keys: vec!["Arcadia".into()],
            content: "浮空之城".into(),
            ..Default::default()
        });
        root.worldbook.push(WorldbookEntry {
            uid: "b".into(),
            keys: vec!["Mana Well".into()],
            content: "魔力之井".into(),
            ..Default::default()
        });
        root.chat_log
            .push(super::super::ChatLogEntry::new("system", "system", "开始"));
        root.save_all(&paths).unwrap();

        let round = WorldRoot::load(&paths).unwrap();
        assert_eq!(round.meta.id, "w-1");
        assert_eq!(round.card.data.description, "银发少女");
        assert_eq!(round.worldbook.len(), 2);
        assert_eq!(round.worldbook[0].keys[0], "Arcadia");
        assert_eq!(round.chat_log.len(), 1);
    }

    #[test]
    fn worldbook_overwrite_removes_stale_entries() {
        let dir = tempdir().unwrap();
        let paths = WorldPaths::new(dir.path());
        paths.ensure_dirs().unwrap();

        let mut root = WorldRoot::empty("w-2", "测试");
        root.worldbook.push(WorldbookEntry {
            uid: "a".into(),
            keys: vec!["A".into()],
            ..Default::default()
        });
        root.worldbook.push(WorldbookEntry {
            uid: "b".into(),
            keys: vec!["B".into()],
            ..Default::default()
        });
        root.save_all(&paths).unwrap();

        root.worldbook.clear();
        root.worldbook.push(WorldbookEntry {
            uid: "c".into(),
            keys: vec!["C".into()],
            ..Default::default()
        });
        root.save_all(&paths).unwrap();

        let round = WorldRoot::load(&paths).unwrap();
        assert_eq!(round.worldbook.len(), 1);
        assert_eq!(round.worldbook[0].keys[0], "C");
    }
}
