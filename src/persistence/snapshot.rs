//! WorldSnapshot + 密度优化 —— design.md §12.5 / Phase 4.3 #20。
//!
//! `WorldSnapshot` 是给 Coding Agent 参考的世界状态快照，落地为
//! `<world>/snapshot.json`。为了避免撑爆 Agent 上下文，序列化时需要控制
//! 大小 **≤ 20KB**。
//!
//! 本模块由 `persistence` 拥有（世界级 I/O），`narrative::snapshot` 只是
//! 语义层面的 re-export，方便 Phase 4.3 逻辑就近引用。

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::agent::perception::{PerceivedCharacter, PerceivedEnvironment, PerceivedEvent};

use super::layout::WorldPaths;

/// snapshot.json 的顶层结构。字段设计"能被 Coding Agent 一眼看懂"。
#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
pub struct WorldSnapshot {
    /// schema 版本；未来做 breaking change 时递增。
    pub version: u32,
    /// 当前 tick。
    pub tick: u64,
    /// 被 NarrativeAgent 挑出来的焦点事件（通常 1–2 条）。
    #[serde(default)]
    pub focus_events: Vec<PerceivedEvent>,
    /// 视野内的关键角色简况。
    #[serde(default)]
    pub characters: Vec<PerceivedCharacter>,
    /// 当前场景 / 天气。
    #[serde(default)]
    pub environment: PerceivedEnvironment,
    /// 给 Agent 的自然语言提示（"焦点在少年与师父的对话"）。
    #[serde(default)]
    pub narrative_hint: String,
    /// 供 Agent 参考的扩展字段（任意 JSON）—— 密度优化会先裁这里。
    #[serde(default)]
    pub extras: serde_json::Value,
}

/// 密度预算。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct SnapshotDensity {
    pub target_bytes: usize,
    pub max_focus: usize,
    pub max_characters: usize,
    pub min_narrative_hint: usize,
}

impl Default for SnapshotDensity {
    fn default() -> Self {
        Self {
            target_bytes: 20 * 1024,
            max_focus: 2,
            max_characters: 6,
            min_narrative_hint: 0,
        }
    }
}

impl WorldSnapshot {
    pub const VERSION: u32 = 1;

    pub fn new(tick: u64) -> Self {
        Self {
            version: Self::VERSION,
            tick,
            ..Default::default()
        }
    }

    /// 快照是否**没有可写内容** —— world_root 里用于判断"是否值得落盘"。
    pub fn is_meaningful(&self) -> bool {
        self.tick > 0
            || !self.focus_events.is_empty()
            || !self.characters.is_empty()
            || !self.narrative_hint.is_empty()
            || !self.extras.is_null()
    }

    /// 序列化为紧凑 JSON。
    pub fn to_json_bytes(&self) -> serde_json::Result<Vec<u8>> {
        serde_json::to_vec(self)
    }

    /// 按 density 裁剪：先按 max_focus / max_characters 截断；若还超预算，
    /// 依次做：
    /// 1. `extras` 置空；
    /// 2. `characters` 逐个丢弃；
    /// 3. `focus_events` 各自 `summary` 截断到 120 字符；
    /// 4. `narrative_hint` 截到 `min_narrative_hint`；
    /// 5. `focus_events` 逐个丢直到只剩一条。
    pub fn compress_to(&mut self, density: &SnapshotDensity) {
        if self.focus_events.len() > density.max_focus {
            self.focus_events.truncate(density.max_focus);
        }
        if self.characters.len() > density.max_characters {
            self.characters.truncate(density.max_characters);
        }

        let target = density.target_bytes.max(512);
        if self.serialized_len() <= target {
            return;
        }
        self.extras = serde_json::Value::Null;
        if self.serialized_len() <= target {
            return;
        }
        while !self.characters.is_empty() && self.serialized_len() > target {
            self.characters.pop();
        }
        if self.serialized_len() <= target {
            return;
        }
        for e in &mut self.focus_events {
            if e.summary.chars().count() > 120 {
                e.summary = truncate_chars(&e.summary, 120);
            }
        }
        if self.serialized_len() <= target {
            return;
        }
        if self.narrative_hint.chars().count() > density.min_narrative_hint {
            self.narrative_hint =
                truncate_chars(&self.narrative_hint, density.min_narrative_hint);
        }
        while self.focus_events.len() > 1 && self.serialized_len() > target {
            self.focus_events.pop();
        }
    }

    fn serialized_len(&self) -> usize {
        self.to_json_bytes().map(|b| b.len()).unwrap_or(usize::MAX)
    }

    /// 原子写 `<world>/snapshot.json` —— 先 compress。
    pub fn write_dense(&mut self, paths: &WorldPaths, density: &SnapshotDensity) -> io::Result<()> {
        self.compress_to(density);
        paths.ensure_dirs()?;
        let bytes = self
            .to_json_bytes()
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        write_atomic(&paths.snapshot(), &bytes)
    }

