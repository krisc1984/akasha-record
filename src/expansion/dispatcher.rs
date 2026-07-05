//! Phase 3.4 #23–#26 — 单次扩充分发器。
//!
//! [`Dispatcher::dispatch`] 的语义：
//!
//! 1. 记录 `inbox/pending_lore.jsonl` 当前尺寸（`before_offset`）
//! 2. 用 [`render_expansion_prompt`] 把 [`ExpansionRequest`] 打包成 prompt，
//!    通过给定的 [`CodingAgentBackend`] 发出一次同步调用
//! 3. Agent 完成后，从 `before_offset` 之后读到文件末尾，逐行解析：
//!     - **优先**按 `request_id == req.id` 匹配
//!     - 若 Agent 忘了带 `request_id`，退回按 `subject` 匹配
//! 4. 返回强类型 [`ExpansionResponse`]
//!
//! # 为什么记录 offset
//!
//! `pending_lore.jsonl` 是 append-only 的共享通道 —— 同一世界目录里
//! 可能有其它调用也在写它。记录 offset 让 dispatcher **只解析自己这次调用
//! 产生的新增行**，避免误把别人的行当作自己的响应。
//!
//! # 为什么在返回前不落 worldbook
//!
//! 上层可能要做人工审阅或 batch 汇总；写盘由
//! [`persist_response_as_worldbook`](super::persist_response_as_worldbook) 决定。

use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio::io::AsyncReadExt;

use super::prompt::render_expansion_prompt;
use super::types::{ExpansionError, ExpansionRequest, ExpansionResponse};
use crate::agent_backend::{
    AgentInvocation, AgentReply, AgentReplyKind, CodingAgentBackend,
};

/// 单请求分发器。
///
/// 生命周期上是"一次性用具" —— 每次 `dispatch` 都会独立读取 offset，可
/// 安全并发。持有 `Arc<dyn CodingAgentBackend>` 让上层可以复用同一个后端
/// 实例。
pub struct Dispatcher {
    world_dir: PathBuf,
    backend: Arc<dyn CodingAgentBackend>,
}

impl Dispatcher {
    pub fn new(world_dir: impl Into<PathBuf>, backend: Arc<dyn CodingAgentBackend>) -> Self {
        Self {
            world_dir: world_dir.into(),
            backend,
        }
    }

    pub fn world_dir(&self) -> &Path {
        &self.world_dir
    }

    /// 发出一次请求并等待 [`ExpansionResponse`]。
    pub async fn dispatch(
        &self,
        req: ExpansionRequest,
    ) -> Result<DispatchOutcome, ExpansionError> {
        let pending_path = self.world_dir.join("inbox").join("pending_lore.jsonl");
        let before = current_len(&pending_path).await?;

        let prompt = render_expansion_prompt(&req);
        let invocation = AgentInvocation {
            id: req.id.clone(),
            world_dir: self.world_dir.clone(),
            prompt,
            attachments: Vec::new(),
            expected_outputs: vec![pending_path.clone()],
        };

        let reply = self.backend.invoke(invocation).await?;

        let new_bytes = read_from_offset(&pending_path, before).await?;
        let response = pick_matching_response(&new_bytes, &req)?;

        Ok(DispatchOutcome {
            request: req,
            response,
            reply,
            new_bytes_range: (before, before + new_bytes.len() as u64),
        })
    }
}

/// 单次分发的完整结果。
#[derive(Debug, Clone)]
pub struct DispatchOutcome {
    pub request: ExpansionRequest,
    pub response: ExpansionResponse,
    pub reply: AgentReply,
    /// `pending_lore.jsonl` 中本次新增的字节区间 `[start, end)`。便于上层
    /// 做诊断/回滚。
    pub new_bytes_range: (u64, u64),
}

impl DispatchOutcome {
    pub fn is_success(&self) -> bool {
        matches!(self.reply.kind, AgentReplyKind::Success)
    }
}

// ─────────────────────────────────────────────────────────────────────────
// 函数式包装
// ─────────────────────────────────────────────────────────────────────────

/// 一站式便捷入口 —— 上层不需要显式构造 [`Dispatcher`]。
pub async fn dispatch_expansion(
    world_dir: impl Into<PathBuf>,
    backend: Arc<dyn CodingAgentBackend>,
    req: ExpansionRequest,
) -> Result<DispatchOutcome, ExpansionError> {
    Dispatcher::new(world_dir, backend).dispatch(req).await
}

