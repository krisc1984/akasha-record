//! `persistence` — 世界目录与 JSON 持久化（design.md §12）
//!
//! 每个世界都是一个自包含目录：
//!
//! ```text
//! worlds/<world_id>/
//!   world.json                  # WorldMeta：名称、种子、AGENTS.md 指针
//!   AGENTS.md                   # Coding Agent 操作契约
//!   card.json                   # 主视角角色卡（chara_card_v2 兼容）
//!   persona.json                # 玩家 Persona（仅当角色卡含 `{{user}}` 时自动创建）
//!   worldbook/                  # 世界书条目（每个条目一个 JSON）
//!     0001-<slug>.json
//!   chat_log.json               # 追加式对话/事件日志
//!   snapshot.json               # 定期 ECS 快照（增量重放）
//!   memory/                     # 六个 Markdown 记忆文件
//!     project.md
//!     reference.md
//!     feedback.md
//!     user.md
//!     story_plan.md
//!     .worldbook_index.json
//!   inbox/                      # Coding Agent 产物落盘目录
//!     response.txt              # reply_agent 最新回复
//!     pending_lore.jsonl        # editor_agent 待摄取的世界书条目
//! ```

pub mod card;
pub mod chat_log;
pub mod layout;
pub mod meta;
pub mod persona;
pub mod snapshot;
pub mod world_root;
pub mod worldbook;

pub use card::{CardError, CharacterCardV2};
pub use chat_log::{ChatLog, ChatLogEntry, ChatLogError};
pub use layout::WorldPaths;
pub use meta::{WorldMeta, WorldMetaError};
pub use persona::{Persona, PersonaError};
pub use snapshot::WorldSnapshot;
pub use world_root::{WorldRoot, WorldRootError};
pub use worldbook::{Worldbook, WorldbookEntry, WorldbookError};
