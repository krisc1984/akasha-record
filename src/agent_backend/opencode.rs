//! OpenCode Coding Agent 后端（feature = `opencode`）。
//!
//! 通过启动 `opencode run` CLI，将玩家 prompt 通过 stdin 发送，
//! 由 OpenCode 按 `AGENTS.md` 规则处理并把回复写入 `inbox/response.txt`。
//!
//! Phase 2 采用最保守的调用形式；后续可切换到长期驻留的 `opencode serve` 端口。

use std::path::PathBuf;

use async_trait::async_trait;

use super::backend::{
    AgentInvocation, AgentReply, AgentReplyKind, AgentTransport, BackendError, CodingAgentBackend,
};
use super::subprocess;

/// OpenCode CLI 后端配置。
pub struct OpenCodeBackend {
    pub program: String,
    pub extra_args: Vec<String>,
    pub env: std::collections::BTreeMap<String, String>,
    pub timeout_secs: u64,
}

impl OpenCodeBackend {
    pub fn new() -> Self {
        Self {
            program: "opencode".to_string(),
            extra_args: vec!["run".to_string()],
            env: Default::default(),
            timeout_secs: 120,
        }
    }

    pub fn with_program(mut self, p: impl Into<String>) -> Self {
        self.program = p.into();
        self
    }
}

impl Default for OpenCodeBackend {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl CodingAgentBackend for OpenCodeBackend {
    fn kind(&self) -> &'static str {
        "opencode"
    }

    fn transport(&self) -> AgentTransport {
        AgentTransport::Stdio
    }

    async fn invoke(&self, req: AgentInvocation) -> Result<AgentReply, BackendError> {
        // 确保 inbox/ 存在
        let inbox = req.world_dir.join("inbox");
        tokio::fs::create_dir_all(&inbox).await?;

        // 通过 stdin 送入 prompt
        let stdout = subprocess::run_with_prompt_stdin(
            &self.program,
            &self.extra_args,
            &req.world_dir,
            &self.env,
            &req.prompt,
            self.timeout_secs,
        )
        .await?;

        // OpenCode 会自己写 inbox/response.txt；但如果 CLI 只从 stdout 输出，
        // 我们也把 stdout 兜底写回文件，保证 ingest 层能观察到。
        let response_path = inbox.join("response.txt");
        if !response_path.exists() && !stdout.trim().is_empty() {
            tokio::fs::write(&response_path, stdout.as_bytes()).await?;
        }

        let text = match tokio::fs::read_to_string(&response_path).await {
            Ok(s) => s,
            Err(_) => stdout.clone(),
        };

        Ok(AgentReply {
            id: req.id,
            kind: AgentReplyKind::Success,
            text,
            produced_files: vec![PathBuf::from("inbox/response.txt")],
        })
    }
}
