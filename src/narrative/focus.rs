//! FocusStrategy + focus selection —— Phase 4.3 #17 / #18。
//!
//! NarrativeAgent 每 Tick 从事件流里挑 1–2 个焦点事件写入 snapshot 供
//! Coding Agent 参考。我们提供四种策略：
//!
//! - `MostRecent`：按 tick 降序取前 N；
//! - `HighestWeight`：按 weight 降序取前 N；
//! - `CharacterCentered { character_id }`：只考虑 subject 里出现指定角色
//!    的事件，剩下退化到 HighestWeight；
//! - `PlayerCentered`：只考虑标记 `is_player_involved` 或 subject 命中
//!    "player" 的事件。
//!
//! 该函数接受一段可迭代的 `PerceivedEvent`，返回被挑中的引用切片
//! （不复制），方便调用方拼 prompt / 落盘 snapshot。

use serde::{Deserialize, Serialize};

use crate::agent::perception::PerceivedEvent;

/// 焦点选择策略。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FocusStrategy {
    /// 最近发生的事件。
    MostRecent,
    /// 权重最高的事件。
    HighestWeight,
    /// 围绕特定角色。`character_id` 必须匹配事件 subjects 或 kind 中的某项。
    CharacterCentered { character_id: String },
    /// 围绕玩家：`is_player_involved` 或 subject 命中给定 `player_id`。
    PlayerCentered { player_id: String },
}

impl Default for FocusStrategy {
    fn default() -> Self {
        Self::HighestWeight
    }
}

impl FocusStrategy {
    /// 简短标签，便于日志与 UI。
    pub fn label(&self) -> &'static str {
        match self {
            Self::MostRecent => "most_recent",
            Self::HighestWeight => "highest_weight",
            Self::CharacterCentered { .. } => "character_centered",
            Self::PlayerCentered { .. } => "player_centered",
        }
    }
}

/// 判断某事件是否与某个角色/玩家相关。
///
/// 匹配规则：
/// - kind 完全等于目标；
/// - summary 包含 `subject`（子串命中）；
/// - subject 出现在 event.summary 或 event.kind 里 —— 保留 API 但 PerceivedEvent
///   目前没有 `subjects` 字段；这个函数因此只做 kind + summary 匹配。
pub fn event_mentions(event: &PerceivedEvent, subject: &str) -> bool {
    if subject.is_empty() {
        return false;
    }
    event.kind == subject
        || event.summary.contains(subject)
        || event.event_id.contains(subject)
}

/// 从事件流按策略挑焦点。返回原切片下标（升序）供调用方引用原数据。
///
/// `limit`：至多返回多少条（推荐 1–2）。
pub fn select_focus_indices(
    events: &[PerceivedEvent],
    strategy: &FocusStrategy,
    limit: usize,
) -> Vec<usize> {
    if events.is_empty() || limit == 0 {
        return Vec::new();
    }

    let candidates: Vec<(usize, &PerceivedEvent)> = match strategy {
        FocusStrategy::MostRecent => events.iter().enumerate().collect(),
        FocusStrategy::HighestWeight => events.iter().enumerate().collect(),
        FocusStrategy::CharacterCentered { character_id } => events
            .iter()
            .enumerate()
            .filter(|(_, e)| event_mentions(e, character_id))
            .collect(),
        FocusStrategy::PlayerCentered { player_id } => events
            .iter()
            .enumerate()
            .filter(|(_, e)| event_mentions(e, player_id) || event_mentions(e, "player"))
            .collect(),
    };

    let mut scored: Vec<(usize, f32, u64)> = candidates
        .into_iter()
        .map(|(idx, e)| (idx, e.weight, e.at_tick))
        .collect();

    match strategy {
        FocusStrategy::MostRecent => {
            scored.sort_by(|a, b| b.2.cmp(&a.2).then(b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal)));
        }
        FocusStrategy::HighestWeight
        | FocusStrategy::CharacterCentered { .. }
        | FocusStrategy::PlayerCentered { .. } => {
            scored.sort_by(|a, b| {
                b.1.partial_cmp(&a.1)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(b.2.cmp(&a.2))
            });
        }
    }

    scored.truncate(limit);
    // 稳定顺序：按原始 index 升序
    let mut out: Vec<usize> = scored.into_iter().map(|(i, _, _)| i).collect();
    out.sort_unstable();
    out
}

