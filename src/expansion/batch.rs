//! Phase 3.4 #29 — 批量并发分发（`dispatch_batch`）。
//!
//! 目标：一次性把几十到几百个 [`ExpansionRequest`] 交给同一个后端，用
//! 信号量控制并发上限，最后返回一份 [`BatchSummary`]。
//!
//! # 为什么用 Semaphore 而不是 chunk
//!
//! chunk 会把 latency 变成"最慢的那个决定这一批"；用 semaphore + JoinSet
//! 则是"完成一个立刻放下一个进来"，对 mixed latency 的真实后端友好得多。
//!
//! # 错误处理
//!
//! 任何单个请求失败都不会中断整批。失败会被收集进 [`BatchOutcome::Failed`]，
//! 上层可以选择重试或落到"待人工审阅"队列。

use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use super::dispatcher::{DispatchOutcome, Dispatcher};
use super::types::{ExpansionError, ExpansionRequest};
use crate::agent_backend::CodingAgentBackend;

/// 单次批量分发的每个请求的结果。
#[derive(Debug)]
pub enum BatchOutcome {
    Ok(DispatchOutcome),
    Failed {
        request: ExpansionRequest,
        error: ExpansionError,
    },
}

impl BatchOutcome {
    pub fn is_ok(&self) -> bool {
        matches!(self, Self::Ok(_))
    }

    pub fn subject(&self) -> &str {
        match self {
            Self::Ok(o) => &o.request.subject,
            Self::Failed { request, .. } => &request.subject,
        }
    }
}

/// 批量分发汇总。
#[derive(Debug)]
pub struct BatchSummary {
    pub outcomes: Vec<BatchOutcome>,
}

impl BatchSummary {
    pub fn total(&self) -> usize {
        self.outcomes.len()
    }

    pub fn ok_count(&self) -> usize {
        self.outcomes.iter().filter(|o| o.is_ok()).count()
    }

    pub fn failed_count(&self) -> usize {
        self.total() - self.ok_count()
    }

    /// 只保留成功的 [`DispatchOutcome`]，供上层链式调用（例如逐条落 worldbook）。
    pub fn successes(&self) -> impl Iterator<Item = &DispatchOutcome> {
        self.outcomes.iter().filter_map(|o| match o {
            BatchOutcome::Ok(v) => Some(v),
            BatchOutcome::Failed { .. } => None,
        })
    }
}

/// 并发上限的默认值 —— 对 MockAgent 意义不大，对真实 CLI 后端 4 是个稳妥
/// 起点（避免打爆 stdout 缓冲区）。
pub const DEFAULT_CONCURRENCY: usize = 4;

/// 批量分发。`concurrency = 0` 会被兜底为 [`DEFAULT_CONCURRENCY`]。
///
/// 各请求之间共享同一份 `Arc<dyn CodingAgentBackend>`，所以后端必须是
/// `Send + Sync`（trait 已经这么要求）。
pub async fn dispatch_batch(
    world_dir: impl Into<PathBuf>,
    backend: Arc<dyn CodingAgentBackend>,
    requests: Vec<ExpansionRequest>,
    concurrency: usize,
) -> BatchSummary {
    let world_dir = world_dir.into();
    let limit = if concurrency == 0 {
        DEFAULT_CONCURRENCY
    } else {
        concurrency
    };
    let sem = Arc::new(Semaphore::new(limit));

    let mut set: JoinSet<BatchOutcome> = JoinSet::new();
    for req in requests {
        let sem = sem.clone();
        let backend = backend.clone();
        let world_dir = world_dir.clone();
        set.spawn(async move {
            // permit 会随 task 结束自动释放。
            let _permit = sem.acquire_owned().await.expect("semaphore never closed");
            let dispatcher = Dispatcher::new(world_dir, backend);
            match dispatcher.dispatch(req.clone()).await {
                Ok(o) => BatchOutcome::Ok(o),
                Err(e) => BatchOutcome::Failed {
                    request: req,
                    error: e,
                },
            }
        });
    }

    let mut outcomes = Vec::new();
    while let Some(res) = set.join_next().await {
        match res {
            Ok(o) => outcomes.push(o),
            Err(join_err) => {
                // spawn 的 task panic —— 罕见但要老实上报
                outcomes.push(BatchOutcome::Failed {
                    request: ExpansionRequest::new(
                        crate::expansion::types::LoreType::Character,
                        "<panic>",
                    ),
                    error: ExpansionError::Other(format!("task panic：{join_err}")),
                });
            }
        }
    }

    BatchSummary { outcomes }
}

// ─────────────────────────────────────────────────────────────────────────
// tests
// ─────────────────────────────────────────────────────────────────────────
#[cfg(all(test, feature = "mock-agent"))]
mod tests {
    use super::*;
    use crate::agent_backend::{mock::MockAgent, AgentRole};
    use crate::expansion::types::LoreType;

    fn mock_editor() -> Arc<dyn CodingAgentBackend> {
        Arc::new(MockAgent::new(AgentRole::Editor))
    }

    #[tokio::test]
    async fn batch_handles_multiple_subjects() {
        let tmp = tempfile::tempdir().unwrap();
        let world = tmp.path().to_path_buf();
        std::fs::create_dir_all(world.join("inbox")).unwrap();

        let requests: Vec<_> = ["李十三", "张三", "王五", "赵六"]
            .iter()
            .enumerate()
            .map(|(i, s)| {
                ExpansionRequest::new(LoreType::Character, *s).with_id(format!("exp-b-{i}"))
            })
            .collect();

        let summary = dispatch_batch(world, mock_editor(), requests, 2).await;
        assert_eq!(summary.total(), 4);
        assert_eq!(summary.ok_count(), 4);
        // 每个响应都应命中自己的 id
        let ids: Vec<_> = summary
            .successes()
            .map(|o| o.response.request_id.clone())
            .collect();
        assert!(ids.contains(&"exp-b-0".to_string()));
        assert!(ids.contains(&"exp-b-3".to_string()));
    }

    #[tokio::test]
    async fn batch_default_concurrency_when_zero() {
        let tmp = tempfile::tempdir().unwrap();
        let world = tmp.path().to_path_buf();
        std::fs::create_dir_all(world.join("inbox")).unwrap();

        let requests = vec![
            ExpansionRequest::new(LoreType::Location, "长安城").with_id("exp-z-1"),
            ExpansionRequest::new(LoreType::Faction, "月神教").with_id("exp-z-2"),
        ];
        let summary = dispatch_batch(world, mock_editor(), requests, 0).await;
        assert_eq!(summary.ok_count(), 2);
    }

    #[tokio::test]
    async fn batch_summary_iterators_are_consistent() {
        let tmp = tempfile::tempdir().unwrap();
        let world = tmp.path().to_path_buf();
        std::fs::create_dir_all(world.join("inbox")).unwrap();

        let requests = vec![
            ExpansionRequest::new(LoreType::Item, "银钥匙").with_id("exp-s-1"),
            ExpansionRequest::new(LoreType::Rule, "内力循环").with_id("exp-s-2"),
            ExpansionRequest::new(LoreType::Character, "阿甲").with_id("exp-s-3"),
        ];
        let summary = dispatch_batch(world, mock_editor(), requests, 3).await;
        assert_eq!(summary.total(), 3);
        assert_eq!(summary.ok_count() + summary.failed_count(), summary.total());
        assert_eq!(summary.successes().count(), summary.ok_count());
    }
}
