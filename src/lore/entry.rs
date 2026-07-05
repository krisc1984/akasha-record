//! Phase 3.5 #30 —— `LoreEntry` 及其枚举定义（design.md §10.1）。
//!
//! # 语义
//!
//! `LoreEntry` 是**结构化设定资料**的原子单位，对应 Denova 的 `LoreItem`。
//! 它比 [`WorldbookEntry`](crate::persistence::WorldbookEntry)（SillyTavern
//! World Info 的直接映射）更丰富：额外携带 `importance` / `load_mode` /
//! `brief_description` / 时间戳，用于**渐进式上下文注入**（§10.2）。
//!
//! # 与 WorldbookEntry 的关系
//!
//! - **worldbook/*.json**：SillyTavern 兼容的"原始"条目，由 editor_agent
//!   或导入器写入
//! - **lore/items.json**：引擎侧的结构化设定库，由 `LoreStore` 管理，可从
//!   `WorldbookEntry` 提升（`LoreEntry::from_worldbook`）
//!
//! 这两个视图**并存**：worldbook 是磁盘契约层（给 Agent 与 SillyTavern 用），
//! lore 是运行时/上下文注入层（给引擎自己用）。
//!
//! # 无 Bevy 依赖
//!
//! 本文件刻意保持"纯数据 + serde" —— 不引入 `Component` / `Handle<Image>`。
//! `LoreStore`（`store.rs`）才作为 Bevy `Resource`。

use serde::{Deserialize, Serialize};

use crate::persistence::WorldbookEntry;

/// LoreEntry 的唯一 id。使用 `String` 而非 `Entity` 让序列化/跨会话稳定。
///
/// 建议使用 UUID v4，但引擎不强制 —— 任何全局唯一的短字符串都行。
pub type LoreId = String;

// ─────────────────────────────────────────────────────────────────────────
// 枚举：类型 / 重要性 / 加载模式
// ─────────────────────────────────────────────────────────────────────────

/// 设定条目类型（design.md §10.1，7 种）。
///
/// 与 [`expansion::LoreType`](crate::expansion::LoreType) 概念相近，但
/// `lore::LoreType` 多两个变体（`World`、`Other`）—— 前者用于世界观级别的
/// 宏观设定，后者是兜底桶。expansion 只生成前 5 种；从 expansion 转过来时
/// 见 [`From<crate::expansion::LoreType>`]。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoreType {
    #[default]
    Character,
    World,
    Location,
    Faction,
    Rule,
    Item,
    Other,
}

impl LoreType {
    /// 中文自然表述（供 UI 与日志用）。
    pub fn label(&self) -> &'static str {
        match self {
            Self::Character => "角色",
            Self::World => "世界观",
            Self::Location => "地点",
            Self::Faction => "势力",
            Self::Rule => "规则",
            Self::Item => "物品",
            Self::Other => "其他",
        }
    }

    pub fn as_snake(&self) -> &'static str {
        match self {
            Self::Character => "character",
            Self::World => "world",
            Self::Location => "location",
            Self::Faction => "faction",
            Self::Rule => "rule",
            Self::Item => "item",
            Self::Other => "other",
        }
    }

    /// 大小写不敏感的字符串解析。未识别的值落 [`LoreType::Other`]（**不**返回错误
    /// 以保持导入器兼容 —— 上层可用 [`LoreType::from_hint`] 得到 `Option` 版本）。
    pub fn from_str_loose(s: &str) -> Self {
        Self::from_hint(s).unwrap_or(Self::Other)
    }

    /// 严格解析（不认识返回 `None`）。
    pub fn from_hint(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "character" | "char" | "npc" | "角色" | "人物" => Some(Self::Character),
            "world" | "worldview" | "世界" | "世界观" => Some(Self::World),
            "location" | "place" | "地点" | "地名" => Some(Self::Location),
            "faction" | "org" | "组织" | "势力" | "门派" => Some(Self::Faction),
            "rule" | "law" | "规则" | "设定" => Some(Self::Rule),
            "item" | "artifact" | "物品" | "道具" => Some(Self::Item),
            "other" | "其他" => Some(Self::Other),
            _ => None,
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl From<crate::expansion::LoreType> for LoreType {
    fn from(v: crate::expansion::LoreType) -> Self {
        match v {
            crate::expansion::LoreType::Character => LoreType::Character,
            crate::expansion::LoreType::Location => LoreType::Location,
            crate::expansion::LoreType::Faction => LoreType::Faction,
            crate::expansion::LoreType::Rule => LoreType::Rule,
            crate::expansion::LoreType::Item => LoreType::Item,
        }
    }
}

/// 设定的重要性档位。决定其在上下文注入时的优先级。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoreImportance {
    #[default]
    Major,
    Important,
    Minor,
}

