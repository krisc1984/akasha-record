//! Mock Coding Agent —— 用于离线开发与自动化测试（feature = `mock-agent`）。
//!
//! - reply_agent：将输入 prompt 简单回声并写入 `inbox/response.txt`；
//! - editor_agent：将 prompt 作为一行 JSON 追加到 `inbox/pending_lore.jsonl`。
//!
//! 该 backend 是 [`CodingAgentBackend`] 的最小实现，用来在没有真实
//! Coding Agent CLI 的环境中打通整条流水线。

use std::path::PathBuf;

use async_trait::async_trait;
use tokio::io::AsyncWriteExt;

use super::backend::{
    AgentInvocation, AgentReply, AgentReplyKind, AgentTransport, BackendError, CodingAgentBackend,
};
use super::config::AgentRole;

/// 内存/文件混合的 Mock 后端。
pub struct MockAgent {
    role: AgentRole,
}

impl MockAgent {
    pub fn new(role: AgentRole) -> Self {
        Self { role }
    }

    async fn write_reply(&self, req: &AgentInvocation) -> Result<PathBuf, BackendError> {
        let inbox = req.world_dir.join("inbox");
        tokio::fs::create_dir_all(&inbox).await?;
        let file = inbox.join("response.txt");
        let mut f = tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&file)
            .await?;

        // 若 prompt 含 <CharacterEvaluate>，则模拟一条 CandidateAction 列表 JSON。
        // 否则退化为"回声"，保持既有调用者行为。
        let body = if let Some(payload) = extract_character_evaluate(&req.prompt) {
            build_mock_evaluate_response(&payload)
        } else {
            format!("[mock reply] {}\n", req.prompt.trim())
        };
        f.write_all(body.as_bytes()).await?;
        f.flush().await?;
        Ok(file)
    }

    async fn append_lore(&self, req: &AgentInvocation) -> Result<PathBuf, BackendError> {
        let inbox = req.world_dir.join("inbox");
        tokio::fs::create_dir_all(&inbox).await?;
        let file = inbox.join("pending_lore.jsonl");
        let mut f = tokio::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&file)
            .await?;

        // 若 prompt 内嵌了 expansion_agent 的 <ExpansionRequest>，则模拟一条
        // ExpansionResponse；否则退化到"回声"模式，保持对既有调用者的兼容。
        let line = if let Some(payload) = extract_expansion_request(&req.prompt) {
            build_mock_expansion_response(&payload)
        } else {
            serde_json::json!({
                "id": req.id,
                "prompt": req.prompt,
            })
        };

        let mut s = serde_json::to_string(&line)
            .map_err(|e| BackendError::BadOutput(e.to_string()))?;
        s.push('\n');
        f.write_all(s.as_bytes()).await?;
        f.flush().await?;
        Ok(file)
    }
}

/// 从 prompt 中取出 `<ExpansionRequest>...</ExpansionRequest>` 之间的 JSON。
fn extract_expansion_request(prompt: &str) -> Option<serde_json::Value> {
    const OPEN: &str = "<ExpansionRequest>";
    const CLOSE: &str = "</ExpansionRequest>";
    let start = prompt.find(OPEN)? + OPEN.len();
    let end_rel = prompt[start..].find(CLOSE)?;
    let body = prompt[start..start + end_rel].trim();
    serde_json::from_str(body).ok()
}

/// 从 prompt 中取出 `<CharacterEvaluate>...</CharacterEvaluate>` 之间的 JSON。
fn extract_character_evaluate(prompt: &str) -> Option<serde_json::Value> {
    const OPEN: &str = "<CharacterEvaluate>";
    const CLOSE: &str = "</CharacterEvaluate>";
    let start = prompt.find(OPEN)? + OPEN.len();
    let end_rel = prompt[start..].find(CLOSE)?;
    let body = prompt[start..start + end_rel].trim();
    serde_json::from_str(body).ok()
}

