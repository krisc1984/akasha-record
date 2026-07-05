//! Perception — Agent 感知层数据类型（Phase 4.1 #01 / #09）
//!
//! 从 `WorldSnapshot` 抽取而来，但本模块保持 headless：不依赖任何 ECS
//! entity，方便在无 Bevy App 情况下测试。ECS 层后续引入时再增加
//! `impl From<...>` 桥接。

use serde::{Deserialize, Serialize};

use super::action::Emotion;

/// 感知范围（默认 8.0，单位：抽象坐标）。
pub const DEFAULT_PERCEPTION_RANGE: f32 = 8.0;

/// Agent 单次感知的世界视图。
///
/// 由 `perceive` 阶段基于 `WorldSnapshot` + `PerceptionFilter` 生成。
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct Perception {
    /// 感知者自身状态。
    pub self_state: SelfState,
    /// 视野内的其他角色。
    #[serde(default)]
    pub visible_characters: Vec<PerceivedCharacter>,
    /// 感知到的世界事件（含最近未过滤掉的）。
    #[serde(default)]
    pub visible_events: Vec<PerceivedEvent>,
    /// 环境状态。
    pub environment: PerceivedEnvironment,
    /// 感知时的 tick（世界时钟）。
    #[serde(default)]
    pub at_tick: u64,
}

impl Perception {
    /// 判断感知是否为空（用作 evaluate 阶段的短路判断）。
    pub fn is_empty(&self) -> bool {
        self.visible_characters.is_empty() && self.visible_events.is_empty()
    }

    /// 视野中除自己以外的角色数。
    pub fn peer_count(&self) -> usize {
        self.visible_characters.len()
    }

    /// 通过 `PerceptionFilter` 剪裁一份感知。
    pub fn filtered(&self, filter: &PerceptionFilter) -> Perception {
        let center = self.self_state.position;
        Perception {
            self_state: self.self_state.clone(),
            visible_characters: self
                .visible_characters
                .iter()
                .filter(|c| filter.can_see_position(center, c.position))
                .cloned()
                .collect(),
            visible_events: self
                .visible_events
                .iter()
                .filter(|e| filter.can_see_event(center, e))
                .cloned()
                .collect(),
            environment: self.environment.clone(),
            at_tick: self.at_tick,
        }
    }
}

/// 感知者本身的状态。
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct SelfState {
    pub character_id: String,
    pub name: String,
    #[serde(default)]
    pub position: Position,
    /// 体力 / 生命等归一化到 0.0..=1.0 的自身向量。
    #[serde(default)]
    pub vitality: f32,
    /// 情绪快照（用于 evaluate 时保持人物一致性）。
    #[serde(default)]
    pub mood: Emotion,
    /// 玩家关系强度（-1.0..=1.0）。
    #[serde(default)]
    pub affinity_to_player: f32,
}

/// 视野中的另一位角色。
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct PerceivedCharacter {
    pub character_id: String,
    pub name: String,
    #[serde(default)]
    pub position: Position,
    /// 是否是玩家角色。
    #[serde(default)]
    pub is_player: bool,
    /// 观察到的表情/情绪（若已知）。
    #[serde(default)]
    pub apparent_mood: Option<Emotion>,
    /// 与感知者的距离（由 filter 计算填入，便于 evaluate 引用）。
    #[serde(default)]
    pub distance: f32,
}

/// 感知到的世界事件。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PerceivedEvent {
    pub event_id: String,
    pub kind: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub origin: Option<Position>,
    /// 重要性权重 0.0..=1.0，影响 focus 选择。
    #[serde(default)]
    pub weight: f32,
    #[serde(default)]
    pub at_tick: u64,
}

/// 环境（场景 / 天气 / 时段）。
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct PerceivedEnvironment {
    #[serde(default)]
    pub location_id: String,
    #[serde(default)]
    pub location_name: String,
    #[serde(default)]
    pub time_of_day: String,
    #[serde(default)]
    pub weather: String,
    #[serde(default)]
    pub ambience: String,
}

/// 抽象二维位置（够用于感知范围过滤；具体 ECS 可另存 `Vec3` 坐标）。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq)]
pub struct Position {
    pub x: f32,
    pub y: f32,
}

impl Position {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    /// 欧氏距离。
    pub fn distance_to(&self, other: Position) -> f32 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        (dx * dx + dy * dy).sqrt()
    }
}

/// 感知范围过滤器 —— Phase 4.1 #09。
///
/// 视力半径 `sight_radius` 用于角色/事件距离过滤；`hearing_radius`
/// 是可选的听觉半径（大于 sight，用于突发声响事件）。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct PerceptionFilter {
    pub sight_radius: f32,
    pub hearing_radius: f32,
    /// 是否忽略距离过滤（GM 视角 / 测试）。
    pub omniscient: bool,
}

