//! CharacterAgent — perceive / evaluate / act 三段式管线（Phase 4.1 #04–#06）。
//!
//! 该模块把 Coding Agent 视为一个"策略生成器"：
//! 1. **perceive**：从世界视图抽取 `Perception`（可选加感知过滤）。
//! 2. **evaluate**：把 `Perception` + `AgentMemory` 头部摘要拼成
//!    `<CharacterEvaluate>{json}</CharacterEvaluate>` prompt 交给
//!    Coding Agent（默认路由到 `AgentRole::Reply`），期望其返回
//!    单行 JSON：`{"candidates":[...CandidateAction...]}`。
//! 3. **act**：从候选列表挑最高 `weight` 的一项，包成 `AgentAction`。
//!
//! Agent 内部只做**协调**与**校验**，不做具体 LLM 交互 —— 那是
//! `agent_backend` 的职责。整个流程头部（perceive）与尾部（act）都是纯
//! 函数；中间的 `evaluate_candidates` 是 async 并接入 backend。

use std::path::Path;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::agent_backend::{
    AgentInvocation, AgentReplyKind, BackendError, CodingAgentBackend,
};

use super::action::{ActionKind, AgentAction, CandidateAction};
use super::memory::AgentMemory;
use super::perception::{Perception, PerceptionFilter};

/// CharacterAgent 状态载体：agent id + 名字 + 感知过滤器 + 记忆。
///
/// 由外部拥有；`run_character_turn` 是无状态过程调用（除了从这里读取参数）。
#[derive(Debug, Clone)]
pub struct CharacterAgent {
    pub character_id: String,
    pub name: String,
    pub filter: PerceptionFilter,
    pub memory: AgentMemory,
    /// evaluate 阶段允许 Coding Agent 返回的最多候选数（防 prompt 过大）。
    pub max_candidates: usize,
    /// 当没有拿到任何候选时是否自动落到 Wait。
    pub fallback_wait: bool,
}

impl CharacterAgent {
    pub fn new(character_id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            character_id: character_id.into(),
            name: name.into(),
            filter: PerceptionFilter::default(),
            memory: AgentMemory::default(),
            max_candidates: 4,
            fallback_wait: true,
        }
    }

    pub fn with_filter(mut self, f: PerceptionFilter) -> Self {
        self.filter = f;
        self
    }

    pub fn with_memory(mut self, m: AgentMemory) -> Self {
        self.memory = m;
        self
    }

    pub fn with_max_candidates(mut self, n: usize) -> Self {
        self.max_candidates = n.max(1);
        self
    }

    /// perceive 阶段（#04）：对传入的 raw perception 应用感知过滤。
    ///
    /// 通常上游会把从 ECS/WorldSnapshot 提取的完整视图丢进来，这里剪裁到
    /// Agent 视野内。若 raw perception 已经是"角色视角"（例如 Phase 1
    /// ECS 已经做过 sight 剪裁），可以直接透传。
    pub fn perceive(&self, raw: &Perception) -> Perception {
        raw.filtered(&self.filter)
    }

    /// act 阶段（#06）：挑最优行动。
    pub fn act(&self, candidates: &[CandidateAction], tick: u64) -> AgentAction {
        pick_best_action(&self.character_id, candidates, tick, self.fallback_wait)
    }
}