impl LoreImportance {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Major => "核心",
            Self::Important => "重要",
            Self::Minor => "次要",
        }
    }

    /// 用于排序：`Major < Important < Minor`（数值越小越优先）。
    pub fn rank(&self) -> u8 {
        match self {
            Self::Major => 0,
            Self::Important => 1,
            Self::Minor => 2,
        }
    }
}

/// 加载模式：设定该条目**何时**被拼进 Agent 的上下文。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoreLoadMode {
    /// 始终注入系统 Prompt（受 `resident_budget` 限制）。
    #[default]
    Resident,
    /// 索引收录，按描述匹配加载。
    Auto,
    /// 仅显式引用时加载。
    Manual,
}

impl LoreLoadMode {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Resident => "常驻",
            Self::Auto => "自动",
            Self::Manual => "手动",
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// LoreEntry
// ─────────────────────────────────────────────────────────────────────────

/// 结构化设定资料条目。
///
/// # 字段说明
///
/// - `id` —— 全局唯一 id（UUID v4 建议）
/// - `entry_type` —— 类型分桶
/// - `name` —— 主标题（会作为 keyword 之一进 index）
/// - `importance` / `load_mode` —— 上下文注入策略
/// - `tags` —— 自由标签（"派系"、"关卡"、"季节"…）；可与 `keywords` 重叠
/// - `keywords` —— 别名/触发词；`LoreIndex` 会把这些当作查询键
/// - `brief_description` —— 3–5 句摘要，`LoreStore::compressed_index` 使用
/// - `content` —— Markdown 正文（渐进式注入完整文本时使用）
/// - `image_path` —— 可选头图（相对世界目录的相对路径；Bevy 侧再决定是否
///   `AssetServer::load`）
/// - `created_at` / `updated_at` —— RFC3339 时间戳（不是 `WorldTick`，因为
///   我们要能跨会话稳定序列化）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LoreEntry {
    pub id: LoreId,
    pub entry_type: LoreType,
    pub name: String,
    pub importance: LoreImportance,
    pub tags: Vec<String>,
    pub keywords: Vec<String>,
    pub brief_description: String,
    pub load_mode: LoreLoadMode,
    pub content: String,
    pub image_path: Option<String>,
    /// RFC3339；`""` 表示未设置。
    pub created_at: String,
    /// RFC3339；`""` 表示未设置。
    pub updated_at: String,
    /// 供扩展塞任意 key/value（例如 SillyTavern 原生的额外字段）。
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub extensions: serde_json::Map<String, serde_json::Value>,
}

impl LoreEntry {
    /// 构造一个"最小可用"的条目 —— 只需 id/name/type，其余字段用默认值。
    /// `created_at` / `updated_at` 自动填当前时间。
    pub fn new(id: impl Into<LoreId>, name: impl Into<String>, entry_type: LoreType) -> Self {
        let now = chrono::Utc::now().to_rfc3339();
        Self {
            id: id.into(),
            name: name.into(),
            entry_type,
            created_at: now.clone(),
            updated_at: now,
            ..Self::default()
        }
    }

