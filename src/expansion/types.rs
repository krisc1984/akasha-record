//! Phase 3.4 #21 — expansion 请求/响应类型定义。
//!
//! 这些结构体在 `worlds/{id}/inbox/pending_lore.jsonl` 上产生的每一行都能
//! 反序列化回来 —— 它们同时是**磁盘契约**和**内存模型**。
//!
//! # 大局
//! 1. Bevy 侧（或用户）构造 [`WorldFramework`]（描述这个世界的调性、已有条目）
//! 2. 针对每个待扩充对象构造 [`ExpansionRequest`]
//! 3. [`dispatcher::Dispatcher::dispatch`](super::dispatcher::Dispatcher::dispatch)
//!    把请求塞给 expansion_agent，等它把生成的 [`ExpansionResponse`] 追加到
//!    `pending_lore.jsonl`
//! 4. 上层拿到 [`ExpansionResponse`] 后决定是否直接落 worldbook / 送审。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::persistence::{WorldMeta, WorldbookEntry};

/// 世界观条目的粗类型。用于 Agent Prompt 里描述"你要生成什么"，
/// 也用来在 UI 里做过滤。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoreType {
    Character,
    Location,
    Faction,
    Rule,
    Item,
}

impl LoreType {
    pub fn as_snake(&self) -> &'static str {
        match self {
            Self::Character => "character",
            Self::Location => "location",
            Self::Faction => "faction",
            Self::Rule => "rule",
            Self::Item => "item",
        }
    }

    /// 用于中文 prompt 的自然表述。
    pub fn display_zh(&self) -> &'static str {
        match self {
            Self::Character => "角色",
            Self::Location => "地点",
            Self::Faction => "势力",
            Self::Rule => "规则",
            Self::Item => "物品",
        }
    }

    /// 从字符串解析（大小写不敏感，接受中英文）。
    pub fn from_hint(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "character" | "char" | "npc" | "角色" | "人物" => Some(Self::Character),
            "location" | "place" | "地点" | "地名" => Some(Self::Location),
            "faction" | "org" | "组织" | "势力" | "门派" => Some(Self::Faction),
            "rule" | "law" | "规则" | "设定" => Some(Self::Rule),
            "item" | "artifact" | "物品" | "道具" => Some(Self::Item),
            _ => None,
        }
    }

    /// 基于 key 里的常见词尾/词根做启发式类型猜测。**不准就默认 Character** ——
    /// 保底策略优于错误分类，让人工审阅时能一眼纠正。
    pub fn guess_from_key(key: &str) -> Self {
        let k = key.trim();

        // 英文常见提示
        let lower = k.to_ascii_lowercase();
        if lower.starts_with("the ") {
            // "The X" 更可能是组织/地点。默认地点。
            return Self::Location;
        }

        // 中文后缀启发式
        let last = k.chars().last();
        if let Some(c) = last {
            if "城镇村国郡州府山河湖岛谷林原岭洞窟殿".contains(c) {
                return Self::Location;
            }
            if "教门宗会党派军团帮阁殿宫会社堂".contains(c) {
                return Self::Faction;
            }
        }

        Self::Character
    }
}

/// 生成深度 —— 控制 Agent 输出的目标字数。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExpansionDepth {
    /// ~200 字，快速草稿。
    Brief,
    /// ~800 字，含背景、关系、场景钩子。
    Detailed,
}

impl ExpansionDepth {
    /// 建议的字数下/上界（供 prompt 与验收使用）。
    pub fn target_chars(&self) -> (usize, usize) {
        match self {
            Self::Brief => (150, 300),
            Self::Detailed => (600, 1000),
        }
    }

    pub fn as_snake(&self) -> &'static str {
        match self {
            Self::Brief => "brief",
            Self::Detailed => "detailed",
        }
    }
}

impl Default for ExpansionDepth {
    fn default() -> Self {
        Self::Brief
    }
}

/// 世界大框架（design.md §12.6）——传给 Agent 用于保持全局风格一致。
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorldFramework {
    /// 世界名。
    pub name: String,
    /// 类型（"cyberpunk" / "wuxia" / "slice-of-life"）。
    pub genre: String,
    /// 一段自然语言总结，直接进 prompt。
    pub setting_summary: String,
    /// 风格基调（"温暖" / "阴郁" / "戏谑"）。
    pub tone: String,
    /// 已有 worldbook 条目的 key 列表 —— 让 Agent 避免重名冲突。
    pub existing_keys: Vec<String>,
    /// 自由扩展字段，字符串键值对，随意塞。
    pub extra_context: BTreeMap<String, String>,
}

