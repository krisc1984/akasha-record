//! `lore` — 结构化设定资料库（design.md §10 / Phase 3.5）。
//!
//! # 模块结构
//!
//! - [`entry`] — [`LoreEntry`] 与其枚举（`LoreType` / `LoreImportance` /
//!   `LoreLoadMode`）
//! - [`index`] — [`LoreIndex`] 倒排索引
//! - [`store`] — [`LoreStore`] Bevy Resource + `lore/items.json` 持久化
//!
//! # 与其它模块的关系
//!
//! ```text
//!   worldbook/*.json   ── SillyTavern 兼容层（磁盘契约）
//!         │
//!         ▼  LoreEntry::from_worldbook
//!   lore/items.json    ── 引擎运行时权威（本模块）
//!         │
//!         ▼  Bevy Resource<LoreStore>
//!   ECS 上下文注入（Phase 4+）
//! ```
//!
//! Phase 3.5 的 #33/#34/#35 需要 Phase 4 的 ECS 实体骨架（`Character` /
//! `Location` 等），本次尚未接入 —— 见 tasks.md。

pub mod entry;
pub mod index;
pub mod store;

pub use entry::{LoreEntry, LoreId, LoreImportance, LoreLoadMode, LoreType};
pub use index::LoreIndex;
pub use store::{
    hydrate_from_world, LoreStore, LoreStoreError, DEFAULT_RESIDENT_BUDGET,
    LORE_ITEMS_SCHEMA_VERSION,
};
