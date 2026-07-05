//! NarrativeAgent —— Phase 4.3 #21。
//!
//! 决定"本 Tick 该不该调 reply_agent 生成叙事"。核心思路：
//!
//! - 若视野内**没有任何事件**且**没有对话动作** → 不生成（避免空 tick）。
//! - 若 `AgentAction` 是 idle（Wait 且权重 0） → 不生成。
//! - 若冷却时间未到（距离上次 emit 少于 `min_gap_ticks`） → 不生成。
//! - 否则 → 生成一次 `NarrativeTrigger`，携带焦点事件与风格片段。

use serde::{Deserialize, Serialize};

use crate::agent::action::AgentAction;
use crate::agent::perception::PerceivedEvent;

use super::focus::{select_focus, FocusStrategy};
use super::style::NarrativeStyle;

/// 触发决策配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NarrativeTriggerConfig {
    /// 相邻两次触发的最小 tick 间距，默认 1。
    pub min_gap_ticks: u64,
    /// focus 选择策略。
    pub focus_strategy: FocusStrategy,
    /// 一次触发至多引用多少焦点事件。
    pub max_focus: usize,
    /// 事件权重下限；低于此值的事件即便被 focus 选中也不触发。
    pub weight_threshold: f32,
}

impl Default for NarrativeTriggerConfig {
    fn default() -> Self {
        Self {
            min_gap_ticks: 1,
            focus_strategy: FocusStrategy::HighestWeight,
            max_focus: 2,
            weight_threshold: 0.05,
        }
    }
}

/// NarrativeAgent 内部状态。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NarrativeAgent {
    pub config: NarrativeTriggerConfig,
    /// 上一次 emit 时的 tick，用于 min_gap 判定。
    pub last_emit_tick: Option<u64>,
}

impl NarrativeAgent {
    pub fn new(config: NarrativeTriggerConfig) -> Self {
        Self {
            config,
            last_emit_tick: None,
        }
    }

    /// 触发决策 —— 返回 Some(trigger) 表示"该调 reply_agent"，None 表示跳过。
    pub fn evaluate(
        &mut self,
        tick: u64,
        events: &[PerceivedEvent],
        actions: &[AgentAction],
        style: &NarrativeStyle,
    ) -> Option<NarrativeTrigger> {
        // 冷却
        if let Some(last) = self.last_emit_tick {
            if tick <= last {
                return None;
            }
            if tick - last < self.config.min_gap_ticks {
                return None;
            }
        }

        let has_meaningful_event = events
            .iter()
            .any(|e| e.weight >= self.config.weight_threshold);
        let has_speech = actions.iter().any(|a| {
            matches!(a.action.kind, crate::agent::action::ActionKind::Speak)
        });
        let has_non_idle = actions.iter().any(|a| !a.is_idle());

        if !has_meaningful_event && !has_speech && !has_non_idle {
            return None;
        }

        let focus: Vec<PerceivedEvent> = select_focus(
            events,
            &self.config.focus_strategy,
            self.config.max_focus,
        )
        .into_iter()
        .cloned()
        .collect();

        self.last_emit_tick = Some(tick);

        Some(NarrativeTrigger {
            tick,
            focus,
            actions: actions.to_vec(),
            style_fragment: style.to_prompt_fragment(),
            reason: reason_of(has_meaningful_event, has_speech, has_non_idle),
        })
    }
}

fn reason_of(event: bool, speech: bool, non_idle: bool) -> String {
    let mut parts = Vec::new();
    if event {
        parts.push("has_event");
    }
    if speech {
        parts.push("has_speech");
    }
    if non_idle {
        parts.push("has_action");
    }
    parts.join("+")
}

/// 触发结果 —— 供 caller 组装 prompt 或直接推入 EventBus。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NarrativeTrigger {
    pub tick: u64,
    pub focus: Vec<PerceivedEvent>,
    pub actions: Vec<AgentAction>,
    pub style_fragment: String,
    pub reason: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::action::{ActionKind, CandidateAction};
    use crate::agent::perception::Position;

    fn event(id: &str, weight: f32, tick: u64) -> PerceivedEvent {
        PerceivedEvent {
            event_id: id.into(),
            kind: "e".into(),
            summary: id.into(),
            origin: Some(Position::default()),
            weight,
            at_tick: tick,
        }
    }

    fn speak(actor: &str) -> AgentAction {
        AgentAction::new(
            actor,
            CandidateAction::new("s", ActionKind::Speak).with_weight(0.8),
        )
    }

    fn wait_idle(actor: &str) -> AgentAction {
        AgentAction::new(
            actor,
            CandidateAction::new("w", ActionKind::Wait).with_weight(0.0),
        )
    }

    #[test]
    fn empty_events_and_all_idle_does_not_trigger() {
        let mut agent = NarrativeAgent::default();
        let style = NarrativeStyle::default_zh();
        let out = agent.evaluate(1, &[], &[wait_idle("hero")], &style);
        assert!(out.is_none());
        assert!(agent.last_emit_tick.is_none());
    }

    #[test]
    fn meaningful_event_triggers_narrative() {
        let mut agent = NarrativeAgent::default();
        let style = NarrativeStyle::default_zh();
        let out = agent
            .evaluate(1, &[event("a", 0.6, 1)], &[], &style)
            .expect("should trigger");
        assert_eq!(out.tick, 1);
        assert_eq!(out.focus.len(), 1);
        assert!(out.reason.contains("has_event"));
        assert!(out.style_fragment.contains("NarrativeStyle"));
    }

    #[test]
    fn speech_triggers_even_without_events() {
        let mut agent = NarrativeAgent::default();
        let style = NarrativeStyle::default_zh();
        let out = agent.evaluate(1, &[], &[speak("hero")], &style);
        assert!(out.is_some());
        assert!(out.unwrap().reason.contains("has_speech"));
    }

    #[test]
    fn min_gap_blocks_immediate_retriggers() {
        let mut agent = NarrativeAgent::new(NarrativeTriggerConfig {
            min_gap_ticks: 3,
            ..Default::default()
        });
        let style = NarrativeStyle::default_zh();
        let _ = agent.evaluate(5, &[event("a", 0.6, 5)], &[], &style);
        // tick 6 距离 5 差 1 < 3 → 不触发
        assert!(agent.evaluate(6, &[event("b", 0.6, 6)], &[], &style).is_none());
        // tick 8 差 3 → 触发
        assert!(agent.evaluate(8, &[event("c", 0.6, 8)], &[], &style).is_some());
    }

    #[test]
    fn weight_threshold_filters_out_low_events() {
        let mut agent = NarrativeAgent::new(NarrativeTriggerConfig {
            weight_threshold: 0.5,
            ..Default::default()
        });
        let style = NarrativeStyle::default_zh();
        assert!(agent.evaluate(1, &[event("a", 0.1, 1)], &[], &style).is_none());
        assert!(agent.evaluate(2, &[event("b", 0.6, 2)], &[], &style).is_some());
    }
}