/// evaluate 阶段（#05）：把感知 + 记忆递交 Coding Agent，取回候选列表。
///
/// 参数 `world_dir` 是 backend 的工作目录；`request_id` 用于日志与去重，
/// 建议 caller 自己传（例如 `"turn-<tick>-<char>"`）。
pub async fn evaluate_candidates(
    world_dir: &Path,
    backend: &dyn CodingAgentBackend,
    agent: &CharacterAgent,
    perception: &Perception,
    request_id: impl Into<String>,
) -> Result<Vec<CandidateAction>, CharacterTurnError> {
    let request_id = request_id.into();
    let prompt = render_evaluate_prompt(agent, perception);

    let invocation = AgentInvocation {
        id: request_id.clone(),
        world_dir: world_dir.to_path_buf(),
        prompt,
        attachments: Vec::new(),
        expected_outputs: vec![std::path::PathBuf::from("inbox/response.txt")],
    };

    let reply = backend
        .invoke(invocation)
        .await
        .map_err(CharacterTurnError::Backend)?;

    if reply.kind == AgentReplyKind::Aborted {
        return Err(CharacterTurnError::Aborted);
    }

    // Coding Agent 会把内容写到 inbox/response.txt。为了在 Mock / File-watch
    // 两种通道下都能工作，我们优先读 produced_files；若为空 fallback 到
    // 约定路径 inbox/response.txt。
    let response_path = reply
        .produced_files
        .into_iter()
        .find(|p| {
            p.file_name()
                .and_then(|s| s.to_str())
                .map(|s| s == "response.txt")
                .unwrap_or(false)
        })
        .unwrap_or_else(|| world_dir.join("inbox").join("response.txt"));

    let raw = std::fs::read_to_string(&response_path)
        .map_err(CharacterTurnError::Io)?;

    parse_candidates(&raw, agent.max_candidates)
}

/// perceive → evaluate → act 一站式驱动。返回 `CharacterTurnOutcome`。
pub async fn run_character_turn(
    world_dir: &Path,
    backend: &dyn CodingAgentBackend,
    agent: &CharacterAgent,
    raw_perception: &Perception,
    tick: u64,
    request_id: impl Into<String>,
) -> Result<CharacterTurnOutcome, CharacterTurnError> {
    let perception = agent.perceive(raw_perception);
    let candidates =
        evaluate_candidates(world_dir, backend, agent, &perception, request_id).await?;
    let action = agent.act(&candidates, tick);
    Ok(CharacterTurnOutcome {
        perception,
        candidates,
        action,
    })
}

/// perceive/evaluate/act 全流程结果。
#[derive(Debug, Clone)]
pub struct CharacterTurnOutcome {
    pub perception: Perception,
    pub candidates: Vec<CandidateAction>,
    pub action: AgentAction,
}

/// 挑选最优行动 —— 简单策略：weight 最高；平局取最先出现的；空列表退化 Wait。
pub fn pick_best_action(
    actor: &str,
    candidates: &[CandidateAction],
    tick: u64,
    fallback_wait: bool,
) -> AgentAction {
    if candidates.is_empty() {
        let wait = CandidateAction::new(format!("{actor}-wait"), ActionKind::Wait);
        let reason = if fallback_wait {
            "no candidates → fallback wait"
        } else {
            "no candidates"
        };
        return AgentAction::new(actor, wait).with_reason(reason).at_tick(tick);
    }

    // 找 max weight；用 `partial_cmp` 处理 NaN。
    let (idx, _) = candidates
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| {
            a.weight
                .partial_cmp(&b.weight)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .expect("candidates non-empty");

    let chosen = candidates[idx].clone();
    let reason = format!(
        "highest weight ({:.2}) among {} candidate(s)",
        chosen.weight,
        candidates.len()
    );
    AgentAction::new(actor, chosen).with_reason(reason).at_tick(tick)
}

/// 渲染 evaluate prompt。契约：
///
/// ```text
/// <CharacterEvaluate>{
///   "actor": "hero",
///   "name": "少年",
///   "perception": {...},
///   "memory": [{"summary":"..."}, ...]
/// }</CharacterEvaluate>
///
/// 请你以"角色扮演决策 Agent"身份，输出 1-N 个候选行动（不超过 {N} 个），
/// 严格用单行 JSON: {"candidates":[...CandidateAction...]}。
/// CandidateAction schema:
///   { "id": string,
///     "kind": {"kind":"speak"|"move"|"interact"|"observe"|"wait"|"use"|"custom","name":"..."},
///     "target": string|null,
///     "payload": string,
///     "motivation": snake_case,
///     "emotion": snake_case,
///     "weight": 0.0..=1.0,
///     "success_probability": 0.0..=1.0 }
/// ```
pub fn render_evaluate_prompt(agent: &CharacterAgent, perception: &Perception) -> String {
    let memory_summaries: Vec<serde_json::Value> = agent
        .memory
        .top_summaries(6)
        .iter()
        .map(|m| {
            serde_json::json!({
                "id": m.id,
                "kind": format!("{:?}", m.kind).to_lowercase(),
                "summary": m.summary,
                "subjects": m.subjects,
                "salience": m.salience,
            })
        })
        .collect();

    let payload = serde_json::json!({
        "actor": agent.character_id,
        "name": agent.name,
        "perception": perception,
        "memory": memory_summaries,
    });
    // to_string 保证是单行 JSON —— prompt 里我们喜欢紧凑格式，避免 Agent 抖动。
    let payload_str = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string());

    format!(
        "<CharacterEvaluate>{payload}</CharacterEvaluate>\n\
你正在扮演一位名叫「{name}」的角色。请依据感知与记忆，输出 1 到 {max} 个候选行动。\n\
输出**必须**是单行 JSON，结构如下：\n\
{{\"candidates\":[{{\"id\":\"a1\",\"kind\":{{\"kind\":\"speak\"}},\"target\":\"player\",\"payload\":\"…\",\"motivation\":\"curiosity\",\"emotion\":\"calm\",\"weight\":0.7,\"success_probability\":0.9}}]}}\n\
- kind 可取：speak / move / interact / observe / wait / use / {{\"kind\":\"custom\",\"name\":\"...\"}}\n\
- motivation：unspecified/curiosity/duty/fear/anger/affection/self_preservation/greed/justice/vengeance/loyalty/boredom\n\
- emotion：neutral/joyful/sad/angry/fearful/surprised/disgusted/calm/anxious/determined\n\
- weight 与 success_probability 都是 0.0-1.0；写不出请填 0。\n\
- 只输出该 JSON，不要 markdown 代码块。\n",
        payload = payload_str,
        name = agent.name,
        max = agent.max_candidates,
    )
}

