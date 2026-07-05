//! AgentMemory —— Phase 4.1 #07。
//!
//! 每个 Character/World Agent 都可持有一份记忆：对话摘要、事件快照、
//! 关系变化。带 **容量上限**（`capacity`）与 **重要性衰减**（每次插入所有
//! 记忆的 `salience *= decay`，跌到阈值以下的会被驱逐）。

use serde::{Deserialize, Serialize};

/// 记忆条目类型。用于日志/UI 区分不同来源。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MemoryKind {
    /// 对话摘要。
    Dialogue,
    /// 事件回忆（战斗/发现）。
    Event,
    /// 与其他角色关系变化。
    Relation,
    /// 自我反思（长期目标 / 心境）。
    Reflection,
}

/// 单条记忆。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MemoryEntry {
    /// 稳定 id，方便去重与调试。
    pub id: String,
    pub kind: MemoryKind,
    /// 简短摘要（用于渐进式上下文注入）。
    pub summary: String,
    /// 可选长文（"这段对话原文"）。
    #[serde(default)]
    pub detail: String,
    /// 重要性权重，随时间衰减 / 每次访问被 refresh。
    pub salience: f32,
    /// 创建 tick。
    pub at_tick: u64,
    /// 相关实体 id（其他角色 / 地点 / 事件）。
    #[serde(default)]
    pub subjects: Vec<String>,
}

impl MemoryEntry {
    pub fn new(id: impl Into<String>, kind: MemoryKind, summary: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            kind,
            summary: summary.into(),
            detail: String::new(),
            salience: 1.0,
            at_tick: 0,
            subjects: Vec::new(),
        }
    }

    pub fn with_detail(mut self, d: impl Into<String>) -> Self {
        self.detail = d.into();
        self
    }

    pub fn with_salience(mut self, s: f32) -> Self {
        self.salience = s.clamp(0.0, 1.0);
        self
    }

    pub fn with_subject(mut self, subject: impl Into<String>) -> Self {
        self.subjects.push(subject.into());
        self
    }

    pub fn at_tick(mut self, tick: u64) -> Self {
        self.at_tick = tick;
        self
    }
}

/// Agent 记忆容器。
///
/// - `capacity`：条目上限。溢出时按 salience 升序驱逐。
/// - `decay`：每次插入所有已有记忆 `salience *= decay`。默认 0.95。
/// - `salience_floor`：低于此值会被清理，默认 0.05。
///
/// 派生 `Resource` 便于后续挂到 ECS World。
#[derive(bevy::prelude::Resource, Debug, Clone, Serialize, Deserialize)]
pub struct AgentMemory {
    pub entries: Vec<MemoryEntry>,
    pub capacity: usize,
    pub decay: f32,
    pub salience_floor: f32,
}

impl Default for AgentMemory {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            capacity: DEFAULT_CAPACITY,
            decay: DEFAULT_DECAY,
            salience_floor: DEFAULT_FLOOR,
        }
    }
}

pub const DEFAULT_CAPACITY: usize = 64;
pub const DEFAULT_DECAY: f32 = 0.95;
pub const DEFAULT_FLOOR: f32 = 0.05;

