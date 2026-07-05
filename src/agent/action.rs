//! CandidateAction / AgentAction — Agent 行动数据类型（Phase 4.1 #02 / #03）。
//!
//! Agent 的输出是"候选行动"列表；`act` 阶段挑出唯一的 `AgentAction`，
//! 后续会转换为 `WorldEffect` 影响 ECS（Phase 1 ECS 完备后接入）。

use serde::{Deserialize, Serialize};

/// 单个候选行动。`evaluate` 阶段（Coding Agent）会返回一组，`act` 阶段挑一个。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CandidateAction {
    /// 稳定 id，方便日志与去重。
    pub id: String,
    pub kind: ActionKind,
    /// 目标对象 id（角色/地点/物品/势力/None）。
    #[serde(default)]
    pub target: Option<String>,
    /// 自由文本参数（例如 Speak 的台词，Move 的目标地点名）。
    #[serde(default)]
    pub payload: String,
    /// 动机描述（供叙事使用；便于人类审阅"为什么"）。
    #[serde(default)]
    pub motivation: Motivation,
    /// 情绪着色。
    #[serde(default)]
    pub emotion: Emotion,
    /// 评估权重 0.0..=1.0；`act` 阶段挑最高。
    #[serde(default)]
    pub weight: f32,
    /// 预估的成功概率 0.0..=1.0（可为 0 表示未知）。
    #[serde(default)]
    pub success_probability: f32,
}

impl CandidateAction {
    pub fn new(id: impl Into<String>, kind: ActionKind) -> Self {
        Self {
            id: id.into(),
            kind,
            target: None,
            payload: String::new(),
            motivation: Motivation::default(),
            emotion: Emotion::default(),
            weight: 0.0,
            success_probability: 0.0,
        }
    }

    pub fn with_target(mut self, target: impl Into<String>) -> Self {
        self.target = Some(target.into());
        self
    }

    pub fn with_payload(mut self, payload: impl Into<String>) -> Self {
        self.payload = payload.into();
        self
    }

    pub fn with_weight(mut self, w: f32) -> Self {
        self.weight = w.clamp(0.0, 1.0);
        self
    }

    pub fn with_motivation(mut self, m: Motivation) -> Self {
        self.motivation = m;
        self
    }

    pub fn with_emotion(mut self, e: Emotion) -> Self {
        self.emotion = e;
        self
    }
}

/// 行动类型。列表覆盖常见剧情动作，未穷尽可用 `Custom` 兜底。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ActionKind {
    /// 对话（含独白）。
    Speak,
    /// 移动到某处。
    Move,
    /// 与目标互动（拥抱/攻击/交易）。
    Interact,
    /// 观察 / 感知强化。
    Observe,
    /// 等待 / 静止。
    Wait,
    /// 使用技能或物品。
    Use,
    /// 自定义行为，通过 `payload` 传参。
    Custom { name: String },
}

impl ActionKind {
    /// 一个简短标签，便于日志与 UI。
    pub fn label(&self) -> &str {
        match self {
            Self::Speak => "speak",
            Self::Move => "move",
            Self::Interact => "interact",
            Self::Observe => "observe",
            Self::Wait => "wait",
            Self::Use => "use",
            Self::Custom { name } => name.as_str(),
        }
    }
}

/// 动机 —— 人物为什么做这件事。列举常见剧情动机；避免用自由文本，
/// 便于后续做人物性格统计与行为一致性分析。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Motivation {
    #[default]
    Unspecified,
    Curiosity,
    Duty,
    Fear,
    Anger,
    Affection,
    SelfPreservation,
    Greed,
    Justice,
    Vengeance,
    Loyalty,
    Boredom,
}

/// 情绪 —— 行动时的心境。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Emotion {
    #[default]
    Neutral,
    Joyful,
    Sad,
    Angry,
    Fearful,
    Surprised,
    Disgusted,
    Calm,
    Anxious,
    Determined,
}

/// 最终选定的行动（`act` 阶段输出）。
///
/// 未来可通过 `impl From<AgentAction> for WorldEffect` 桥接到 ECS。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AgentAction {
    /// 触发者角色 id。
    pub actor: String,
    /// 被挑中的候选行动。
    pub action: CandidateAction,
    /// 挑选时使用的评分理由（"最高权重"/"平局回退"/…）。
    #[serde(default)]
    pub decision_reason: String,
    /// 触发时的 tick。
    #[serde(default)]
    pub at_tick: u64,
}

impl AgentAction {
    pub fn new(actor: impl Into<String>, action: CandidateAction) -> Self {
        Self {
            actor: actor.into(),
            action,
            decision_reason: String::new(),
            at_tick: 0,
        }
    }

    pub fn with_reason(mut self, reason: impl Into<String>) -> Self {
        self.decision_reason = reason.into();
        self
    }

    pub fn at_tick(mut self, tick: u64) -> Self {
        self.at_tick = tick;
        self
    }

    /// 是否是"无行动"（Wait 且权重为 0）—— 上游可以选择不 emit 事件。
    pub fn is_idle(&self) -> bool {
        matches!(self.action.kind, ActionKind::Wait) && self.action.weight <= 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_builder_clamps_weight() {
        let c = CandidateAction::new("c1", ActionKind::Speak).with_weight(2.5);
        assert!((c.weight - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn action_kind_serialize_custom_variant() {
        let k = ActionKind::Custom { name: "pray".into() };
        let json = serde_json::to_string(&k).unwrap();
        // {"kind":"custom","name":"pray"}
        assert!(json.contains("\"custom\""));
        assert!(json.contains("\"pray\""));
        let back: ActionKind = serde_json::from_str(&json).unwrap();
        assert_eq!(back.label(), "pray");
    }

    #[test]
    fn candidate_serde_roundtrip_with_snake_case_kind() {
        let c = CandidateAction::new("c1", ActionKind::Speak)
            .with_target("player")
            .with_payload("你好。")
            .with_motivation(Motivation::Affection)
            .with_emotion(Emotion::Calm)
            .with_weight(0.8);
        let json = serde_json::to_string(&c).unwrap();
        assert!(json.contains("\"speak\""));
        let back: CandidateAction = serde_json::from_str(&json).unwrap();
        assert_eq!(back, c);
    }

    #[test]
    fn agent_action_is_idle_only_for_wait_zero_weight() {
        let wait = CandidateAction::new("a", ActionKind::Wait);
        let idle = AgentAction::new("hero", wait);
        assert!(idle.is_idle());

        let mut speak = CandidateAction::new("b", ActionKind::Speak);
        speak.weight = 0.0;
        let speaking = AgentAction::new("hero", speak);
        assert!(!speaking.is_idle());
    }

    #[test]
    fn agent_action_builder_carries_metadata() {
        let a = AgentAction::new("hero", CandidateAction::new("a", ActionKind::Move))
            .with_reason("highest weight")
            .at_tick(42);
        assert_eq!(a.at_tick, 42);
        assert_eq!(a.decision_reason, "highest weight");
    }
}
