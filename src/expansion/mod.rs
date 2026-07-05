//! **expansion_agent** — 世界观自动扩充管线（design.md §12.6 / Phase 3.4）。
//!
//! # 定位
//!
//! 阿卡夏记录的核心卖点之一是"让 AI 生成世界，而不是让 AI 写故事"。这个
//! 模块把它落到具体：
//!
//! - 上游给出一个**候选主体**（`"李十三"` / `"长安城"` / `"月神教"`）
//!   → 我们打包成 [`ExpansionRequest`]
//! - 通过 [`agent_backend::CodingAgentBackend`](crate::agent_backend::CodingAgentBackend)
//!   把请求发给 expansion_agent（模板见 [`prompt`]）
//! - Agent 在 `worlds/{id}/inbox/pending_lore.jsonl` 追加一行
//!   [`ExpansionResponse`]
//! - [`dispatcher::Dispatcher`] 用 `request_id` 关联响应并返回强类型结果
//!
//! # 与 ingest / editor_agent 的关系
//!
//! `ingest` 侧仍然是最终"落 worldbook"的唯一入口。expansion_agent 在这里的
//! 角色是**候选生成器**：它写入的 JSON 行同样会被 `ingest` 摄取，但业务层
//! 可以选择在摄取前先做人工审阅。上层 UI（Phase 3.5+）会显示带勾选框的
//! 候选列表，用户勾中的条目才会调用
//! [`persist_response_as_worldbook`] 落盘。

pub mod batch;
pub mod dispatcher;
pub mod prompt;
pub mod types;

#[cfg(feature = "world-import")]
pub mod novel_pipeline;

pub use batch::{dispatch_batch, BatchOutcome, BatchSummary};
pub use dispatcher::{dispatch_expansion, Dispatcher};
pub use prompt::{render_expansion_agents_md, render_expansion_prompt, EXPANSION_PROFILE_KEY};
pub use types::{
    ExpansionDepth, ExpansionError, ExpansionRequest, ExpansionResponse, LoreType, WorldFramework,
};

#[cfg(feature = "world-import")]
pub use novel_pipeline::{
    bucket_candidates_by_type, extract_world_from_novel, ExtractedWorldReport,
};

use std::io;

use crate::persistence::{worldbook::Worldbook, WorldPaths};

/// 把一条 [`ExpansionResponse`] 落到 `worldbook/`，返回新条目文件路径。
///
/// **幂等策略**：若 `entry.uid` 已存在，直接覆盖同名文件；否则由 `Worldbook`
/// 分配下一个编号。调用方需要保证 `entry.keys` 非空（否则 Worldbook 无法
/// 生成 slug）。
pub fn persist_response_as_worldbook(
    paths: &WorldPaths,
    resp: &ExpansionResponse,
) -> Result<std::path::PathBuf, io::Error> {
    paths.ensure_dirs()?;
    let wb = Worldbook::new(paths);
    wb.append(&resp.entry)
        .map_err(|e| io::Error::new(io::ErrorKind::Other, e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persistence::WorldbookEntry;

    #[test]
    fn persist_response_creates_worldbook_file() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = WorldPaths::new(tmp.path().to_path_buf());
        paths.ensure_dirs().unwrap();

        let mut entry = WorldbookEntry::default();
        entry.keys = vec!["李十三".into()];
        entry.content = "长安城酒馆常客，好酒且爱行侠仗义。".into();
        let resp = ExpansionResponse {
            request_id: "exp-1".into(),
            subject: "李十三".into(),
            lore_type: LoreType::Character,
            entry,
            agent_note: None,
        };
        let path = persist_response_as_worldbook(&paths, &resp).unwrap();
        assert!(path.exists());
        assert_eq!(path.extension().and_then(|s| s.to_str()), Some("json"));
    }
}