    /// 从 `WorldbookEntry` 提升为 `LoreEntry`。
    ///
    /// 语义映射：
    /// - `keys[0]` → `name`
    /// - `keys[1..]` + `secondary_keys` → `keywords`
    /// - `content` → `content`
    /// - `comment` → `brief_description`
    /// - `constant == true` → `LoreLoadMode::Resident`；否则 `Auto`
    /// - `entry_type` 由启发式 [`LoreType::from_hint`] 猜测 `name`，
    ///   失败时落 [`LoreType::Other`]
    /// - `uid` 非空则用作 `id`；否则生成一个 uuid
    pub fn from_worldbook(entry: &WorldbookEntry) -> Self {
        let name = entry.keys.first().cloned().unwrap_or_default();
        let mut keywords: Vec<String> = entry.keys.iter().skip(1).cloned().collect();
        keywords.extend(entry.secondary_keys.iter().cloned());

        let load_mode = if entry.constant {
            LoreLoadMode::Resident
        } else {
            LoreLoadMode::Auto
        };
        let entry_type = LoreType::from_hint(&name).unwrap_or(LoreType::Other);
        let id: LoreId = if entry.uid.trim().is_empty() {
            uuid::Uuid::new_v4().to_string()
        } else {
            entry.uid.clone()
        };
        let now = chrono::Utc::now().to_rfc3339();

        LoreEntry {
            id,
            entry_type,
            name,
            importance: LoreImportance::Important,
            tags: Vec::new(),
            keywords,
            brief_description: entry.comment.clone(),
            load_mode,
            content: entry.content.clone(),
            image_path: None,
            created_at: now.clone(),
            updated_at: now,
            extensions: entry.extensions.clone(),
        }
    }

    /// 反向导出为 `WorldbookEntry`。信息可能损失（`importance` / `image_path`
    /// / 时间戳等无处安放）。
    pub fn to_worldbook(&self) -> WorldbookEntry {
        let mut keys = vec![self.name.clone()];
        keys.extend(self.keywords.iter().cloned());
        WorldbookEntry {
            uid: self.id.clone(),
            keys,
            secondary_keys: Vec::new(),
            content: self.content.clone(),
            comment: self.brief_description.clone(),
            constant: matches!(self.load_mode, LoreLoadMode::Resident),
            selective: false,
            order: 100,
            position: 0,
            disable: false,
            probability: 100,
            extensions: self.extensions.clone(),
        }
    }

    /// 刷新 `updated_at` 到当前时间。
    pub fn touch(&mut self) {
        self.updated_at = chrono::Utc::now().to_rfc3339();
    }

    /// 收集所有可用作检索 key 的字符串：`name` + `keywords` + `tags`。
    /// 顺序保留，重复项也保留 —— 索引层再决定如何合并。
    pub fn all_keywords(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.name.as_str())
            .chain(self.keywords.iter().map(String::as_str))
            .chain(self.tags.iter().map(String::as_str))
    }
}

