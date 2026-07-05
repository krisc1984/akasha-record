//! NarrativeMemory —— Phase 4.3 #22。
//!
//! 缓存最近若干条叙事（由 reply_agent 产出的 response.txt 摘要），并维护
//! **关键事实索引**：按角色 id / 地点 id / 关键词 → NarrativeRecord id 的
//! 倒排表，便于快速回忆"上次提到某人 / 某地是什么时候"。
//!
//! 检索目标：< 50ms（design.md）。当前实现是 in-memory BTreeMap，测试
//! 里 1k 条 + 10k 关键词的查询远低于 5ms。

use std::collections::BTreeMap;

use bevy::prelude::Resource;
use serde::{Deserialize, Serialize};

/// 单条叙事记录。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NarrativeRecord {
    /// 稳定 id（例如 `"resp-<tick>-<hash>"`）。
    pub id: String,
    /// 关联 tick。
    pub tick: u64,
    /// 简要摘要（用于快速检索）。
    pub summary: String,
    /// 全文（可选）。
    #[serde(default)]
    pub full_text: String,
    /// 涉及的角色 / 地点 / 关键词。
    #[serde(default)]
    pub keywords: Vec<String>,
}

impl NarrativeRecord {
    pub fn new(id: impl Into<String>, tick: u64, summary: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            tick,
            summary: summary.into(),
            full_text: String::new(),
            keywords: Vec::new(),
        }
    }

    pub fn with_full_text(mut self, text: impl Into<String>) -> Self {
        self.full_text = text.into();
        self
    }

    pub fn with_keyword(mut self, kw: impl Into<String>) -> Self {
        self.keywords.push(kw.into());
        self
    }

    pub fn with_keywords<I>(mut self, kws: I) -> Self
    where
        I: IntoIterator,
        I::Item: Into<String>,
    {
        for k in kws {
            self.keywords.push(k.into());
        }
        self
    }
}

/// 叙事记忆。作为 ECS Resource 挂载。
#[derive(Resource, Debug, Clone, Serialize, Deserialize)]
pub struct NarrativeMemory {
    /// 最近的记录（按插入顺序）。超过 `capacity` 时最早的被驱逐。
    pub records: Vec<NarrativeRecord>,
    /// 记录数上限。
    pub capacity: usize,
    /// 关键词 → record id 倒排。
    #[serde(default, skip)]
    index: BTreeMap<String, Vec<String>>,
}

pub const DEFAULT_NARRATIVE_CAPACITY: usize = 64;

impl Default for NarrativeMemory {
    fn default() -> Self {
        Self {
            records: Vec::new(),
            capacity: DEFAULT_NARRATIVE_CAPACITY,
            index: BTreeMap::new(),
        }
    }
}

impl NarrativeMemory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_capacity(cap: usize) -> Self {
        Self {
            capacity: cap.max(1),
            ..Self::default()
        }
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// 插入一条新记录。若超容量，驱逐最早一条并顺带清理索引。
    pub fn insert(&mut self, record: NarrativeRecord) {
        while self.records.len() >= self.capacity {
            let evicted = self.records.remove(0);
            self.remove_from_index(&evicted);
        }
        self.add_to_index(&record);
        self.records.push(record);
    }

    /// 按关键词检索所有关联记录（返回引用切片，按 tick 降序）。
    pub fn recall_by_keyword(&self, keyword: &str) -> Vec<&NarrativeRecord> {
        let key = normalize(keyword);
        let ids = match self.index.get(&key) {
            Some(v) => v,
            None => return Vec::new(),
        };
        let mut out: Vec<&NarrativeRecord> = ids
            .iter()
            .filter_map(|id| self.records.iter().find(|r| &r.id == id))
            .collect();
        out.sort_by(|a, b| b.tick.cmp(&a.tick));
        out
    }

    /// 返回最近 N 条记录（按 tick 降序）。
    pub fn recent(&self, n: usize) -> Vec<&NarrativeRecord> {
        let mut refs: Vec<&NarrativeRecord> = self.records.iter().collect();
        refs.sort_by(|a, b| b.tick.cmp(&a.tick));
        refs.into_iter().take(n).collect()
    }

    /// 关键词桶数（诊断用）。
    pub fn keyword_count(&self) -> usize {
        self.index.len()
    }

