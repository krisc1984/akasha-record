//! WorldSnapshot 语义层 re-export（真正的实现在 `crate::persistence::snapshot`）。
//!
//! Phase 4.3 #20 的密度优化逻辑与结构定义都在 `persistence::snapshot` 里，
//! 因为它属于世界目录级 I/O。此处只做导出，方便叙事层调用。

pub use crate::persistence::snapshot::{SnapshotDensity, WorldSnapshot};