// ─────────────────────────────────────────────────────────────────────────
// 内部工具
// ─────────────────────────────────────────────────────────────────────────

/// 读取文件当前长度；文件不存在视为 0。
async fn current_len(path: &Path) -> io::Result<u64> {
    match tokio::fs::metadata(path).await {
        Ok(m) => Ok(m.len()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(0),
        Err(e) => Err(e),
    }
}

/// 从 offset 开始读到文件末尾。文件不存在视为空 slice。
async fn read_from_offset(path: &Path, offset: u64) -> io::Result<Vec<u8>> {
    let mut file = match tokio::fs::File::open(path).await {
        Ok(f) => f,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    use tokio::io::AsyncSeekExt;
    file.seek(io::SeekFrom::Start(offset)).await?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf).await?;
    Ok(buf)
}

/// 在新增字节里找到匹配 `req` 的响应行。
///
/// # 匹配策略
/// 1. `request_id == req.id`（首选）
/// 2. `subject == req.subject`（fallback，覆盖 Agent 遗漏 request_id 的情况）
/// 3. **最后一行**（终极兜底 —— 若 Agent 只输出了一行且既无 id 也无 subject）
///
/// 无法解析的行会被静默跳过；如果所有行都不匹配，返回
/// [`ExpansionError::Empty`]。
fn pick_matching_response(
    bytes: &[u8],
    req: &ExpansionRequest,
) -> Result<ExpansionResponse, ExpansionError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|e| ExpansionError::Parse(format!("非 UTF-8：{e}")))?;

    let mut best_by_id: Option<ExpansionResponse> = None;
    let mut best_by_subject: Option<ExpansionResponse> = None;
    let mut last_parseable: Option<ExpansionResponse> = None;

    for (i, raw_line) in text.split('\n').enumerate() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let resp: ExpansionResponse = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(e) => {
                tracing::debug!(
                    target: "akasha::expansion",
                    "跳过第 {i} 行（不是 ExpansionResponse）：{e}"
                );
                continue;
            }
        };
        // entry 必须至少有 keys 或 content —— 空响应视作无效。
        if resp.entry.keys.is_empty() && resp.entry.content.is_empty() {
            continue;
        }
        if resp.request_id == req.id {
            best_by_id = Some(resp);
            break; // id 精确命中即返回
        }
        if resp.subject == req.subject && best_by_subject.is_none() {
            best_by_subject = Some(resp.clone());
        }
        last_parseable = Some(resp);
    }

    best_by_id
        .or(best_by_subject)
        .or(last_parseable)
        .ok_or_else(|| ExpansionError::Empty {
            subject: req.subject.clone(),
        })
}

// ─────────────────────────────────────────────────────────────────────────
// tests
// ─────────────────────────────────────────────────────────────────────────
#[cfg(all(test, feature = "mock-agent"))]
mod tests {
    use super::*;
    use crate::agent_backend::{mock::MockAgent, AgentRole};
    use crate::expansion::types::{ExpansionDepth, LoreType, WorldFramework};

    fn mock_editor() -> Arc<dyn CodingAgentBackend> {
        Arc::new(MockAgent::new(AgentRole::Editor))
    }

    #[tokio::test]
    async fn dispatch_creates_response_and_matches_by_id() {
        let tmp = tempfile::tempdir().unwrap();
        let world = tmp.path().to_path_buf();
        std::fs::create_dir_all(world.join("inbox")).unwrap();

        let req = ExpansionRequest::new(LoreType::Character, "李十三").with_id("exp-t-1");
        let out = dispatch_expansion(world.clone(), mock_editor(), req.clone())
            .await
            .unwrap();
        assert_eq!(out.response.request_id, "exp-t-1");
        assert_eq!(out.response.subject, "李十三");
        assert_eq!(out.response.lore_type, LoreType::Character);
        assert!(!out.response.entry.content.is_empty());
        assert!(out.new_bytes_range.1 > out.new_bytes_range.0);
        assert!(out.is_success());
    }