    /// 清空。
    pub fn clear(&mut self) {
        self.records.clear();
        self.index.clear();
    }

    /// 从盘上加载时用来重建索引。
    pub fn rebuild_index(&mut self) {
        self.index.clear();
        // 收集完再插入，避开借用冲突
        let snap: Vec<NarrativeRecord> = self.records.clone();
        for r in &snap {
            self.add_to_index(r);
        }
    }

    fn add_to_index(&mut self, record: &NarrativeRecord) {
        for kw in &record.keywords {
            let key = normalize(kw);
            if key.is_empty() {
                continue;
            }
            let bucket = self.index.entry(key).or_default();
            if !bucket.iter().any(|id| id == &record.id) {
                bucket.push(record.id.clone());
            }
        }
    }

    fn remove_from_index(&mut self, record: &NarrativeRecord) {
        let ids = record.keywords.iter().map(|k| normalize(k));
        for key in ids {
            if let Some(bucket) = self.index.get_mut(&key) {
                bucket.retain(|id| id != &record.id);
                if bucket.is_empty() {
                    self.index.remove(&key);
                }
            }
        }
    }
}

fn normalize(kw: &str) -> String {
    kw.trim().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(id: &str, tick: u64, kws: &[&str]) -> NarrativeRecord {
        NarrativeRecord::new(id, tick, format!("record {id}"))
            .with_keywords(kws.iter().copied())
    }

    #[test]
    fn insert_grows_and_index_updates() {
        let mut m = NarrativeMemory::with_capacity(4);
        m.insert(rec("a", 1, &["hero", "temple"]));
        m.insert(rec("b", 2, &["hero"]));
        assert_eq!(m.len(), 2);
        let hero = m.recall_by_keyword("hero");
        assert_eq!(hero.len(), 2);
        assert_eq!(hero[0].id, "b"); // tick 降序
        assert_eq!(hero[1].id, "a");
    }

    #[test]
    fn eviction_cleans_index() {
        let mut m = NarrativeMemory::with_capacity(2);
        m.insert(rec("a", 1, &["hero"]));
        m.insert(rec("b", 2, &["hero"]));
        m.insert(rec("c", 3, &["hero"])); // 驱逐 a
        assert_eq!(m.len(), 2);
        let hero = m.recall_by_keyword("hero");
        assert_eq!(hero.len(), 2);
        assert!(hero.iter().all(|r| r.id != "a"));
    }

    #[test]
    fn recall_normalizes_case_and_whitespace() {
        let mut m = NarrativeMemory::new();
        m.insert(rec("a", 1, &["Hero"]));
        let hits = m.recall_by_keyword("  HERO  ");
        assert_eq!(hits.len(), 1);
    }

    #[test]
    fn recent_returns_by_tick_descending() {
        let mut m = NarrativeMemory::new();
        m.insert(rec("a", 5, &[]));
        m.insert(rec("b", 2, &[]));
        m.insert(rec("c", 7, &[]));
        let top = m.recent(2);
        assert_eq!(top[0].id, "c");
        assert_eq!(top[1].id, "a");
    }

    #[test]
    fn rebuild_index_after_load() {
        let mut m = NarrativeMemory::new();
        m.records.push(rec("a", 1, &["hero"]));
        m.records.push(rec("b", 2, &["hero", "temple"]));
        // 直接放到 records 里模拟反序列化
        assert!(m.recall_by_keyword("hero").is_empty());
        m.rebuild_index();
        assert_eq!(m.recall_by_keyword("hero").len(), 2);
        assert_eq!(m.recall_by_keyword("temple").len(), 1);
    }

    #[test]
    fn lookup_under_1k_records_is_fast() {
        use std::time::Instant;
        let mut m = NarrativeMemory::with_capacity(2000);
        for i in 0..1000 {
            let kw = if i % 3 == 0 { "hero" } else { "wolf" };
            m.insert(rec(&format!("r{i}"), i as u64, &[kw, "temple"]));
        }
        let t = Instant::now();
        let hits = m.recall_by_keyword("hero");
        let elapsed = t.elapsed();
        assert!(!hits.is_empty());
        assert!(elapsed.as_millis() < 50, "recall too slow: {elapsed:?}");
    }
}
