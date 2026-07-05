//! Raw-LLM 后端（feature = `raw-llm`）—— 退化路径：直接 HTTP 调 OpenAI 兼容 API。
//!
//! 该后端**不**是"Coding Agent"，它没有工具调用能力，只是把 `AGENTS.md`
//! 和 `chat_log.json` 的最近若干条拼成 prompt，然后请求补全并把结果写入
//! `inbox/response.txt`。适用于：
//! - 用户没有安装任何 Coding Agent CLI；
//! - 快速验证世界设定是否合理。

use std::path::PathBuf;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use super::backend::{
    AgentInvocation, AgentReply, AgentReplyKind, AgentTransport, BackendError, CodingAgentBackend,
};

pub struct RawLlmBackend {
    pub endpoint: String,   // 例如 "https://api.openai.com/v1/chat/completions"
    pub api_key: String,
    pub model: String,      // 例如 "gpt-4o-mini"
    pub timeout_secs: u64,
}

impl RawLlmBackend {
    pub fn openai(api_key: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            endpoint: "https://api.openai.com/v1/chat/completions".to_string(),
            api_key: api_key.into(),
            model: model.into(),
            timeout_secs: 120,
        }
    }
}

#[derive(Serialize)]
struct ChatMessage<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: Vec<ChatMessage<'a>>,
}

#[derive(Deserialize)]
struct ChatChoice {
    message: ChatMessageOwned,
}

#[derive(Deserialize)]
struct ChatMessageOwned {
    content: String,
}

#[derive(Deserialize)]
struct ChatResponse {
    choices: Vec<ChatChoice>,
}

#[async_trait]
impl CodingAgentBackend for RawLlmBackend {
    fn kind(&self) -> &'static str {
        "raw-llm"
    }

    fn transport(&self) -> AgentTransport {
        AgentTransport::Network
    }

    async fn invoke(&self, req: AgentInvocation) -> Result<AgentReply, BackendError> {
        let inbox = req.world_dir.join("inbox");
        tokio::fs::create_dir_all(&inbox).await?;

        // 读取 AGENTS.md 作为 system
        let agents_md_path = req.world_dir.join("AGENTS.md");
        let system = tokio::fs::read_to_string(&agents_md_path).await.ok();

        let mut messages: Vec<ChatMessage> = Vec::new();
        if let Some(ref s) = system {
            messages.push(ChatMessage {
                role: "system",
                content: s,
            });
        }
        messages.push(ChatMessage {
            role: "user",
            content: &req.prompt,
        });

        let body = ChatRequest {
            model: &self.model,
            messages,
        };

        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(self.timeout_secs))
            .build()
            .map_err(|e| BackendError::Other(e.to_string()))?;

        let resp = client
            .post(&self.endpoint)
            .bearer_auth(&self.api_key)
            .json(&body)
            .send()
            .await
            .map_err(|e| BackendError::Other(e.to_string()))?;

        if !resp.status().is_success() {
            return Err(BackendError::Other(format!(
                "raw-llm HTTP {}",
                resp.status()
            )));
        }

        let parsed: ChatResponse = resp
            .json()
            .await
            .map_err(|e| BackendError::BadOutput(e.to_string()))?;
        let text = parsed
            .choices
            .into_iter()
            .next()
            .map(|c| c.message.content)
            .unwrap_or_default();

        let response_path = inbox.join("response.txt");
        tokio::fs::write(&response_path, text.as_bytes()).await?;

        Ok(AgentReply {
            id: req.id,
            kind: AgentReplyKind::Success,
            text,
            produced_files: vec![PathBuf::from("inbox/response.txt")],
        })
    }
}