/// 解析 Coding Agent 的回复。允许两种格式：
/// 1. 直接是 `{"candidates":[...]}` 单行 JSON；
/// 2. 文本里嵌了 `{"candidates":[...]}` —— 我们做一次 substring 抓取。
///
/// 超过 `max` 的候选会被截断。
pub fn parse_candidates(raw: &str, max: usize) -> Result<Vec<CandidateAction>, CharacterTurnError> {
    let trimmed = raw.trim();
    let json_str = if trimmed.starts_with('{') {
        trimmed.to_string()
    } else {
        let start = trimmed.find('{').ok_or_else(|| {
            CharacterTurnError::BadResponse("no '{' in response".into())
        })?;
        let end = trimmed.rfind('}').ok_or_else(|| {
            CharacterTurnError::BadResponse("no '}' in response".into())
        })?;
        if end <= start {
            return Err(CharacterTurnError::BadResponse(
                "malformed braces".into(),
            ));
        }
        trimmed[start..=end].to_string()
    };

    #[derive(Deserialize)]
    struct Wire {
        #[serde(default)]
        candidates: Vec<CandidateAction>,
    }

    let wire: Wire = serde_json::from_str(&json_str)
        .map_err(|e| CharacterTurnError::BadResponse(format!("parse: {e}")))?;

    let mut list = wire.candidates;
    if list.len() > max {
        list.truncate(max);
    }
    Ok(list)
}

