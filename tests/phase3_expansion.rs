//! Phase 3.4 端到端：小说文本 → expansion_agent 扩充 → worldbook 落盘。
//!
//! 使用 MockAgent 驱动整条流水线：
//! 1. 从内嵌的短篇小说文本 [`NOVEL`] 抽取候选
//! 2. 每个候选发起一次 expansion 请求
//! 3. MockAgent 回填 `<ExpansionRequest>` 块 → 生成 pending_lore.jsonl 行
//! 4. Dispatcher 关联响应 → BatchSummary
//! 5. 我们把每条成功响应写入 `worldbook/`
//!
//! 该测试不依赖任何真实 Coding Agent CLI —— 只需 `mock-agent` 与
//! `world-import` feature 开启。

#![cfg(all(feature = "mock-agent", feature = "world-import"))]

use std::sync::Arc;

use akasha_record::agent_backend::{mock::MockAgent, AgentRole, CodingAgentBackend};
use akasha_record::expansion::{
    extract_world_from_novel, persist_response_as_worldbook, ExpansionDepth, LoreType,
    WorldFramework,
};
use akasha_record::persistence::{worldbook::Worldbook, WorldPaths};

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

#[tokio::test]
async fn novel_to_worldbook_end_to_end() {
    // 1. 准备世界目录
    let tmp = tempfile::tempdir().unwrap();
    let paths = WorldPaths::new(tmp.path().to_path_buf());
    paths.ensure_dirs().unwrap();

    // 2. 扫描 + 扩充
    let fw = WorldFramework {
        name: "阿卡迪亚".into(),
        genre: "wuxia".into(),
        tone: "克制".into(),
        setting_summary: "武林中的边陲小镇".into(),
        ..Default::default()
    };
    let report = extract_world_from_novel(
        NOVEL,
        tmp.path().to_path_buf(),
        mock_editor(),
        fw,
        2, // min_occurrences
        ExpansionDepth::Brief,
        3, // concurrency
    )
    .await;

    assert!(report.total_candidates() >= 3, "候选数应 ≥ 3");
    assert_eq!(report.summary.ok_count(), report.total_candidates());
    assert_eq!(report.summary.failed_count(), 0);

    // 3. 每种主要类型都要出现
    let counts = report.per_type_counts();
    assert!(counts.get(&LoreType::Character).copied().unwrap_or(0) >= 1);
    assert!(counts.get(&LoreType::Location).copied().unwrap_or(0) >= 1);
    assert!(counts.get(&LoreType::Faction).copied().unwrap_or(0) >= 1);

    // 4. 落盘 worldbook
    for outcome in report.successes() {
        persist_response_as_worldbook(&paths, &outcome.response).unwrap();
    }

    // 5. worldbook 目录里应该出现相应数量的 JSON 文件
    let wb = Worldbook::new(&paths);
    let entries = wb.list().unwrap();
    assert_eq!(entries.len(), report.summary.ok_count());

    // 6. 每个条目至少有一个 key + 非空 content
    for (_path, entry) in &entries {
        assert!(!entry.keys.is_empty(), "worldbook 条目缺少 keys");
        assert!(
            !entry.content.trim().is_empty(),
            "worldbook 条目 content 为空：keys={:?}",
            entry.keys
        );
    }

    // 7. 至少落进了 "李十三" 与 "长安城" 两个条目
    let all_keys: Vec<String> = entries
        .iter()
        .flat_map(|(_, e)| e.keys.clone())
        .collect();
    assert!(all_keys.iter().any(|k| k == "李十三"));
    assert!(all_keys.iter().any(|k| k == "长安城"));
    assert!(all_keys.iter().any(|k| k == "月神教"));
}

#[tokio::test]
async fn novel_extraction_isolates_new_lines_across_runs() {
    // 同一世界目录连续调用两次 —— 每次都应独立成功，pending_lore.jsonl 累积
    // 增长，但每一批的 dispatcher 只关联自己的响应。
    let tmp = tempfile::tempdir().unwrap();
    let paths = WorldPaths::new(tmp.path().to_path_buf());
    paths.ensure_dirs().unwrap();

    for round in 0..2 {
        let report = extract_world_from_novel(
            NOVEL,
            tmp.path().to_path_buf(),
            mock_editor(),
            WorldFramework::default(),
            2,
            ExpansionDepth::Brief,
            0,
        )
        .await;
        assert!(
            report.total_candidates() >= 3,
            "round {round}: 候选数不足"
        );
        assert_eq!(
            report.summary.ok_count(),
            report.total_candidates(),
            "round {round}: 全部候选都应成功"
        );
    }

    // pending_lore.jsonl 应包含 2 × N 条行
    let jsonl = std::fs::read_to_string(paths.inbox_pending_lore()).unwrap();
    let non_empty_lines = jsonl.lines().filter(|l| !l.trim().is_empty()).count();
    assert!(non_empty_lines >= 6, "累积行数应 ≥ 6，实际 {non_empty_lines}");
}
