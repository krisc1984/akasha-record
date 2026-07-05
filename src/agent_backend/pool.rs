//! [`AgentPool`] — 双 Agent 编排器（design.md §11.3）
//!
//! Phase 1 仅存放对 `dyn CodingAgentBackend` 的引用，`spawn` 逻辑由 Phase 2
//! 完成。这里保留一个最小骨架便于 ECS 层持有 `AgentPool` 作为 `Resource`。

use std::sync::Arc;

use super::backend::CodingAgentBackend;
use super::config::AgentRole;

/// 一对（reply / editor）Coding Agent 后端。
#[derive(Clone)]
pub struct AgentPool {
    reply: Option<Arc<dyn CodingAgentBackend>>,
    editor: Option<Arc<dyn CodingAgentBackend>>,
}

impl Default for AgentPool {
    fn default() -> Self {
        Self {
            reply: None,
            editor: None,
        }
    }
}

impl AgentPool {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set(&mut self, role: AgentRole, backend: Arc<dyn CodingAgentBackend>) {
        match role {
            AgentRole::Reply => self.reply = Some(backend),
            AgentRole::Editor => self.editor = Some(backend),
            AgentRole::Combined => {
                self.reply = Some(backend.clone());
                self.editor = Some(backend);
            }
        }
    }

    pub fn reply(&self) -> Option<&Arc<dyn CodingAgentBackend>> {
        self.reply.as_ref()
    }

    pub fn editor(&self) -> Option<&Arc<dyn CodingAgentBackend>> {
        self.editor.as_ref()
    }

    pub fn is_ready(&self) -> bool {
        self.reply.is_some() && self.editor.is_some()
    }
}
