//! Claude Code 后端（feature = `claude-code`）。
//!
//! 与 [`super::opencode`] 类同：通过 `claude` CLI 运行一次会话。默认参数：
//! `claude --print --output-format text`。

use std::path::PathBuf;

use async_trait::async_trait;

use super::backend::{
    AgentInvocation, AgentReply, AgentReplyKind, AgentTransport, BackendError, CodingAgentBackend,
};
use super::subprocess;

pub struct ClaudeCodeBackend {
    pub program: String,
    pub extra_args: Vec<String>,
    pub env: std::collections::BTreeMap<String, String>,
    pub timeout_secs: u64,
}

impl ClaudeCodeBackend {
    pub fn new() -> Self {
        Self {
            program: "claude".to_string(),
            extra_args: vec![
                "--print".to_string(),
                "--output-format".to_string(),
                "text".to_string(),
            ],
            env: Default::default(),
            timeout_secs: 120,
        }
    }
}

impl Default for ClaudeCodeBackend {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl CodingAgentBackend for ClaudeCodeBackend {
    fn kind(&self) -> &'static str {
        "claude-code"
    }
    fn transport(&self) -> AgentTransport {
        AgentTransport::Stdio
    }

    async fn invoke(&self, req: AgentInvocation) -> Result<AgentReply, BackendError> {
        let inbox = req.world_dir.join("inbox");
        tokio::fs::create_dir_all(&inbox).await?;

        // claude CLI 一般接受 prompt 作为末尾位置参数；但为了避免 shell 转义，
        // 这里同时通过 stdin 送入。空 arg 表示"从 stdin 读取"。
        let stdout = subprocess::run_with_prompt_stdin(
            &self.program,
            &self.extra_args,
            &req.world_dir,
            &self.env,
            &req.prompt,
            self.timeout_secs,
        )
        .await?;

        let response_path = inbox.join("response.txt");
        if !stdout.trim().is_empty() {
            tokio::fs::write(&response_path, stdout.as_bytes()).await?;
        }
        let text = tokio::fs::read_to_string(&response_path)
            .await
            .unwrap_or(stdout);

        Ok(AgentReply {
            id: req.id,
            kind: AgentReplyKind::Success,
            text,
            produced_files: vec![PathBuf::from("inbox/response.txt")],
        })
    }
}
