//! [`spawn_backend`] —— 按 `AgentSpawnConfig.kind` 分派到具体后端。
//!
//! 该工厂函数只依赖 `agent_backend` 自身，所以调用方（App / UI 层）不需要
//! `#[cfg]` 就能拿到 `Arc<dyn CodingAgentBackend>`。缺失的 feature 会返回
//! [`BackendError::FeatureDisabled`]。

use std::sync::Arc;

use super::backend::{BackendError, CodingAgentBackend};
use super::config::AgentSpawnConfig;

pub fn spawn_backend(
    cfg: &AgentSpawnConfig,
) -> Result<Arc<dyn CodingAgentBackend>, BackendError> {
    match cfg.kind.as_str() {
        #[cfg(all(feature = "mock-agent", not(target_arch = "wasm32")))]
        "mock" => Ok(Arc::new(super::mock::MockAgent::new(cfg.role))
            as Arc<dyn CodingAgentBackend>),

        #[cfg(all(feature = "mock-agent", target_arch = "wasm32"))]
        "mock" => Err(BackendError::Other(
            "mock backend writes to inbox/ which is unavailable in wasm — use raw-llm".into(),
        )),

        #[cfg(not(feature = "mock-agent"))]
        "mock" => Err(BackendError::FeatureDisabled("mock-agent")),

        #[cfg(feature = "opencode")]
        "opencode" => {
            let mut b = super::opencode::OpenCodeBackend::new();
            b.env = cfg.env.clone();
            b.timeout_secs = cfg.timeout_secs;
            if !cfg.extra_args.is_empty() {
                b.extra_args = cfg.extra_args.clone();
            }
            Ok(Arc::new(b) as Arc<dyn CodingAgentBackend>)
        }
        #[cfg(not(feature = "opencode"))]
        "opencode" => Err(BackendError::FeatureDisabled("opencode")),

        #[cfg(feature = "claude-code")]
        "claude-code" => {
            let mut b = super::claude_code::ClaudeCodeBackend::new();
            b.env = cfg.env.clone();
            b.timeout_secs = cfg.timeout_secs;
            if !cfg.extra_args.is_empty() {
                b.extra_args = cfg.extra_args.clone();
            }
            Ok(Arc::new(b) as Arc<dyn CodingAgentBackend>)
        }
        #[cfg(not(feature = "claude-code"))]
        "claude-code" => Err(BackendError::FeatureDisabled("claude-code")),

        #[cfg(feature = "aider")]
        "aider" => {
            let mut b = super::aider::AiderBackend::new();
            b.env = cfg.env.clone();
            b.timeout_secs = cfg.timeout_secs;
            if !cfg.extra_args.is_empty() {
                b.extra_args = cfg.extra_args.clone();
            }
            Ok(Arc::new(b) as Arc<dyn CodingAgentBackend>)
        }
        #[cfg(not(feature = "aider"))]
        "aider" => Err(BackendError::FeatureDisabled("aider")),

        #[cfg(feature = "mcp")]
        "mcp" => {
            let endpoint = cfg
                .extra_args
                .first()
                .cloned()
                .unwrap_or_else(|| "stdio".to_string());
            Ok(Arc::new(super::mcp::McpBackend::new(endpoint)) as Arc<dyn CodingAgentBackend>)
        }
        #[cfg(not(feature = "mcp"))]
        "mcp" => Err(BackendError::FeatureDisabled("mcp")),

        #[cfg(feature = "raw-llm")]
        "raw-llm" => {
            let api_key = cfg
                .env
                .get("OPENAI_API_KEY")
                .cloned()
                .unwrap_or_default();
            let model = cfg
                .env
                .get("OPENAI_MODEL")
                .cloned()
                .unwrap_or_else(|| "gpt-4o-mini".to_string());
            Ok(Arc::new(super::raw_llm::RawLlmBackend::openai(api_key, model))
                as Arc<dyn CodingAgentBackend>)
        }
        #[cfg(not(feature = "raw-llm"))]
        "raw-llm" => Err(BackendError::FeatureDisabled("raw-llm")),

        other => Err(BackendError::Other(format!("未知后端 kind：{other}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_backend::config::{AgentRole, AgentSpawnConfig};

    #[test]
    fn unknown_backend_kind_is_error() {
        let cfg = AgentSpawnConfig {
            role: AgentRole::Reply,
            kind: "nonesuch".into(),
            world_dir: std::path::PathBuf::from("."),
            port: None,
            extra_args: vec![],
            env: Default::default(),
            timeout_secs: 10,
        };
        assert!(matches!(spawn_backend(&cfg), Err(BackendError::Other(_))));
    }

        #[cfg(all(feature = "mock-agent", not(target_arch = "wasm32")))]
        #[test]
        fn mock_kind_is_spawned() {
            let cfg = AgentSpawnConfig::mock(AgentRole::Reply, ".");
            let backend = spawn_backend(&cfg).unwrap();
            assert_eq!(backend.kind(), "mock");
        }
    }
