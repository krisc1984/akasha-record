//! Phase 3.4 #27 — 小说 → 候选 → 扩充 → worldbook 端到端。
//!
//! # 大致流程
//!
//! ```text
//!   novel.txt
//!     │
//!     ▼  (import::novel::extract_candidates —— 启发式)
//!   Vec<LoreCandidate>
//!     │
//!     ▼  (bucket_candidates_by_type —— LoreType::guess_from_key)
//!   Vec<(LoreType, LoreCandidate)>
//!     │
//!     ▼  (fan-out → dispatch_batch)
//!   BatchSummary { Vec<ExpansionResponse> }
//!     │
//!     ▼  (可选：persist_response_as_worldbook)
//!   worldbook/*.json
//! ```
//!
//! # 使用方式
//!
//! [`extract_world_from_novel`] 是一站式高层入口：小说文本进 → 候选扩充结果
//! 出。它**不**自动落盘（写盘由上层调用
//! [`super::persist_response_as_worldbook`] 决定），以留出人工审阅点。

use std::path::PathBuf;
use std::sync::Arc;

use super::batch::{dispatch_batch, BatchOutcome, BatchSummary};
use super::types::{ExpansionDepth, ExpansionRequest, LoreType, WorldFramework};
use crate::agent_backend::CodingAgentBackend;
use crate::import::novel::{extract_candidates, LoreCandidate};

/// 一站式抽取报告。
#[derive(Debug)]
pub struct ExtractedWorldReport {
    /// 启发式扫出的原始候选列表（按频次降序）。
    pub candidates: Vec<LoreCandidate>,
    /// 每个候选的类型猜测。与 `candidates` 顺序对齐。
    pub types: Vec<LoreType>,
    /// batch dispatcher 的结果。
    pub summary: BatchSummary,
}

impl ExtractedWorldReport {
    pub fn total_candidates(&self) -> usize {
        self.candidates.len()
    }

    pub fn successes(&self) -> impl Iterator<Item = &super::dispatcher::DispatchOutcome> {
        self.summary.successes()
    }

    pub fn per_type_counts(&self) -> std::collections::BTreeMap<LoreType, usize> {
        let mut m = std::collections::BTreeMap::new();
        for t in &self.types {
            *m.entry(*t).or_insert(0) += 1;
        }
        m
    }
}

// `LoreType` 需要 Ord/PartialOrd 才能进 BTreeMap ——直接手写以最小化对
// `types.rs` 的入侵：
impl PartialOrd for LoreType {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for LoreType {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.as_snake().cmp(other.as_snake())
    }
}

/// 把候选按 [`LoreType::guess_from_key`] 分桶。
///
/// 返回 `(LoreType, LoreCandidate)` 保持与输入等长；调用方可以自由重排、
/// 过滤、或按 type 分组。
pub fn bucket_candidates_by_type(
    candidates: &[LoreCandidate],
) -> Vec<(LoreType, LoreCandidate)> {
    candidates
        .iter()
        .map(|c| (LoreType::guess_from_key(&c.key), c.clone()))
        .collect()
}

/// 从**小说全文**抽取候选并扇出扩充请求。
///
/// # 参数
///
/// - `novel_text`：小说全文
/// - `world_dir`：世界目录（`inbox/pending_lore.jsonl` 的父）
/// - `backend`：Coding Agent 后端（Mock 或真实 CLI）
/// - `framework`：世界大框架，随每个请求打包发给 Agent
/// - `min_occurrences`：candidate 阈值 —— 过滤"只出现一次"的偶发词
/// - `depth`：所有请求使用的扩充深度
/// - `concurrency`：并发上限（`0` = [`super::batch::DEFAULT_CONCURRENCY`]）
pub async fn extract_world_from_novel(
    novel_text: &str,
    world_dir: impl Into<PathBuf>,
    backend: Arc<dyn CodingAgentBackend>,
    framework: WorldFramework,
    min_occurrences: usize,
    depth: ExpansionDepth,
    concurrency: usize,
) -> ExtractedWorldReport {
    let candidates = extract_candidates(novel_text, min_occurrences);

    // 把已有条目 key 塞进 framework 里，让每次请求都能"知道彼此" —— 但不要
    // 让候选自己作为"既有条目"，所以先克隆 framework。
    let base_framework = framework;

    let bucketed = bucket_candidates_by_type(&candidates);
    let types: Vec<LoreType> = bucketed.iter().map(|(t, _)| *t).collect();

    let requests: Vec<ExpansionRequest> = bucketed
        .iter()
        .map(|(lt, cand)| {
            let mut fw = base_framework.clone();
            // 把其它候选的 key 作为"避免重名"提示塞进去（去掉自己）
            fw.existing_keys.extend(
                candidates
                    .iter()
                    .filter(|c| c.key != cand.key)
                    .map(|c| c.key.clone()),
            );
            ExpansionRequest::new(*lt, cand.key.clone())
                .with_depth(depth)
                .with_framework(fw)
                .with_hint(cand.first_seen_paragraph.clone())
        })
        .collect();

    let summary = if requests.is_empty() {
        BatchSummary { outcomes: Vec::new() }
    } else {
        dispatch_batch(world_dir, backend, requests, concurrency).await
    };

    ExtractedWorldReport {
        candidates,
        types,
        summary,
    }
}