impl AgentMemory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_capacity(cap: usize) -> Self {
        Self {
            capacity: cap.max(1),
            ..Self::default()
        }
    }

    pub fn with_decay(mut self, decay: f32) -> Self {
        self.decay = decay.clamp(0.0, 1.0);
        self
    }

    pub fn with_floor(mut self, floor: f32) -> Self {
        self.salience_floor = floor.clamp(0.0, 1.0);
        self
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 插入一条记忆。相同 id 视为更新（覆盖并刷新 salience）。
    pub fn insert(&mut self, entry: MemoryEntry) {
        self.age_all();
        if let Some(existing) = self.entries.iter_mut().find(|e| e.id == entry.id) {
            *existing = entry;
        } else {
            self.entries.push(entry);
        }
        self.prune();
    }

    /// 提升某条记忆的显著性（被访问 / 被 Agent 引用时调用）。
    pub fn reinforce(&mut self, id: &str, boost: f32) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.id == id) {
            e.salience = (e.salience + boost).clamp(0.0, 1.0);
        }
    }

    /// 手动触发一次衰减 + 清理，供后台"睡眠"或"时间跳转"场景使用。
    pub fn tick_decay(&mut self) {
        self.age_all();
        self.prune();
    }

    /// 按 salience 降序返回前 N 条摘要。用于 evaluate 阶段拼装 prompt。
    pub fn top_summaries(&self, n: usize) -> Vec<&MemoryEntry> {
        let mut refs: Vec<&MemoryEntry> = self.entries.iter().collect();
        refs.sort_by(|a, b| {
            b.salience
                .partial_cmp(&a.salience)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        refs.into_iter().take(n).collect()
    }

    /// 按类型筛选。
    pub fn by_kind(&self, kind: MemoryKind) -> impl Iterator<Item = &MemoryEntry> {
        self.entries.iter().filter(move |e| e.kind == kind)
    }

    /// 按关联对象查找 —— 便于叙事 recall "上次遇到 XX 时"。
    pub fn recall_about(&self, subject: &str) -> Vec<&MemoryEntry> {
        self.entries
            .iter()
            .filter(|e| e.subjects.iter().any(|s| s == subject))
            .collect()
    }

    /// 清空。
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    fn age_all(&mut self) {
        if self.decay >= 1.0 {
            return;
        }
        for e in &mut self.entries {
            e.salience *= self.decay;
        }
    }

    fn prune(&mut self) {
        // 先清理低于阈值的
        self.entries.retain(|e| e.salience >= self.salience_floor);
        // 再按容量修剪：保留 salience 最高的 capacity 条
        if self.entries.len() > self.capacity {
            self.entries.sort_by(|a, b| {
                b.salience
                    .partial_cmp(&a.salience)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            self.entries.truncate(self.capacity);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ent(id: &str, s: f32) -> MemoryEntry {
        MemoryEntry::new(id, MemoryKind::Event, format!("event {id}")).with_salience(s)
    }

    #[test]
    fn insert_within_capacity_keeps_all() {
        let mut m = AgentMemory::with_capacity(4).with_decay(1.0);
        for i in 0..4 {
            m.insert(ent(&format!("e{i}"), 1.0));
        }
        assert_eq!(m.len(), 4);
    }

    #[test]
    fn insert_over_capacity_evicts_lowest_salience() {
        let mut m = AgentMemory::with_capacity(3).with_decay(1.0);
        m.insert(ent("a", 0.9));
        m.insert(ent("b", 0.3));
        m.insert(ent("c", 0.7));
        m.insert(ent("d", 0.8));
        assert_eq!(m.len(), 3);
        assert!(m.entries.iter().all(|e| e.id != "b"));
    }

    #[test]
    fn decay_reduces_salience_each_insert() {
        let mut m = AgentMemory::with_capacity(8).with_decay(0.5).with_floor(0.0);
        m.insert(ent("a", 1.0));
        m.insert(ent("b", 1.0)); // 触发一次 decay
        let a = m.entries.iter().find(|e| e.id == "a").unwrap();
        assert!((a.salience - 0.5).abs() < 1e-6);
    }

    #[test]
    fn floor_evicts_stale_entries() {
        let mut m = AgentMemory::with_capacity(8).with_decay(0.5).with_floor(0.2);
        m.insert(ent("a", 0.3));
        m.insert(ent("b", 0.3)); // decay → a=0.15，低于 floor 应被清掉
        assert!(m.entries.iter().all(|e| e.id != "a"));
    }

    #[test]
    fn reinforce_boosts_and_clamps() {
        let mut m = AgentMemory::with_capacity(4).with_decay(1.0);
        m.insert(ent("a", 0.5));
        m.reinforce("a", 0.9);
        let s = m.entries[0].salience;
        assert!((s - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn top_summaries_returns_descending() {
        let mut m = AgentMemory::with_capacity(8).with_decay(1.0);
        m.insert(ent("low", 0.2));
        m.insert(ent("high", 0.9));
        m.insert(ent("mid", 0.5));
        let top = m.top_summaries(2);
        assert_eq!(top[0].id, "high");
        assert_eq!(top[1].id, "mid");
    }

    #[test]
    fn recall_about_matches_subject() {
        let mut m = AgentMemory::with_capacity(8).with_decay(1.0);
        let e = MemoryEntry::new("dlg1", MemoryKind::Dialogue, "遇到师父")
            .with_subject("师父")
            .with_salience(0.9);
        m.insert(e);
        assert_eq!(m.recall_about("师父").len(), 1);
        assert!(m.recall_about("无人").is_empty());
    }

    #[test]
    fn insert_same_id_updates_in_place() {
        let mut m = AgentMemory::with_capacity(4).with_decay(1.0);
        m.insert(ent("a", 0.4));
        m.insert(MemoryEntry::new("a", MemoryKind::Event, "updated").with_salience(0.9));
        assert_eq!(m.len(), 1);
        assert_eq!(m.entries[0].summary, "updated");
        assert!((m.entries[0].salience - 0.9).abs() < f32::EPSILON);
    }

    #[test]
    fn serde_roundtrip() {
        let mut m = AgentMemory::with_capacity(4);
        m.insert(ent("a", 0.6));
        let json = serde_json::to_string(&m).unwrap();
        let back: AgentMemory = serde_json::from_str(&json).unwrap();
        assert_eq!(back.entries, m.entries);
        assert_eq!(back.capacity, m.capacity);
    }
}
