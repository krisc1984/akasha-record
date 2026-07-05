//! `narrative` —— 叙事智能层（Phase 4.3）。
//!
//! 该模块只做**决策与组装**，不写具体叙事文本 —— 那是 reply_agent 的活。
//!
//! # 子模块
//! - [`style`] —— `NarrativeStyle` + `style/current.md` I/O（#16）。
//! - [`focus`] —— `FocusStrategy` + 焦点事件选择（#17 #18）。
//! - [`snapshot`] —— `WorldSnapshot` 结构 + 密度优化（#20）。
//! - [`memory`] —— `NarrativeMemory` Resource + 倒排索引（#22）。
//! - [`agent`] —— `NarrativeAgent` 触发时机决策（#21）。

pub mod agent;
pub mod focus;
pub mod memory;
pub mod snapshot;
pub mod style;

pub use agent::{NarrativeAgent, NarrativeTrigger, NarrativeTriggerConfig};
pub use focus::{event_mentions, select_focus, select_focus_indices, FocusStrategy};
pub use memory::{NarrativeMemory, NarrativeRecord, DEFAULT_NARRATIVE_CAPACITY};
pub use snapshot::{SnapshotDensity, WorldSnapshot};
pub use style::{NarrativePacing, NarrativePov, NarrativeStyle, StyleFrontMatter};
