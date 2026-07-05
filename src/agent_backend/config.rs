//! Agent spawn / role 配置（design.md §11.2）

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Agent 在双 Agent 模型中的角色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentRole {
    /// 面向玩家的对话/叙事生成 Agent（默认监听 4096 端口）。
    Reply,
    /// 元数据/世界书编辑 Agent。
    Editor,
    /// 单一 Agent 模式（reply + editor 合一），仅 Mock 常用。
    Combined,
}

/// spawn 一个 Coding Agent 后端所需的配置。
///
/// 具体后端不会消费所有字段（例如 Mock 后端只用 `role` 与 `world_dir`），
/// 但保留统一的结构使 `AgentPool` 可以对所有后端一视同仁。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentSpawnConfig {
    pub role: AgentRole,
    pub kind: String,             // "mock" / "opencode" / ...
    pub world_dir: PathBuf,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub extra_args: Vec<String>,
    #[serde(default)]
    pub env: std::collections::BTreeMap<String, String>,
    /// 超时（秒）。0 表示不限。
    #[serde(default = "default_timeout")]
    pub timeout_secs: u64,
}

fn default_timeout() -> u64 {
    120
}

impl AgentSpawnConfig {
    pub fn mock(role: AgentRole, world_dir: impl Into<PathBuf>) -> Self {
        Self {
            role,
            kind: "mock".to_string(),
            world_dir: world_dir.into(),
            port: None,
            extra_args: Vec::new(),
            env: Default::default(),
            timeout_secs: default_timeout(),
        }
    }
}