impl WorldFramework {
    /// 从 `WorldMeta` 抽取骨架 —— name/genre/tone 会被填充，其余留空由调用方补齐。
    pub fn from_meta(meta: &WorldMeta) -> Self {
        Self {
            name: meta.name.clone(),
            genre: meta.agents_profile.clone(),
            setting_summary: meta.description.clone(),
            ..Self::default()
        }
    }
}

/// 一次扩充请求。会被序列化到 prompt 的 `<ExpansionRequest>` 块里。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpansionRequest {
    /// 全局唯一 id —— 用于关联 `pending_lore.jsonl` 里的响应行。
    pub id: String,
    pub lore_type: LoreType,
    /// 主体名称（"李十三" / "长安城" / "月神教"）。
    pub subject: String,
    #[serde(default)]
    pub depth: ExpansionDepth,
    #[serde(default)]
    pub framework: WorldFramework,
    /// 可选提示：例如小说中的首次出现段落。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

impl ExpansionRequest {
    /// 构造一个默认深度的请求；id 由传入的 subject + lore_type 生成，
    /// 且带随机短后缀避免同名冲突。
    pub fn new(lore_type: LoreType, subject: impl Into<String>) -> Self {
        let subject = subject.into();
        // 简单确定性 id —— 上层需要多次同名请求时可自行覆盖 `.id`。
        let id = format!(
            "exp-{}-{}-{}",
            lore_type.as_snake(),
            slug_for_id(&subject),
            short_nonce()
        );
        Self {
            id,
            lore_type,
            subject,
            depth: ExpansionDepth::default(),
            framework: WorldFramework::default(),
            hint: None,
        }
    }

    pub fn with_depth(mut self, d: ExpansionDepth) -> Self {
        self.depth = d;
        self
    }

    pub fn with_framework(mut self, f: WorldFramework) -> Self {
        self.framework = f;
        self
    }

    pub fn with_hint(mut self, h: impl Into<String>) -> Self {
        self.hint = Some(h.into());
        self
    }

    pub fn with_id(mut self, id: impl Into<String>) -> Self {
        self.id = id.into();
        self
    }
}

/// expansion_agent 追加到 `pending_lore.jsonl` 的一行。
///
/// # 磁盘契约
/// ```json
/// { "request_id": "...", "subject": "...", "lore_type": "character",
///   "entry": { WorldbookEntry }, "agent_note": "..." }
/// ```
///
/// - 至少要有 `entry`；`request_id` 强烈建议提供，否则批量分发时无法归属。
/// - 若 Agent 忘了 `request_id`，dispatcher 会做 best-effort 的 subject 匹配。
///
/// **注意**：`WorldbookEntry` 未实现 `PartialEq`（其扩展字段是
/// `serde_json::Map`），因此此结构体也不派生 `PartialEq`。测试需要比较
/// 时请对 `request_id` / `subject` / `entry.keys` / `entry.content` 等
/// 具体字段逐个 assert。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExpansionResponse {
    #[serde(default)]
    pub request_id: String,
    #[serde(default)]
    pub subject: String,
    #[serde(default = "default_lore_type")]
    pub lore_type: LoreType,
    pub entry: WorldbookEntry,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_note: Option<String>,
}

fn default_lore_type() -> LoreType {
    LoreType::Character
}

// ─────────────────────────────────────────────────────────────────────────
// 内部工具
// ─────────────────────────────────────────────────────────────────────────

fn slug_for_id(s: &str) -> String {
    // 只保留 ascii 字母数字，其余用 '-' 替换；折叠连续横线
    let mut out = String::new();
    let mut prev_dash = false;
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        // 全部是非 ASCII —— 用 hash 兜底
        let mut h: u64 = 5381;
        for b in s.as_bytes() {
            h = h.wrapping_mul(33).wrapping_add(*b as u64);
        }
        out = format!("s{h:x}");
    }
    out
}

fn short_nonce() -> String {
    // 简单基于纳秒时间戳的短随机后缀；对确定性测试可通过 `with_id` 覆盖。
    use std::time::{SystemTime, UNIX_EPOCH};
    let ns = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{:x}", (ns & 0xffff_ffff) as u32)
}

// ─────────────────────────────────────────────────────────────────────────
// 错误
// ─────────────────────────────────────────────────────────────────────────

