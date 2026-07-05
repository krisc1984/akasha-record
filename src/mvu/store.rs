//! [`MvuStore`] —— MVU 变量树的运行时载体。
//!
//! Phase 2 落地：`apply` 会把 `delta` / `insert` 展开为原地更新，然后调用
//! `json-patch` 处理标准 RFC 6902 op。

use serde_json::Value;

use super::patch::{MvuOp, MvuPatch};

#[derive(Debug, Clone)]
pub struct MvuStore {
    pub root: Value,
}

impl Default for MvuStore {
    fn default() -> Self {
        Self::new()
    }
}

impl MvuStore {
    pub fn new() -> Self {
        Self {
            root: Value::Object(Default::default()),
        }
    }

    /// 应用一个补丁。
    pub fn apply(&mut self, patch: &MvuPatch) -> Result<(), MvuApplyError> {
        for op in &patch.ops {
            self.apply_op(op)?;
        }
        Ok(())
    }

    fn apply_op(&mut self, op: &MvuOp) -> Result<(), MvuApplyError> {
        match op {
            MvuOp::Delta { path, value } => self.apply_delta(path, value),
            MvuOp::Insert { path, index, value } => self.apply_insert(path, *index, value),
            other => apply_rfc6902(&mut self.root, other),
        }
    }

    fn apply_delta(&mut self, path: &str, value: &Value) -> Result<(), MvuApplyError> {
        let delta = parse_delta(value)?;
        let target = walk_mut(&mut self.root, path)?
            .ok_or_else(|| MvuApplyError::JsonPatch(format!("{path} 不存在")))?;
        let cur = target
            .as_f64()
            .ok_or_else(|| MvuApplyError::NotNumeric(path.to_string()))?;
        *target = serde_json::json!(cur + delta);
        Ok(())
    }

    fn apply_insert(&mut self, path: &str, index: usize, value: &Value) -> Result<(), MvuApplyError> {
        let target = walk_mut(&mut self.root, path)?
            .ok_or_else(|| MvuApplyError::JsonPatch(format!("{path} 不存在")))?;
        let arr = target
            .as_array_mut()
            .ok_or_else(|| MvuApplyError::JsonPatch(format!("{path} 不是数组")))?;
        let idx = index.min(arr.len());
        arr.insert(idx, value.clone());
        Ok(())
    }
}

fn parse_delta(value: &Value) -> Result<f64, MvuApplyError> {
    if let Some(n) = value.as_f64() {
        return Ok(n);
    }
    if let Some(s) = value.as_str() {
        let trimmed = s.trim();
        let (negate, rest) = if let Some(rest) = trimmed.strip_prefix("+=") {
            (false, rest)
        } else if let Some(rest) = trimmed.strip_prefix("-=") {
            (true, rest)
        } else if let Some(rest) = trimmed.strip_prefix('+') {
            (false, rest)
        } else if let Some(rest) = trimmed.strip_prefix('-') {
            (true, rest)
        } else {
            (false, trimmed)
        };
        let n: f64 = rest
            .trim()
            .parse()
            .map_err(|e: std::num::ParseFloatError| MvuApplyError::JsonPatch(e.to_string()))?;
        return Ok(if negate { -n } else { n });
    }
    Err(MvuApplyError::NotNumeric(format!("{value}")))
}

/// 走 JSON Pointer 路径（RFC 6901）—— `""` 表示根、`/a/b` 表示 root["a"]["b"]。
fn walk_mut<'a>(root: &'a mut Value, path: &str) -> Result<Option<&'a mut Value>, MvuApplyError> {
    if path.is_empty() {
        return Ok(Some(root));
    }
    if !path.starts_with('/') {
        return Err(MvuApplyError::JsonPatch(format!("非法 pointer：{path}")));
    }
    let mut cur = root;
    for raw in path[1..].split('/') {
        let token = decode_token(raw);
        match cur {
            Value::Object(map) => match map.get_mut(&token) {
                Some(v) => cur = v,
                None => return Ok(None),
            },
            Value::Array(arr) => {
                let idx: usize = token
                    .parse()
                    .map_err(|_| MvuApplyError::JsonPatch(format!("非法数组索引：{token}")))?;
                match arr.get_mut(idx) {
                    Some(v) => cur = v,
                    None => return Ok(None),
                }
            }
            _ => return Ok(None),
        }
    }
    Ok(Some(cur))
}

