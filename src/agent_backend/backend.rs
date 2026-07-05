//! Coding Agent 抽象 trait 与共用数据类型（design.md §11.1）。

use std::path::PathBuf;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// 一次 Agent 调用请求。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentInvocation {
    /// 请求 id，用于日志与去重。
    pub id: String,
    /// 世界目录（Agent 的工作目录）。
    pub world_dir: PathBuf,
    /// 用户/系统 prompt。对 reply_agent 是玩家输入；对 editor_agent 是补丁指令。
    pub prompt: String,
    /// 可选附件：文件路径或引用，backend 决定如何注入。
    #[serde(default)]
    pub attachments: Vec<PathBuf>,
    /// 期望产物路径（例如 `inbox/response.txt`）。仅作为 hint。
    #[serde(default)]
    pub expected_outputs: Vec<PathBuf>,
}

/// 一次 Agent 调用回执。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentReply {
    pub id: String,
    pub kind: AgentReplyKind,
    /// 主输出文本（reply_agent 返回叙事；editor_agent 返回汇总日志）。
    pub text: String,
    /// 被 backend 写入的产物文件列表（相对世界目录）。
    #[serde(default)]
    pub produced_files: Vec<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentReplyKind {
    Success,
    PartialWithWarnings,
    Aborted,
}

/// 后端与 Agent 之间的传输通道类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentTransport {
    /// 通过 stdio 与子进程通信。
    Stdio,
    /// 通过监听 `inbox/` 目录的产物文件。
    FileWatch,
    /// 直接命中内存后端（Mock）。
    InMemory,
    /// 通过网络（MCP / OpenAI-like API）。
    Network,
}

/// Coding Agent 抽象 —— 所有实现必须是 `Send + Sync`，可跨线程 spawn。
#[async_trait]
pub trait CodingAgentBackend: Send + Sync {
    /// 后端标识（`mock` / `opencode` / `claude-code` / `aider` / `mcp` / `raw-llm`）。
    fn kind(&self) -> &'static str;

    /// 该后端使用的传输通道。
    fn transport(&self) -> AgentTransport;

    /// 阻塞等待一次调用完成。具体后端负责将结果落盘到 `world_dir` 内的约定
    /// 路径（如 `inbox/response.txt`），并通过返回值提供快速摘要。
    async fn invoke(&self, req: AgentInvocation) -> Result<AgentReply, BackendError>;
}

#[derive(Debug, Error)]
pub enum BackendError {
    #[error("后端 IO 错误：{0}")]
    Io(#[from] std::io::Error),
    #[error("后端进程退出码非零：{0}")]
    ExitStatus(i32),
    #[error("后端超时（{0}s）")]
    Timeout(u64),
    #[error("后端返回内容格式非法：{0}")]
    BadOutput(String),
    #[error("功能未启用（feature = \"{0}\"）")]
    FeatureDisabled(&'static str),
    #[error("其它：{0}")]
    Other(String),
}
