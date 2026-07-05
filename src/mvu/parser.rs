//! 从 Coding Agent 回复中解析 `<UpdateVariable><JSONPatch>` 块。
//!
//! 语法（design.md §13.3）：
//!
//! ```text
//! <UpdateVariable>
//! <JSONPatch>
//! [
//!   { "op": "replace", "path": "/npc/alice/mood", "value": "cautious" },
//!   { "op": "delta",   "path": "/player/hp", "value": -3 },
//!   { "op": "insert",  "path": "/inventory", "index": 0, "value": "银钥匙" }
//! ]
//! </JSONPatch>
//! </UpdateVariable>
//! ```
//!
//! 解析器允许块前后有任意叙事文本；块可以出现多次，每个块产生一个 [`MvuPatch`]。

use super::patch::{MvuOp, MvuPatch};

const OPEN: &str = "<UpdateVariable>";
const CLOSE: &str = "</UpdateVariable>";
const JP_OPEN: &str = "<JSONPatch>";
const JP_CLOSE: &str = "</JSONPatch>";

pub struct MvuParser;

impl MvuParser {
    pub fn new() -> Self {
        Self
    }

    /// 提取文本中所有 MVU 补丁。空数组表示没有补丁。
    pub fn parse_all(&self, text: &str) -> Vec<MvuPatch> {
        let mut out = Vec::new();
        let mut cursor = 0usize;
        while let Some(open_rel) = text[cursor..].find(OPEN) {
            let open_abs = cursor + open_rel + OPEN.len();
            let Some(close_rel) = text[open_abs..].find(CLOSE) else {
                break;
            };
            let close_abs = open_abs + close_rel;
            let inner = &text[open_abs..close_abs];
            if let Some(patch) = parse_inner(inner) {
                out.push(patch);
            }
            cursor = close_abs + CLOSE.len();
        }
        out
    }

    /// 提取第一个补丁；无则 `None`。
    pub fn try_parse(&self, text: &str) -> Option<MvuPatch> {
        self.parse_all(text).into_iter().next()
    }
}

impl Default for MvuParser {
    fn default() -> Self {
        Self::new()
    }
}

fn parse_inner(inner: &str) -> Option<MvuPatch> {
    let jp_start = inner.find(JP_OPEN)? + JP_OPEN.len();
    let jp_end_rel = inner[jp_start..].find(JP_CLOSE)?;
    let json = inner[jp_start..jp_start + jp_end_rel].trim();
    let ops: Vec<MvuOp> = serde_json::from_str(json).ok()?;
    Some(MvuPatch {
        source: "reply_agent".to_string(),
        ops,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_single_block() {
        let txt = r#"叙事文本。
<UpdateVariable>
<JSONPatch>
[
  { "op": "replace", "path": "/npc/alice/mood", "value": "cautious" },
  { "op": "delta",   "path": "/player/hp", "value": -3 }
]
</JSONPatch>
</UpdateVariable>
更多叙事。"#;
        let parser = MvuParser::new();
        let patch = parser.try_parse(txt).unwrap();
        assert_eq!(patch.ops.len(), 2);
        match &patch.ops[0] {
            MvuOp::Replace { path, value } => {
                assert_eq!(path, "/npc/alice/mood");
                assert_eq!(value, &serde_json::json!("cautious"));
            }
            _ => panic!("expected replace op"),
        }
        match &patch.ops[1] {
            MvuOp::Delta { path, value } => {
                assert_eq!(path, "/player/hp");
                assert_eq!(value, &serde_json::json!(-3));
            }
            _ => panic!("expected delta op"),
        }
    }

    #[test]
    fn parses_multiple_blocks() {
        let txt = r#"
<UpdateVariable><JSONPatch>[
  {"op":"add","path":"/a","value":1}
]</JSONPatch></UpdateVariable>
中间叙事
<UpdateVariable><JSONPatch>[
  {"op":"remove","path":"/b"}
]</JSONPatch></UpdateVariable>
"#;
        let parser = MvuParser::new();
        let all = parser.parse_all(txt);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].ops.len(), 1);
        assert_eq!(all[1].ops.len(), 1);
    }

    #[test]
    fn returns_none_when_absent() {
        let parser = MvuParser::new();
        assert!(parser.try_parse("just narrative, no block").is_none());
    }

    #[test]
    fn malformed_json_is_dropped() {
        let txt = r#"<UpdateVariable><JSONPatch>[not json]</JSONPatch></UpdateVariable>"#;
        let parser = MvuParser::new();
        assert!(parser.try_parse(txt).is_none());
    }
}