fn decode_token(raw: &str) -> String {
    // RFC 6901：`~1` → `/`，`~0` → `~`（顺序不能反）
    raw.replace("~1", "/").replace("~0", "~")
}

fn apply_rfc6902(root: &mut Value, op: &MvuOp) -> Result<(), MvuApplyError> {
    let op_json = serde_json::to_value(op).map_err(|e| MvuApplyError::JsonPatch(e.to_string()))?;
    let patch: json_patch::Patch = serde_json::from_value(Value::Array(vec![op_json]))
        .map_err(|e| MvuApplyError::JsonPatch(e.to_string()))?;
    json_patch::patch(root, &patch).map_err(|e| MvuApplyError::JsonPatch(e.to_string()))
}

#[derive(Debug, thiserror::Error)]
pub enum MvuApplyError {
    #[error("补丁应用失败：{0}")]
    JsonPatch(String),
    #[error("delta 目标不是数值：{0}")]
    NotNumeric(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_replace_remove() {
        let mut store = MvuStore::new();
        store
            .apply(&MvuPatch {
                source: "test".into(),
                ops: vec![
                    MvuOp::Add {
                        path: "/npc".into(),
                        value: serde_json::json!({}),
                    },
                    MvuOp::Add {
                        path: "/npc/alice".into(),
                        value: serde_json::json!({ "mood": "calm", "hp": 10 }),
                    },
                    MvuOp::Replace {
                        path: "/npc/alice/mood".into(),
                        value: serde_json::json!("cautious"),
                    },
                ],
            })
            .unwrap();
        assert_eq!(store.root["npc"]["alice"]["mood"], "cautious");
    }

    #[test]
    fn delta_op_adjusts_number() {
        let mut store = MvuStore::new();
        store.root = serde_json::json!({ "player": { "hp": 10.0 } });
        store
            .apply(&MvuPatch {
                source: "test".into(),
                ops: vec![MvuOp::Delta {
                    path: "/player/hp".into(),
                    value: serde_json::json!(-3),
                }],
            })
            .unwrap();
        assert_eq!(store.root["player"]["hp"], 7.0);

        store
            .apply(&MvuPatch {
                source: "test".into(),
                ops: vec![MvuOp::Delta {
                    path: "/player/hp".into(),
                    value: serde_json::json!("+1.5"),
                }],
            })
            .unwrap();
        assert_eq!(store.root["player"]["hp"], 8.5);
    }

    #[test]
    fn insert_op_places_element() {
        let mut store = MvuStore::new();
        store.root = serde_json::json!({ "inventory": ["书"] });
        store
            .apply(&MvuPatch {
                source: "test".into(),
                ops: vec![MvuOp::Insert {
                    path: "/inventory".into(),
                    index: 0,
                    value: serde_json::json!("银钥匙"),
                }],
            })
            .unwrap();
        assert_eq!(store.root["inventory"][0], "银钥匙");
        assert_eq!(store.root["inventory"][1], "书");
    }

    #[test]
    fn delta_on_non_number_errors() {
        let mut store = MvuStore::new();
        store.root = serde_json::json!({ "player": { "name": "Ada" } });
        let e = store
            .apply(&MvuPatch {
                source: "test".into(),
                ops: vec![MvuOp::Delta {
                    path: "/player/name".into(),
                    value: serde_json::json!(1),
                }],
            })
            .unwrap_err();
        assert!(matches!(e, MvuApplyError::NotNumeric(_)));
    }

    #[test]
    fn escaped_pointer_tokens() {
        let mut store = MvuStore::new();
        store.root = serde_json::json!({ "a/b": { "hp": 5.0 } });
        store
            .apply(&MvuPatch {
                source: "test".into(),
                ops: vec![MvuOp::Delta {
                    path: "/a~1b/hp".into(),
                    value: serde_json::json!(1),
                }],
            })
            .unwrap();
        assert_eq!(store.root["a/b"]["hp"], 6.0);
    }
}
