//! `agent_backend` — Coding Agent 编排层（design.md §11 / §7.4）
//!
//! # Wasm 兼容性
//!
//! 浏览器没有 `tokio::process`、本地 `notify` 文件系统、CLI 调用环境，
//! 因此 desktop-only 后端（`opencode / claude-code / aider / mcp`）在
//! wasm 构建里整体被排除。`raw-llm` 也是 desktop-only（用 `reqwest`），
//! 后续可在 wasm 下用 `gloo-net` 写一份等价实现。
//!
//! Wasm 下能用的后端仅 `mock-agent`（也是默认），且 `MockAgent` 在 wasm
//! 下只把响应放进内存，不写 `inbox/`。

pub mod backend;
pub mod config;
pub mod factory;
pub mod pool;

// ── 进程子进程后端（tokio::process）—— desktop only ──
#[cfg(not(target_arch = "wasm32"))]
pub mod subprocess;

#[cfg(all(feature = "mock-agent", not(target_arch = "wasm32")))]
pub mod mock;

#[cfg(all(feature = "opencode", not(target_arch = "wasm32")))]
pub mod opencode;

#[cfg(all(feature = "claude-code", not(target_arch = "wasm32")))]
pub mod claude_code;

#[cfg(all(feature = "aider", not(target_arch = "wasm32")))]
pub mod aider;

#[cfg(all(feature = "mcp", not(target_arch = "wasm32")))]
pub mod mcp;

#[cfg(all(feature = "raw-llm", not(target_arch = "wasm32")))]
pub mod raw_llm;

pub use backend::{
    AgentInvocation, AgentReply, AgentReplyKind, AgentTransport, BackendError, CodingAgentBackend,
};
pub use config::{AgentRole, AgentSpawnConfig};
pub use factory::spawn_backend;
pub use pool::AgentPool;
