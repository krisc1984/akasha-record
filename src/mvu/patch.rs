//! MVU 补丁数据结构。

use serde::{Deserialize, Serialize};

/// 一条 MVU 操作。字段名保持 RFC 6902 风格；`delta` / `insert` 是扩展 op。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", tag = "op")]
pub enum MvuOp {
    Add { path: String, value: serde_json::Value },
    Remove { path: String },
    Replace { path: String, value: serde_json::Value },
    Move { path: String, from: String },
    Copy { path: String, from: String },
    Test { path: String, value: serde_json::Value },
    /// 扩展：`delta` —— 对 `path` 处的数值做加减（`+`、`-`、纯数字表示加）。
    Delta { path: String, value: serde_json::Value },
    /// 扩展：`insert` —— 向 `path`（数组）指定 `index` 插入 `value`。
    Insert { path: String, index: usize, value: serde_json::Value },
}

/// 一个 MVU 补丁 = 若干 op 的有序集合，源于一次 Agent 回复。
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct MvuPatch {
    #[serde(default)]
    pub source: String,       // "reply_agent" / "editor_agent" / "manual"
    #[serde(default)]
    pub ops: Vec<MvuOp>,
}

impl MvuPatch {
    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }
}