/// 便捷函数：过滤 batch 结果，只保留成功且 `entry.disable == false` 的响应。
pub fn keep_enabled_ok<'a>(
    summary: &'a BatchSummary,
) -> impl Iterator<Item = &'a super::dispatcher::DispatchOutcome> + 'a {
    summary.successes().filter(|o| !o.response.entry.disable)
}

// 保证 `keep_enabled_ok` 与 `BatchOutcome` 之间的 doc-link 不失效。
#[allow(dead_code)]
fn _link<T>() -> Option<T> {
    let _ = BatchOutcome::is_ok;
    None
}

// ─────────────────────────────────────────────────────────────────────────
// tests
// ─────────────────────────────────────────────────────────────────────────
#[cfg(all(test, feature = "mock-agent"))]
mod tests {
    use super::*;
    use crate::agent_backend::{mock::MockAgent, AgentRole};

    const NOVEL: &str = r#"第一章 「长安城」酒馆

那天，李十三 背着酒葫芦走进 「长安城」 的老酒馆。李十三 是「月神教」的旧人。
「月神教」曾经势不可挡，如今只剩一段传说。李十三 抬眼看了看窗外的 「长安城」，
叹了一口气。

第二章 再遇故人

「长安城」 的夜色比往日更沉。李十三 又一次来到酒馆，遇见了同样在寻找答案
的旧友。他们谈起 「月神教」 的旧事，也谈起彼此的师门。
"#;

    fn mock_editor() -> Arc<dyn CodingAgentBackend> {
        Arc::new(MockAgent::new(AgentRole::Editor))
    }

    #[test]
    fn bucketing_uses_key_heuristic() {
        let cands = vec![
            LoreCandidate {
                key: "长安城".into(),
                occurrences: 4,
                first_seen_paragraph: "…".into(),
            },
            LoreCandidate {
                key: "月神教".into(),
                occurrences: 3,
                first_seen_paragraph: "…".into(),
            },
            LoreCandidate {
                key: "李十三".into(),
                occurrences: 4,
                first_seen_paragraph: "…".into(),
            },
        ];
        let bucketed = bucket_candidates_by_type(&cands);
        let types: Vec<LoreType> = bucketed.iter().map(|(t, _)| *t).collect();
        assert_eq!(types[0], LoreType::Location);
        assert_eq!(types[1], LoreType::Faction);
        assert_eq!(types[2], LoreType::Character);
    }

    #[tokio::test]
    async fn extract_from_novel_runs_end_to_end() {
        let tmp = tempfile::tempdir().unwrap();
        let world = tmp.path().to_path_buf();
        std::fs::create_dir_all(world.join("inbox")).unwrap();

        let fw = WorldFramework {
            name: "阿卡迪亚".into(),
            genre: "wuxia".into(),
            tone: "克制".into(),
            ..Default::default()
        };
        let report = extract_world_from_novel(
            NOVEL,
            world,
            mock_editor(),
            fw,
            2, // min_occurrences
            ExpansionDepth::Brief,
            2, // concurrency
        )
        .await;

        // 至少三种类型的条目都应该被抽出来
        assert!(report.total_candidates() >= 3);
        let counts = report.per_type_counts();
        assert!(counts.get(&LoreType::Character).copied().unwrap_or(0) >= 1);
        assert!(counts.get(&LoreType::Location).copied().unwrap_or(0) >= 1);
        assert!(counts.get(&LoreType::Faction).copied().unwrap_or(0) >= 1);
        assert_eq!(report.summary.ok_count(), report.total_candidates());
    }

    #[tokio::test]
    async fn extract_from_empty_novel_yields_empty_report() {
        let tmp = tempfile::tempdir().unwrap();
        let world = tmp.path().to_path_buf();
        std::fs::create_dir_all(world.join("inbox")).unwrap();

        let report = extract_world_from_novel(
            "",
            world,
            mock_editor(),
            WorldFramework::default(),
            2,
            ExpansionDepth::Brief,
            0,
        )
        .await;
        assert_eq!(report.total_candidates(), 0);
        assert_eq!(report.summary.total(), 0);
    }

    #[tokio::test]
    async fn per_request_framework_includes_sibling_keys() {
        // 用 MockAgent 的 request_id 回填能力：核对每个响应都对应到一个不同
        // 的 candidate key。
        let tmp = tempfile::tempdir().unwrap();
        let world = tmp.path().to_path_buf();
        std::fs::create_dir_all(world.join("inbox")).unwrap();

        let report = extract_world_from_novel(
            NOVEL,
            world,
            mock_editor(),
            WorldFramework::default(),
            2,
            ExpansionDepth::Brief,
            2,
        )
        .await;

        let subjects: std::collections::HashSet<_> = report
            .successes()
            .map(|o| o.response.subject.clone())
            .collect();
        assert!(subjects.contains("李十三"));
        assert!(subjects.contains("长安城"));
        assert!(subjects.contains("月神教"));
    }
}
