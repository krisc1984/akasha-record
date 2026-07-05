//! `mvu` — MagVarUpdate 变量系统（design.md §13.3）
//!
//! MVU 是一套桥接 Coding Agent 输出与 ECS 状态的补丁协议：
//! - Agent 在回复末尾输出 `<UpdateVariable><JSONPatch>` XML 块；
//! - `MvuParser` 解析出结构化的 [`MvuPatch`]；
//! - `MvuStore` 承载当前变量树；
//! - `mvu_to_causal_bridge` System 将补丁转换为 ECS 事件（Phase 4）。
//!
//! 除标准 RFC 6902 op 之外，额外支持两个扩展：
//! - `delta` —— 对数值做增量（`+5`、`-3`、`+=1.5`）
//! - `insert` —— 向数组任意位置插入元素

pub mod parser;
pub mod patch;
pub mod store;

pub use parser::MvuParser;
pub use patch::{MvuOp, MvuPatch};
pub use store::MvuStore;
