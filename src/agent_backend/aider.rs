//! Aider 后端（feature = `aider`）。
//!
//! Aider 是一个开源的 pair-programming CLI，同样能读取 `AGENTS.md` 并操作
//! 世界目录里的文件。这里以 `aider --message` 模式调用。

use std::path::PathBuf;

use async_trait::async_trait;

use super::backend::{
    AgentInvocation, AgentReply, AgentReplyKind, AgentTransport, BackendError, CodingAgentBackend,
};
use super::subprocess;

pub struct AiderBackend {
    pub program: String,
    pub extra_args: Vec<String>,
    pub env: std::collections::BTreeMap<String, String>,
    pub timeout_secs: u64,
}

impl AiderBackend {
    pub fn new() -> Self {
        Self {
            program: "aider".to_string(),
            extra_args: vec!["--yes".to_string(), "--no-auto-commits".to_string()],
            env: Default::default(),
            timeout_secs: 180,
        }
    }
}

impl Default for AiderBackend {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl CodingAgentBackend for AiderBackend {
    fn kind(&self) -> &'static str {
        "aider"
    }
    fn transport(&self) -> AgentTransport {
        AgentTransport::Stdio
    }

    async fn invoke(&self, req: AgentInvocation) -> Result<AgentReply, BackendError> {
        let inbox = req.world_dir.join("inbox");
        tokio::fs::create_dir_all(&inbox).await?;

        // aider 支持通过 `--message` 传入单次提示，这里改用 stdin 让 prompt
        // 可以跨行且免于 shell 转义。
        let mut args = self.extra_args.clone();
        args.push("--message".to_string());
        args.push("-".to_string()); // 让 aider 从 stdin 读

        let stdout = subprocess::run_with_prompt_stdin(
            &self.program,
            &args,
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