    /// 无压缩写盘（测试 / 调试用）。
    pub fn write_raw(&self, paths: &WorldPaths) -> io::Result<()> {
        paths.ensure_dirs()?;
        let bytes = self
            .to_json_bytes()
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        write_atomic(&paths.snapshot(), &bytes)
    }

    /// 从盘上读；文件缺失返回 `Ok(None)`。
    pub fn load(paths: &WorldPaths) -> io::Result<Option<Self>> {
        let path = paths.snapshot();
        if !path.exists() {
            return Ok(None);
        }
        let raw = fs::read(path)?;
        let snap: WorldSnapshot = serde_json::from_slice(&raw)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        Ok(Some(snap))
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i >= max_chars {
            break;
        }
        out.push(ch);
    }
    out
}

fn write_atomic(target: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = target.with_extension("tmp");
    {
        use std::io::Write;
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    fs::rename(tmp, target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::perception::{PerceivedCharacter, Position};

    fn big_event(id: &str) -> PerceivedEvent {
        PerceivedEvent {
            event_id: id.into(),
            kind: "epic".into(),
            summary: "冗长的事件摘要".repeat(200),
            origin: Some(Position::default()),
            weight: 0.5,
            at_tick: 1,
        }
    }

    #[test]
    fn compress_respects_max_focus_and_max_characters() {
        let mut snap = WorldSnapshot::new(1);
        snap.focus_events = vec![
            big_event("a"),
            big_event("b"),
            big_event("c"),
            big_event("d"),
        ];
        snap.characters = (0..10)
            .map(|i| PerceivedCharacter {
                character_id: format!("c{i}"),
                name: format!("c{i}"),
                ..Default::default()
            })
            .collect();
        let density = SnapshotDensity {
            max_focus: 2,
            max_characters: 3,
            ..Default::default()
        };
        snap.compress_to(&density);
        assert_eq!(snap.focus_events.len(), 2);
        assert_eq!(snap.characters.len(), 3);
    }

    #[test]
    fn compress_shrinks_to_target_bytes() {
        let mut snap = WorldSnapshot::new(1);
        snap.focus_events = (0..3).map(|i| big_event(&format!("e{i}"))).collect();
        snap.characters = (0..10)
            .map(|i| PerceivedCharacter {
                character_id: format!("c{i}"),
                name: format!("巨长名{}", "字".repeat(50)),
                ..Default::default()
            })
            .collect();
        snap.narrative_hint = "长提示".repeat(500);
        snap.extras = serde_json::json!({ "junk": "x".repeat(5000) });
        let density = SnapshotDensity {
            target_bytes: 2_000,
            ..Default::default()
        };
        snap.compress_to(&density);
        let len = snap.to_json_bytes().unwrap().len();
        assert!(len <= 2_000, "expected <=2000, got {len}");
    }

    #[test]
    fn write_dense_and_load_roundtrip_within_budget() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = WorldPaths::new(tmp.path());
        paths.ensure_dirs().unwrap();

        let mut snap = WorldSnapshot::new(7);
        snap.narrative_hint = "焦点：少年与师父的对话".into();
        snap.focus_events.push(PerceivedEvent {
            event_id: "e1".into(),
            kind: "dialogue".into(),
            summary: "少年问：为什么天要塌下来？".into(),
            origin: None,
            weight: 0.8,
            at_tick: 7,
        });
        snap.write_dense(&paths, &SnapshotDensity::default()).unwrap();
        assert!(paths.snapshot().exists());
        assert!(fs::metadata(paths.snapshot()).unwrap().len() as usize <= 20 * 1024);

        let back = WorldSnapshot::load(&paths).unwrap().unwrap();
        assert_eq!(back.tick, 7);
        assert_eq!(back.focus_events.len(), 1);
    }

    #[test]
    fn load_missing_returns_none() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = WorldPaths::new(tmp.path());
        assert!(WorldSnapshot::load(&paths).unwrap().is_none());
    }

    #[test]
    fn truncate_chars_handles_unicode() {
        let s = "你好世界";
        assert_eq!(truncate_chars(s, 2), "你好");
        assert_eq!(truncate_chars(s, 10), "你好世界");
        assert_eq!(truncate_chars(s, 0), "");
    }

    #[test]
    fn is_meaningful_reflects_content() {
        let snap = WorldSnapshot::default();
        assert!(!snap.is_meaningful());
        let mut snap = WorldSnapshot::new(1);
        snap.tick = 0;
        assert!(!snap.is_meaningful());
        snap.narrative_hint = "hi".into();
        assert!(snap.is_meaningful());
    }
}