/// 给定解析出来的 EvaluatePayload，编造一份候选行动列表 JSON —— 单行 JSON。
///
/// 生成策略：
/// - 若视野里有其他角色 → 生成一条 Speak（目标=第一个角色）+ 一条 Observe；
/// - 否则 → 生成一条 Wait。
///
/// 每条 candidate 的 id 使用 `mock-<actor>-<n>` 保证稳定。
fn build_mock_evaluate_response(payload: &serde_json::Value) -> String {
    let actor = payload
        .get("actor")
        .and_then(|v| v.as_str())
        .unwrap_or("actor")
        .to_string();
    let peers: Vec<&serde_json::Value> = payload
        .get("perception")
        .and_then(|p| p.get("visible_characters"))
        .and_then(|v| v.as_array())
        .map(|a| a.iter().collect())
        .unwrap_or_default();

    let mut candidates: Vec<serde_json::Value> = Vec::new();
    if let Some(first) = peers.first() {
        let target = first
            .get("character_id")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string();
        candidates.push(serde_json::json!({
            "id": format!("mock-{actor}-1"),
            "kind": { "kind": "speak" },
            "target": target,
            "payload": "[mock] 你好。",
            "motivation": "curiosity",
            "emotion": "calm",
            "weight": 0.7,
            "success_probability": 0.9,
        }));
        candidates.push(serde_json::json!({
            "id": format!("mock-{actor}-2"),
            "kind": { "kind": "observe" },
            "target": target,
            "payload": "",
            "motivation": "curiosity",
            "emotion": "neutral",
            "weight": 0.4,
            "success_probability": 1.0,
        }));
    } else {
        candidates.push(serde_json::json!({
            "id": format!("mock-{actor}-wait"),
            "kind": { "kind": "wait" },
            "target": serde_json::Value::Null,
            "payload": "",
            "motivation": "unspecified",
            "emotion": "neutral",
            "weight": 0.2,
            "success_probability": 1.0,
        }));
    }

    serde_json::json!({ "candidates": candidates }).to_string() + "\n"
}

/// 给定解析出来的 ExpansionRequest JSON，编造一条尽量真实的 mock 响应。
/// 输出的 content 里刻意保留 `[mock]` 前缀，方便测试与真实 Agent 输出区分。
fn build_mock_expansion_response(request: &serde_json::Value) -> serde_json::Value {
    let request_id = request
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let subject = request
        .get("subject")
        .and_then(|v| v.as_str())
        .unwrap_or("未命名")
        .to_string();
    let lore_type = request
        .get("lore_type")
        .and_then(|v| v.as_str())
        .unwrap_or("character")
        .to_string();

    let lore_zh = match lore_type.as_str() {
        "location" => "地点",
        "faction" => "势力",
        "rule" => "规则",
        "item" => "物品",
        _ => "角色",
    };
    let content = format!(
        "[mock] {subject} 是一位在这个世界里被自动扩充的{lore_zh}。此段由 \
         MockAgent 生成，仅用于流水线自测。"
    );

    serde_json::json!({
        "request_id": request_id,
        "subject": subject,
        "lore_type": lore_type,
        "entry": {
            "keys": [subject],
            "content": content,
            "comment": format!("mock:{}", lore_type),
            "order": 100
        },
        "agent_note": "生成自 MockAgent",
    })
}

#[async_trait]
impl CodingAgentBackend for MockAgent {
    fn kind(&self) -> &'static str {
        "mock"
    }

    fn transport(&self) -> AgentTransport {
        AgentTransport::InMemory
    }

    async fn invoke(&self, req: AgentInvocation) -> Result<AgentReply, BackendError> {
        let produced = match self.role {
            AgentRole::Reply => vec![self.write_reply(&req).await?],
            AgentRole::Editor => vec![self.append_lore(&req).await?],
            AgentRole::Combined => vec![
                self.write_reply(&req).await?,
                self.append_lore(&req).await?,
            ],
        };
        Ok(AgentReply {
            id: req.id,
            kind: AgentReplyKind::Success,
            text: format!("[mock:{:?}] ok", self.role),
            produced_files: produced,
        })
    }
}