impl Default for PerceptionFilter {
    fn default() -> Self {
        Self {
            sight_radius: DEFAULT_PERCEPTION_RANGE,
            hearing_radius: DEFAULT_PERCEPTION_RANGE * 1.5,
            omniscient: false,
        }
    }
}

impl PerceptionFilter {
    pub fn omniscient() -> Self {
        Self {
            omniscient: true,
            ..Default::default()
        }
    }

    pub fn with_sight(mut self, radius: f32) -> Self {
        self.sight_radius = radius;
        if self.hearing_radius < radius {
            self.hearing_radius = radius;
        }
        self
    }

    pub fn with_hearing(mut self, radius: f32) -> Self {
        self.hearing_radius = radius.max(self.sight_radius);
        self
    }

    pub fn can_see_position(&self, from: Position, target: Position) -> bool {
        if self.omniscient {
            return true;
        }
        from.distance_to(target) <= self.sight_radius
    }

    pub fn can_see_event(&self, from: Position, ev: &PerceivedEvent) -> bool {
        if self.omniscient {
            return true;
        }
        match ev.origin {
            Some(origin) => {
                let d = from.distance_to(origin);
                // 高权重事件通过 hearing 半径捕获（爆炸声、法术闪光等）
                if ev.weight >= 0.6 {
                    d <= self.hearing_radius
                } else {
                    d <= self.sight_radius
                }
            }
            None => true, // 无坐标事件默认全局广播（例如"天亮了"）
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn perceived(id: &str, x: f32, y: f32) -> PerceivedCharacter {
        PerceivedCharacter {
            character_id: id.into(),
            name: id.into(),
            position: Position::new(x, y),
            ..Default::default()
        }
    }

    fn event(id: &str, x: f32, y: f32, weight: f32) -> PerceivedEvent {
        PerceivedEvent {
            event_id: id.into(),
            kind: "test".into(),
            summary: id.into(),
            origin: Some(Position::new(x, y)),
            weight,
            at_tick: 0,
        }
    }

    #[test]
    fn position_distance_is_euclidean() {
        let a = Position::new(0.0, 0.0);
        let b = Position::new(3.0, 4.0);
        assert!((a.distance_to(b) - 5.0).abs() < f32::EPSILON);
    }

    #[test]
    fn filter_sight_excludes_far_characters() {
        let filter = PerceptionFilter::default().with_sight(5.0);
        let origin = Position::new(0.0, 0.0);
        assert!(filter.can_see_position(origin, Position::new(3.0, 4.0)));
        assert!(!filter.can_see_position(origin, Position::new(10.0, 0.0)));
    }

    #[test]
    fn filter_hearing_expands_high_weight_events() {
        let filter = PerceptionFilter::default().with_sight(5.0).with_hearing(15.0);
        let origin = Position::new(0.0, 0.0);
        let loud = event("boom", 12.0, 0.0, 0.9);
        let whisper = event("whisper", 12.0, 0.0, 0.1);
        assert!(filter.can_see_event(origin, &loud));
        assert!(!filter.can_see_event(origin, &whisper));
    }

    #[test]
    fn filter_no_origin_events_broadcast() {
        let filter = PerceptionFilter::default().with_sight(1.0);
        let dawn = PerceivedEvent {
            event_id: "dawn".into(),
            kind: "time".into(),
            summary: "".into(),
            origin: None,
            weight: 0.2,
            at_tick: 0,
        };
        assert!(filter.can_see_event(Position::default(), &dawn));
    }

    #[test]
    fn filter_omniscient_sees_all() {
        let filter = PerceptionFilter::omniscient();
        let far = Position::new(999.0, 999.0);
        assert!(filter.can_see_position(Position::default(), far));
    }

    #[test]
    fn perception_filtered_shrinks_characters_and_events() {
        let filter = PerceptionFilter::default().with_sight(5.0);
        let p = Perception {
            self_state: SelfState {
                position: Position::default(),
                ..Default::default()
            },
            visible_characters: vec![perceived("near", 2.0, 0.0), perceived("far", 20.0, 0.0)],
            visible_events: vec![event("here", 1.0, 0.0, 0.1), event("far", 20.0, 0.0, 0.1)],
            environment: PerceivedEnvironment::default(),
            at_tick: 0,
        };
        let out = p.filtered(&filter);
        assert_eq!(out.visible_characters.len(), 1);
        assert_eq!(out.visible_characters[0].character_id, "near");
        assert_eq!(out.visible_events.len(), 1);
        assert_eq!(out.visible_events[0].event_id, "here");
    }

    #[test]
    fn perception_is_empty_ignores_environment() {
        let p = Perception::default();
        assert!(p.is_empty());
    }

    #[test]
    fn perception_serde_roundtrip() {
        let mut p = Perception::default();
        p.self_state.character_id = "hero".into();
        p.self_state.name = "少年".into();
        p.visible_characters.push(perceived("师父", 1.0, 1.0));
        let json = serde_json::to_string(&p).unwrap();
        let back: Perception = serde_json::from_str(&json).unwrap();
        assert_eq!(back, p);
    }
}