#[derive(Debug, Error)]
pub enum ExpansionError {
    #[error("Agent 后端错误：{0}")]
    Backend(#[from] crate::agent_backend::BackendError),
    #[error("I/O 失败：{0}")]
    Io(#[from] std::io::Error),
    #[error("pending_lore.jsonl 行无法解析：{0}")]
    Parse(String),
    #[error("expansion_agent 未产出 {subject:?} 的条目")]
    Empty { subject: String },
    #[error("其它：{0}")]
    Other(String),
}

// ─────────────────────────────────────────────────────────────────────────
// tests
// ─────────────────────────────────────────────────────────────────────────
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lore_type_snake_serde() {
        for lt in [
            LoreType::Character,
            LoreType::Location,
            LoreType::Faction,
            LoreType::Rule,
            LoreType::Item,
        ] {
            let json = serde_json::to_string(&lt).unwrap();
            let round: LoreType = serde_json::from_str(&json).unwrap();
            assert_eq!(lt, round);
        }
        assert!(serde_json::to_string(&LoreType::Faction)
            .unwrap()
            .contains("faction"));
    }

    #[test]
    fn lore_type_from_hint_accepts_zh_and_en() {
        assert_eq!(LoreType::from_hint("角色"), Some(LoreType::Character));
        assert_eq!(LoreType::from_hint("Character"), Some(LoreType::Character));
        assert_eq!(LoreType::from_hint("faction"), Some(LoreType::Faction));
        assert_eq!(LoreType::from_hint("地名"), Some(LoreType::Location));
        assert_eq!(LoreType::from_hint("??"), None);
    }

    #[test]
    fn guess_from_key_bucketing() {
        assert_eq!(LoreType::guess_from_key("长安城"), LoreType::Location);
        assert_eq!(LoreType::guess_from_key("月神教"), LoreType::Faction);
        assert_eq!(LoreType::guess_from_key("李十三"), LoreType::Character);
        assert_eq!(LoreType::guess_from_key("The Great Library"), LoreType::Location);
        assert_eq!(LoreType::guess_from_key("Ada"), LoreType::Character);
    }

    #[test]
    fn depth_target_chars_are_ordered() {
        let (bl, bu) = ExpansionDepth::Brief.target_chars();
        let (dl, du) = ExpansionDepth::Detailed.target_chars();
        assert!(bl < bu && dl < du);
        assert!(bu <= dl, "brief upper 应 ≤ detailed lower");
    }

    #[test]
    fn expansion_request_builder() {
        let req = ExpansionRequest::new(LoreType::Character, "李十三")
            .with_depth(ExpansionDepth::Detailed)
            .with_hint("初次登场：长安城酒馆里…");
        assert_eq!(req.lore_type, LoreType::Character);
        assert_eq!(req.subject, "李十三");
        assert_eq!(req.depth, ExpansionDepth::Detailed);
        assert!(req.hint.as_deref().unwrap().contains("酒馆"));
        assert!(req.id.starts_with("exp-character-"));
    }

    #[test]
    fn expansion_request_serde_roundtrip() {
        let req = ExpansionRequest::new(LoreType::Location, "长安城")
            .with_id("exp-fixed-1")
            .with_hint("城池巨大，市井繁华");
        let json = serde_json::to_string(&req).unwrap();
        let round: ExpansionRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(req, round);
    }

    #[test]
    fn expansion_response_can_omit_optional_fields() {
        let minimal = r#"{ "entry": { "keys": ["李十三"], "content": "..." } }"#;
        let resp: ExpansionResponse = serde_json::from_str(minimal).unwrap();
        assert_eq!(resp.lore_type, LoreType::Character);
        assert!(resp.subject.is_empty());
        assert_eq!(resp.entry.keys, vec!["李十三".to_string()]);
    }

    #[test]
    fn framework_from_meta_pulls_name_and_profile() {
        let mut meta = WorldMeta::new("w-1", "阿卡迪亚");
        meta.description = "浮空的科技都市".into();
        meta.agents_profile = "dark-fantasy".into();
        let fw = WorldFramework::from_meta(&meta);
        assert_eq!(fw.name, "阿卡迪亚");
        assert_eq!(fw.genre, "dark-fantasy");
        assert!(fw.setting_summary.contains("浮空"));
    }

    #[test]
    fn slug_for_id_handles_chinese_only() {
        let a = slug_for_id("李十三");
        let b = slug_for_id("李十三");
        let c = slug_for_id("李十四");
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert!(a.starts_with('s'));
    }

    #[test]
    fn slug_for_id_ascii_preserved() {
        assert_eq!(slug_for_id("Ada Lovelace"), "ada-lovelace");
        assert_eq!(slug_for_id("The Great Library"), "the-great-library");
    }
}