// ─────────────────────────────────────────────────────────────────────────
// tests
// ─────────────────────────────────────────────────────────────────────────
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lore_type_snake_serde_roundtrip() {
        for t in [
            LoreType::Character,
            LoreType::World,
            LoreType::Location,
            LoreType::Faction,
            LoreType::Rule,
            LoreType::Item,
            LoreType::Other,
        ] {
            let s = serde_json::to_string(&t).unwrap();
            let back: LoreType = serde_json::from_str(&s).unwrap();
            assert_eq!(t, back);
        }
        // 具体外部字符串
        assert!(serde_json::to_string(&LoreType::World)
            .unwrap()
            .contains("world"));
    }

    #[test]
    fn from_hint_accepts_zh_and_en() {
        assert_eq!(LoreType::from_hint("角色"), Some(LoreType::Character));
        assert_eq!(LoreType::from_hint("Faction"), Some(LoreType::Faction));
        assert_eq!(LoreType::from_hint("世界观"), Some(LoreType::World));
        assert!(LoreType::from_hint("???").is_none());
        assert_eq!(LoreType::from_str_loose("???"), LoreType::Other);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn from_expansion_lore_type_maps_five_variants() {
        use crate::expansion::LoreType as ExpLoreType;
        assert_eq!(LoreType::from(ExpLoreType::Character), LoreType::Character);
        assert_eq!(LoreType::from(ExpLoreType::Location), LoreType::Location);
        assert_eq!(LoreType::from(ExpLoreType::Faction), LoreType::Faction);
        assert_eq!(LoreType::from(ExpLoreType::Rule), LoreType::Rule);
        assert_eq!(LoreType::from(ExpLoreType::Item), LoreType::Item);
    }

    #[test]
    fn importance_rank_ordered() {
        assert!(LoreImportance::Major.rank() < LoreImportance::Important.rank());
        assert!(LoreImportance::Important.rank() < LoreImportance::Minor.rank());
    }

    #[test]
    fn entry_new_stamps_timestamps() {
        let e = LoreEntry::new("id-1", "李十三", LoreType::Character);
        assert_eq!(e.id, "id-1");
        assert_eq!(e.name, "李十三");
        assert_eq!(e.entry_type, LoreType::Character);
        assert!(!e.created_at.is_empty());
        assert_eq!(e.created_at, e.updated_at);
    }

    #[test]
    fn from_worldbook_lifts_fields() {
        let wb = WorldbookEntry {
            uid: "wb-1".into(),
            keys: vec!["长安城".into(), "长安".into()],
            secondary_keys: vec!["古都".into()],
            content: "城池的正文…".into(),
            comment: "唐代都城".into(),
            constant: true,
            ..Default::default()
        };
        let e = LoreEntry::from_worldbook(&wb);
        assert_eq!(e.id, "wb-1");
        assert_eq!(e.name, "长安城");
        assert!(e.keywords.contains(&"长安".to_string()));
        assert!(e.keywords.contains(&"古都".to_string()));
        assert_eq!(e.brief_description, "唐代都城");
        assert_eq!(e.load_mode, LoreLoadMode::Resident); // constant → Resident
        // "长安城" 不在 from_hint 白名单里 —— 落 Other（保守选择）
        assert_eq!(e.entry_type, LoreType::Other);
    }

    #[test]
    fn from_worldbook_generates_uuid_when_uid_empty() {
        let wb = WorldbookEntry {
            uid: "".into(),
            keys: vec!["角色".into()],
            constant: false,
            ..Default::default()
        };
        let e = LoreEntry::from_worldbook(&wb);
        assert!(!e.id.is_empty());
        // UUID v4 至少 36 字符（含破折号）
        assert!(e.id.len() >= 30, "{}", e.id);
        assert_eq!(e.load_mode, LoreLoadMode::Auto);
        assert_eq!(e.entry_type, LoreType::Character); // "角色" 命中
    }

    #[test]
    fn to_worldbook_preserves_core_fields() {
        let mut e = LoreEntry::new("id-2", "月神教", LoreType::Faction);
        e.keywords = vec!["Moon Church".into()];
        e.content = "势力正文…".into();
        e.brief_description = "月神教的一句话摘要".into();
        e.load_mode = LoreLoadMode::Resident;
        let wb = e.to_worldbook();
        assert_eq!(wb.uid, "id-2");
        assert_eq!(wb.keys[0], "月神教");
        assert!(wb.keys.contains(&"Moon Church".to_string()));
        assert_eq!(wb.content, "势力正文…");
        assert_eq!(wb.comment, "月神教的一句话摘要");
        assert!(wb.constant);
    }

    #[test]
    fn touch_advances_updated_at() {
        let mut e = LoreEntry::new("id", "n", LoreType::Character);
        let before = e.updated_at.clone();
        // 确保时间戳精度到毫秒时也不会重合
        std::thread::sleep(std::time::Duration::from_millis(5));
        e.touch();
        assert_ne!(before, e.updated_at);
    }

    #[test]
    fn all_keywords_covers_name_keywords_tags() {
        let mut e = LoreEntry::new("id", "李十三", LoreType::Character);
        e.keywords = vec!["李郎".into(), "十三爷".into()];
        e.tags = vec!["主角".into()];
        let got: Vec<&str> = e.all_keywords().collect();
        assert_eq!(got, vec!["李十三", "李郎", "十三爷", "主角"]);
    }

    #[test]
    fn entry_serde_roundtrip() {
        let mut e = LoreEntry::new("id-3", "长安城", LoreType::Location);
        e.importance = LoreImportance::Minor;
        e.brief_description = "唐代都城".into();
        e.load_mode = LoreLoadMode::Auto;
        e.tags = vec!["地点".into()];
        e.extensions
            .insert("source".into(), serde_json::json!("novel"));

        let json = serde_json::to_string_pretty(&e).unwrap();
        let back: LoreEntry = serde_json::from_str(&json).unwrap();
        assert_eq!(back.id, e.id);
        assert_eq!(back.entry_type, LoreType::Location);
        assert_eq!(back.importance, LoreImportance::Minor);
        assert_eq!(back.load_mode, LoreLoadMode::Auto);
        assert_eq!(back.extensions.get("source").unwrap(), &serde_json::json!("novel"));
    }
}