/// 用于在 UI/日志中区分不同失败原因。
#[derive(Debug, Error)]
pub enum CharacterTurnError {
    #[error("Coding Agent 失败：{0}")]
    Backend(#[from] BackendError),
    #[error("响应文件 IO 失败：{0}")]
    Io(#[from] std::io::Error),
    #[error("响应格式非法：{0}")]
    BadResponse(String),
    #[error("Coding Agent 主动中止")]
    Aborted,
}

/// 序列化外表 —— 便于日志记录。
#[derive(Debug, Serialize, Deserialize)]
pub struct EvaluateWirePayload {
    pub actor: String,
    pub name: String,
    pub perception: Perception,
    pub memory: Vec<serde_json::Value>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::action::{Emotion, Motivation};
    use crate::agent::perception::{PerceivedCharacter, Position, SelfState};

    fn cand(id: &str, kind: ActionKind, w: f32) -> CandidateAction {
        CandidateAction::new(id, kind).with_weight(w)
    }

    #[test]
    fn pick_best_returns_highest_weight() {
        let list = vec![
            cand("a", ActionKind::Speak, 0.3),
            cand("b", ActionKind::Move, 0.9),
            cand("c", ActionKind::Wait, 0.5),
        ];
        let a = pick_best_action("hero", &list, 5, true);
        assert_eq!(a.action.id, "b");
        assert_eq!(a.at_tick, 5);
    }

    #[test]
    fn pick_best_falls_back_to_wait_on_empty() {
        let a = pick_best_action("hero", &[], 7, true);
        assert!(matches!(a.action.kind, ActionKind::Wait));
        assert_eq!(a.action.id, "hero-wait");
        assert_eq!(a.at_tick, 7);
    }

    #[test]
    fn parse_candidates_accepts_direct_json() {
        let s = r#"{"candidates":[{"id":"a1","kind":{"kind":"speak"},"target":"player","payload":"hi","motivation":"curiosity","emotion":"calm","weight":0.7,"success_probability":0.9}]}"#;
        let list = parse_candidates(s, 5).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "a1");
        assert_eq!(list[0].motivation, Motivation::Curiosity);
        assert_eq!(list[0].emotion, Emotion::Calm);
    }

    #[test]
    fn parse_candidates_extracts_from_prose() {
        let s = "Sure! Here is the JSON:\n{\"candidates\":[]}\nend.";
        let list = parse_candidates(s, 5).unwrap();
        assert!(list.is_empty());
    }

    #[test]
    fn parse_candidates_truncates_to_max() {
        let s = r#"{"candidates":[
            {"id":"a","kind":{"kind":"wait"},"target":null,"payload":"","motivation":"unspecified","emotion":"neutral","weight":0.1,"success_probability":0.0},
            {"id":"b","kind":{"kind":"wait"},"target":null,"payload":"","motivation":"unspecified","emotion":"neutral","weight":0.2,"success_probability":0.0},
            {"id":"c","kind":{"kind":"wait"},"target":null,"payload":"","motivation":"unspecified","emotion":"neutral","weight":0.3,"success_probability":0.0}
        ]}"#;
        let list = parse_candidates(s, 2).unwrap();
        assert_eq!(list.len(), 2);
    }

    #[test]
    fn parse_candidates_rejects_bad_json() {
        let err = parse_candidates("not json at all", 5).unwrap_err();
        assert!(matches!(err, CharacterTurnError::BadResponse(_)));
    }

    #[test]
    fn character_agent_perceive_applies_filter() {
        let agent = CharacterAgent::new("hero", "少年")
            .with_filter(PerceptionFilter::default().with_sight(5.0));
        let mut raw = Perception {
            self_state: SelfState {
                character_id: "hero".into(),
                name: "少年".into(),
                position: Position::default(),
                ..Default::default()
            },
            ..Default::default()
        };
        raw.visible_characters.push(PerceivedCharacter {
            character_id: "near".into(),
            name: "近".into(),
            position: Position::new(1.0, 0.0),
            ..Default::default()
        });
        raw.visible_characters.push(PerceivedCharacter {
            character_id: "far".into(),
            name: "远".into(),
            position: Position::new(100.0, 0.0),
            ..Default::default()
        });
        let cut = agent.perceive(&raw);
        assert_eq!(cut.visible_characters.len(), 1);
        assert_eq!(cut.visible_characters[0].character_id, "near");
    }

    #[test]
    fn render_evaluate_prompt_embeds_actor_and_output_contract() {
        let agent = CharacterAgent::new("hero", "少年").with_max_candidates(3);
        let p = Perception::default();
        let s = render_evaluate_prompt(&agent, &p);
        assert!(s.contains("<CharacterEvaluate>"));
        assert!(s.contains("</CharacterEvaluate>"));
        assert!(s.contains("hero"));
        assert!(s.contains("candidates"));
        assert!(s.contains("到 3 个"));
    }
}