    #[tokio::test]
    async fn dispatch_all_five_lore_types() {
        let tmp = tempfile::tempdir().unwrap();
        let world = tmp.path().to_path_buf();
        std::fs::create_dir_all(world.join("inbox")).unwrap();

        for (lt, subject) in [
            (LoreType::Character, "李十三"),
            (LoreType::Location, "长安城"),
            (LoreType::Faction, "月神教"),
            (LoreType::Rule, "内力循环"),
            (LoreType::Item, "银钥匙"),
        ] {
            let req = ExpansionRequest::new(lt, subject);
            let out = dispatch_expansion(world.clone(), mock_editor(), req.clone())
                .await
                .unwrap();
            assert_eq!(out.response.lore_type, lt);
            assert_eq!(out.response.subject, subject);
            assert!(out.response.entry.keys.contains(&subject.to_string()));
        }
    }

    #[tokio::test]
    async fn offset_isolates_concurrent_lines() {
        // 预先在文件里放一条**其它调用**产生的行；dispatcher 不应把它当成
        // 自己的响应。
        let tmp = tempfile::tempdir().unwrap();
        let world = tmp.path().to_path_buf();
        std::fs::create_dir_all(world.join("inbox")).unwrap();
        let path = world.join("inbox").join("pending_lore.jsonl");
        std::fs::write(
            &path,
            "{\"request_id\":\"unrelated\",\"subject\":\"别人\",\"lore_type\":\"character\",\"entry\":{\"keys\":[\"别人\"],\"content\":\"pre-existing\"}}\n"
                .as_bytes(),
        )
        .unwrap();

        let req = ExpansionRequest::new(LoreType::Character, "李十三").with_id("exp-t-2");
        let out = dispatch_expansion(world, mock_editor(), req).await.unwrap();
        assert_eq!(out.response.subject, "李十三");
        assert_ne!(out.response.entry.content, "pre-existing");
    }

    #[tokio::test]
    async fn dispatch_with_framework_passes_hint_to_agent() {
        let tmp = tempfile::tempdir().unwrap();
        let world = tmp.path().to_path_buf();
        std::fs::create_dir_all(world.join("inbox")).unwrap();

        let fw = WorldFramework {
            name: "阿卡迪亚".into(),
            genre: "wuxia".into(),
            tone: "克制".into(),
            existing_keys: vec!["长安城".into()],
            ..Default::default()
        };
        let req = ExpansionRequest::new(LoreType::Character, "李十三")
            .with_id("exp-t-3")
            .with_framework(fw)
            .with_depth(ExpansionDepth::Detailed)
            .with_hint("初次登场：长安城酒馆里。");

        let out = dispatch_expansion(world.clone(), mock_editor(), req.clone())
            .await
            .unwrap();
        // Mock 会解析 <ExpansionRequest>，回填 request_id
        assert_eq!(out.response.request_id, "exp-t-3");
    }

    #[test]
    fn pick_prefers_matching_id_over_subject() {
        let bytes = concat!(
            r#"{"request_id":"other","subject":"李十三","lore_type":"character","entry":{"keys":["李十三"],"content":"错的"}}"#,
            "\n",
            r#"{"request_id":"exp-1","subject":"张三","lore_type":"character","entry":{"keys":["张三"],"content":"对的"}}"#,
            "\n",
        );
        let req = ExpansionRequest::new(LoreType::Character, "李十三").with_id("exp-1");
        let resp = pick_matching_response(bytes.as_bytes(), &req).unwrap();
        assert_eq!(resp.entry.content, "对的");
    }

    #[test]
    fn pick_falls_back_to_subject_when_id_missing() {
        let bytes = concat!(
            r#"{"subject":"李十三","lore_type":"character","entry":{"keys":["李十三"],"content":"命中"}}"#,
            "\n",
        );
        let req = ExpansionRequest::new(LoreType::Character, "李十三").with_id("exp-anywhere");
        let resp = pick_matching_response(bytes.as_bytes(), &req).unwrap();
        assert_eq!(resp.entry.content, "命中");
    }

    #[test]
    fn pick_returns_empty_when_no_valid_line() {
        // 全是垃圾/空 entry
        let bytes = "not json\n{\"entry\":{}}\n\n";
        let req = ExpansionRequest::new(LoreType::Character, "李十三").with_id("exp-x");
        let err = pick_matching_response(bytes.as_bytes(), &req).unwrap_err();
        assert!(matches!(err, ExpansionError::Empty { .. }));
    }
}
