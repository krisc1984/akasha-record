//! MCP 后端占位（feature = `mcp`）。
//!
//! 目标：将本地任意 MCP server（Model Context Protocol）当作 Coding Agent
//! 使用 —— 通过 stdio 或 websocket 协商工具集，让 server 端读写世界目录。
//!
//! Phase 2 不实现完整协议，返回 [`BackendError::FeatureDisabled`] 提示
//! 该后端尚未完成；框架接口已就位，Phase 5+ 会补充真实协议实现。

use async_trait::async_trait;

use super::backend::{
    AgentInvocation, AgentReply, AgentTransport, BackendError, CodingAgentBackend,
};

pub struct McpBackend {
    pub endpoint: String,
}

impl McpBackend {
    pub fn new(endpoint: impl Into<String>) -> Self {
        Self {
            endpoint: endpoint.into(),
        }
    }
}

#[async_trait]
impl CodingAgentBackend for McpBackend {
    fn kind(&self) -> &'static str {
        "mcp"
    }

    fn transport(&self) -> AgentTransport {
        AgentTransport::Network
    }

    async fn invoke(&self, _req: AgentInvocation) -> Result<AgentReply, BackendError> {
        Err(BackendError::FeatureDisabled("mcp"))
    }
}
