//! `layout` — 世界目录布局与路径解析
//!
//! 常量与工具函数集中在此，其它子模块只应通过 [`WorldPaths`] 访问文件位置，
//! 便于将来做多平台适配（例如 iOS 沙盒下改写根目录）。

use std::path::{Path, PathBuf};

/// 世界根目录下的固定文件名。
pub mod filenames {
    pub const WORLD_META: &str = "world.json";
    pub const AGENTS_MD: &str = "AGENTS.md";
    pub const CARD: &str = "card.json";
    pub const PERSONA: &str = "persona.json";
    pub const CHAT_LOG: &str = "chat_log.json";
    pub const SNAPSHOT: &str = "snapshot.json";
    pub const WORLDBOOK_DIR: &str = "worldbook";
    pub const MEMORY_DIR: &str = "memory";
    pub const INBOX_DIR: &str = "inbox";
    pub const INBOX_RESPONSE: &str = "response.txt";
    pub const INBOX_PENDING_LORE: &str = "pending_lore.jsonl";
    pub const LORE_DIR: &str = "lore";
    pub const LORE_ITEMS: &str = "items.json";

    /// 叙事风格目录：`style/current.md` 是 reply_agent 读取的当前风格。
    pub const STYLE_DIR: &str = "style";
    pub const STYLE_CURRENT: &str = "current.md";

    pub const MEM_PROJECT: &str = "project.md";
    pub const MEM_REFERENCE: &str = "reference.md";
    pub const MEM_FEEDBACK: &str = "feedback.md";
    pub const MEM_USER: &str = "user.md";
    pub const MEM_STORY_PLAN: &str = "story_plan.md";
    pub const MEM_WORLDBOOK_INDEX: &str = ".worldbook_index.json";
}

/// 一个世界目录的路径解析器 —— 所有 I/O 应通过此结构获取路径。
#[derive(Debug, Clone)]
pub struct WorldPaths {
    root: PathBuf,
}

impl WorldPaths {
    /// 从任意 `impl AsRef<Path>` 构造。不校验目录是否存在（由调用方决定）。
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().to_path_buf(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn world_meta(&self) -> PathBuf {
        self.root.join(filenames::WORLD_META)
    }

    pub fn agents_md(&self) -> PathBuf {
        self.root.join(filenames::AGENTS_MD)
    }

    pub fn card(&self) -> PathBuf {
        self.root.join(filenames::CARD)
    }

    /// 玩家 Persona 存放位置。仅在角色卡含 `{{user}}` 占位符时才会被创建。
    pub fn persona(&self) -> PathBuf {
        self.root.join(filenames::PERSONA)
    }

    pub fn chat_log(&self) -> PathBuf {
        self.root.join(filenames::CHAT_LOG)
    }

    pub fn snapshot(&self) -> PathBuf {
        self.root.join(filenames::SNAPSHOT)
    }

    pub fn worldbook_dir(&self) -> PathBuf {
        self.root.join(filenames::WORLDBOOK_DIR)
    }

    pub fn worldbook_entry(&self, id: &str) -> PathBuf {
        self.worldbook_dir().join(format!("{id}.json"))
    }

    pub fn memory_dir(&self) -> PathBuf {
        self.root.join(filenames::MEMORY_DIR)
    }

    pub fn memory_file(&self, name: &str) -> PathBuf {
        self.memory_dir().join(name)
    }

    pub fn inbox_dir(&self) -> PathBuf {
        self.root.join(filenames::INBOX_DIR)
    }

    pub fn inbox_response(&self) -> PathBuf {
        self.inbox_dir().join(filenames::INBOX_RESPONSE)
    }

    pub fn inbox_pending_lore(&self) -> PathBuf {
        self.inbox_dir().join(filenames::INBOX_PENDING_LORE)
    }

    /// `<world>/lore/` —— 结构化设定资料（Phase 3.5 LoreStore 落盘处）。
    pub fn lore_dir(&self) -> PathBuf {
        self.root.join(filenames::LORE_DIR)
    }

    /// `<world>/lore/items.json` —— LoreStore 的持久化主文件。
    pub fn lore_items(&self) -> PathBuf {
        self.lore_dir().join(filenames::LORE_ITEMS)
    }

    /// `<world>/style/` —— 叙事风格目录。
    pub fn style_dir(&self) -> PathBuf {
        self.root.join(filenames::STYLE_DIR)
    }

    /// `<world>/style/current.md` —— 当前叙事风格。
    pub fn style_current(&self) -> PathBuf {
        self.style_dir().join(filenames::STYLE_CURRENT)
    }

    /// 确保世界目录结构存在（幂等）。
    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        for dir in [
            self.root.as_path(),
            &self.worldbook_dir(),
            &self.memory_dir(),
            &self.inbox_dir(),
            &self.lore_dir(),
            &self.style_dir(),
        ] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_join_expected_names() {
        let p = WorldPaths::new("/tmp/w");
        assert!(p.world_meta().ends_with("world.json"));
        assert!(p.card().ends_with("card.json"));
        assert!(p.worldbook_entry("0001-arcadia").ends_with("0001-arcadia.json"));
        assert!(p.memory_file("project.md").ends_with("project.md"));
        assert!(p.inbox_response().ends_with("response.txt"));
    }
}