/// 挑好焦点后，返回引用切片；调用方通常再 clone 或直接引用。
pub fn select_focus<'a>(
    events: &'a [PerceivedEvent],
    strategy: &FocusStrategy,
    limit: usize,
) -> Vec<&'a PerceivedEvent> {
    select_focus_indices(events, strategy, limit)
        .into_iter()
        .map(|i| &events[i])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::perception::Position;

    fn ev(id: &str, tick: u64, weight: f32) -> PerceivedEvent {
        PerceivedEvent {
            event_id: id.into(),
            kind: "generic".into(),
            summary: id.into(),
            origin: Some(Position::default()),
            weight,
            at_tick: tick,
        }
    }

    fn ev_with_kind(id: &str, kind: &str, tick: u64, weight: f32) -> PerceivedEvent {
        PerceivedEvent {
            event_id: id.into(),
            kind: kind.into(),
            summary: id.into(),
            origin: None,
            weight,
            at_tick: tick,
        }
    }

    #[test]
    fn most_recent_returns_highest_tick_first() {
        let list = vec![ev("a", 1, 0.9), ev("b", 5, 0.1), ev("c", 3, 0.5)];
        let idx = select_focus_indices(&list, &FocusStrategy::MostRecent, 2);
        // 应挑 b(5) + c(3) → 排序后按 index 升序：[2, 1]
        assert_eq!(idx, vec![1, 2]);
    }

    #[test]
    fn highest_weight_uses_weight_first_then_tick() {
        let list = vec![ev("a", 1, 0.9), ev("b", 5, 0.1), ev("c", 3, 0.9)];
        let idx = select_focus_indices(&list, &FocusStrategy::HighestWeight, 2);
        // 两个 0.9 分数，tick 大的优先 → c(3) 与 a(1)
        assert_eq!(idx, vec![0, 2]);
    }

    #[test]
    fn character_centered_filters_and_ranks() {
        let list = vec![
            ev_with_kind("a", "wolf.howl", 1, 0.4),
            ev_with_kind("b", "hero.strike", 2, 0.7),
            ev_with_kind("c", "wolf.attack", 3, 0.9),
            ev_with_kind("d", "raven.flap", 4, 0.5),
        ];
        let idx = select_focus_indices(
            &list,
            &FocusStrategy::CharacterCentered {
                character_id: "wolf".into(),
            },
            2,
        );
        // 命中 a/c；权重 c(0.9) > a(0.4)，limit=2 → [0, 2]
        assert_eq!(idx, vec![0, 2]);
    }

    #[test]
    fn player_centered_matches_player_keyword() {
        let list = vec![
            ev_with_kind("a", "npc.talk", 1, 0.3),
            PerceivedEvent {
                event_id: "b".into(),
                kind: "action".into(),
                summary: "player 拾起了石头".into(),
                origin: None,
                weight: 0.6,
                at_tick: 2,
            },
        ];
        let idx = select_focus_indices(
            &list,
            &FocusStrategy::PlayerCentered {
                player_id: "player".into(),
            },
            2,
        );
        assert_eq!(idx, vec![1]);
    }

    #[test]
    fn empty_input_returns_empty() {
        let out = select_focus_indices(&[], &FocusStrategy::HighestWeight, 3);
        assert!(out.is_empty());
    }

    #[test]
    fn limit_zero_returns_empty() {
        let list = vec![ev("a", 1, 0.9)];
        assert!(select_focus_indices(&list, &FocusStrategy::HighestWeight, 0).is_empty());
    }

    #[test]
    fn select_focus_returns_refs_in_original_order() {
        let list = vec![ev("a", 1, 0.9), ev("b", 5, 0.5), ev("c", 3, 0.7)];
        let refs = select_focus(&list, &FocusStrategy::HighestWeight, 2);
        // 权重排序：a(0.9) c(0.7) —— 稳定顺序按 index：[0,2]
        assert_eq!(refs.len(), 2);
        assert_eq!(refs[0].event_id, "a");
        assert_eq!(refs[1].event_id, "c");
    }

    #[test]
    fn strategy_label_covers_all_variants() {
        assert_eq!(FocusStrategy::MostRecent.label(), "most_recent");
        assert_eq!(FocusStrategy::HighestWeight.label(), "highest_weight");
        assert_eq!(
            FocusStrategy::CharacterCentered {
                character_id: "x".into()
            }
            .label(),
            "character_centered"
        );
        assert_eq!(
            FocusStrategy::PlayerCentered {
                player_id: "p".into()
            }
            .label(),
            "player_centered"
        );
    }
}
