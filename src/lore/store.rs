//! Phase 3.5 #31/#32 —— `LoreStore` 与 `lore/items.json` 持久化。
//!
//! # 语义
//!
//! - `LoreStore` 是**运行时权威**的设定资料库；`worldbook/*.json` 是磁盘契
//!   约层（给 Coding Agent 和 SillyTavern 用）。二者可以由
//!   [`LoreStore::hydrate_from_worldbook`] 桥接。
//! - `LoreStore` 派生 `bevy::prelude::Resource`，可以直接
//!   `world.insert_resource(LoreStore::default())`。
//! - 持久化落到 `<world>/lore/items.json` —— 一个 JSON 对象，格式版本化。

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;

use bevy::prelude::Resource;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::entry::{LoreEntry, LoreId, LoreImportance, LoreLoadMode, LoreType};
use super::index::LoreIndex;
use crate::persistence::{worldbook::Worldbook, WorldPaths};

/// 常驻内容字符预算的默认值（design.md §10.2）。
pub const DEFAULT_RESIDENT_BUDGET: usize = 40_000;

/// 磁盘存档的**当前** schema version。
///
/// 只在向后不兼容变更时递增；反序列化路径按 version 分派。
pub const LORE_ITEMS_SCHEMA_VERSION: u32 = 1;

// ─────────────────────────────────────────────────────────────────────────
// LoreStore
// ─────────────────────────────────────────────────────────────────────────

/// 世界书 Resource —— 承载全部 [`LoreEntry`] + 索引 + 预算。
#[derive(Resource, Debug, Clone)]
pub struct LoreStore {
    entries: HashMap<LoreId, LoreEntry>,
    index: LoreIndex,
    /// 常驻内容注入的字符预算。运行时可调整。
    pub resident_budget: usize,
}

impl Default for LoreStore {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            index: LoreIndex::new(),
            resident_budget: DEFAULT_RESIDENT_BUDGET,
        }
    }
}

impl LoreStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// 用指定预算构造。
    pub fn with_budget(budget: usize) -> Self {
        Self {
            resident_budget: budget,
            ..Self::default()
        }
    }

    // ── 只读访问 ────────────────────────────────────────────────────────

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&self, id: &str) -> Option<&LoreEntry> {
        self.entries.get(id)
    }

    pub fn contains(&self, id: &str) -> bool {
        self.entries.contains_key(id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &LoreEntry> {
        self.entries.values()
    }

    pub fn index(&self) -> &LoreIndex {
        &self.index
    }

    /// 精确 keyword 查找（大小写不敏感），返回 `LoreEntry` 引用列表。
    pub fn lookup_by_keyword(&self, kw: &str) -> Vec<&LoreEntry> {
        self.index
            .lookup_keyword(kw)
            .iter()
            .filter_map(|id| self.entries.get(id))
            .collect()
    }

    /// 按类型返回所有条目。
    pub fn by_type(&self, t: LoreType) -> Vec<&LoreEntry> {
        self.index
            .by_type(t)
            .iter()
            .filter_map(|id| self.entries.get(id))
            .collect()
    }

    /// 按 `LoreLoadMode` 过滤。
    pub fn by_load_mode(&self, mode: LoreLoadMode) -> Vec<&LoreEntry> {
        self.entries
            .values()
            .filter(|e| e.load_mode == mode)
            .collect()
    }

    /// 常驻条目 —— 快捷方式，`by_load_mode(Resident)`。
    pub fn resident_entries(&self) -> Vec<&LoreEntry> {
        self.by_load_mode(LoreLoadMode::Resident)
    }

    /// 按重要性过滤。
    pub fn by_importance(&self, imp: LoreImportance) -> Vec<&LoreEntry> {
        self.entries
            .values()
            .filter(|e| e.importance == imp)
            .collect()
    }

    // ── 变更 ────────────────────────────────────────────────────────────

    /// 上载一个条目：若 id 已存在则**覆盖**（`updated_at` 更新为当前时间），
    /// 否则新增。
    ///
    /// 返回值：`true` 表示新增，`false` 表示替换。
    pub fn upsert(&mut self, mut entry: LoreEntry) -> bool {
        if entry.id.is_empty() {
            entry.id = uuid::Uuid::new_v4().to_string();
        }
        let is_new = !self.entries.contains_key(&entry.id);
        entry.touch();
        // 保证 index 中不残留旧值
        self.index.remove_by_id(&entry.id);
        self.index.insert(&entry);
        self.entries.insert(entry.id.clone(), entry);
        is_new
    }

    /// 删除一条 —— 缺失时返回 `None`。
    pub fn remove(&mut self, id: &str) -> Option<LoreEntry> {
        let removed = self.entries.remove(id);
        if removed.is_some() {
            self.index.remove_by_id(id);
        }
        removed
    }

    /// 清空全部条目 + 索引（不改 `resident_budget`）。
    pub fn clear(&mut self) {
        self.entries.clear();
        self.index.clear();
    }

    /// 一次性把一批 worldbook 条目桥接进 LoreStore。冲突策略：**跳过已存在
    /// 的 `uid`** —— 该方法主要用于冷启动/首次导入。
    ///
    /// 返回：`(newly_inserted, skipped_because_exists)`。
    pub fn hydrate_from_worldbook(&mut self, entries: &[crate::persistence::WorldbookEntry])
        -> (usize, usize)
    {
        let mut added = 0;
        let mut skipped = 0;
        for wb in entries {
            if !wb.uid.is_empty() && self.entries.contains_key(&wb.uid) {
                skipped += 1;
                continue;
            }
            let entry = LoreEntry::from_worldbook(wb);
            self.upsert(entry);
            added += 1;
        }
        (added, skipped)
    }

    // ── 持久化 ─────────────────────────────────────────────────────────

    /// 序列化到 `<world>/lore/items.json`（atomic tmp+rename）。
    pub fn save(&self, paths: &WorldPaths) -> Result<(), LoreStoreError> {
        paths.ensure_dirs()?;
        let disk = LoreDisk::from_store(self);
        let json = serde_json::to_vec_pretty(&disk)?;
        let target = paths.lore_items();
        let tmp = target.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        fs::rename(&tmp, &target)?;
        Ok(())
    }

    /// 从 `<world>/lore/items.json` 反序列化。文件不存在返回空 store。
    pub fn load(paths: &WorldPaths) -> Result<Self, LoreStoreError> {
        Self::load_from_path(&paths.lore_items())
    }

    /// 显式路径版本（测试友好）。
    pub fn load_from_path(path: &Path) -> Result<Self, LoreStoreError> {
        let bytes = match fs::read(path) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(e) => return Err(e.into()),
        };
        let disk: LoreDisk = serde_json::from_slice(&bytes)?;
        if disk.schema_version > LORE_ITEMS_SCHEMA_VERSION {
            return Err(LoreStoreError::UnsupportedSchema(disk.schema_version));
        }
        Ok(disk.into_store())
    }
}

// ─────────────────────────────────────────────────────────────────────────
// 磁盘格式
// ─────────────────────────────────────────────────────────────────────────

/// `lore/items.json` 的磁盘表示 —— 与 `LoreStore` 分离，让内存结构可以自由
/// 演进而不破坏磁盘契约。
#[derive(Debug, Serialize, Deserialize)]
struct LoreDisk {
    schema_version: u32,
    #[serde(default = "default_budget")]
    resident_budget: usize,
    #[serde(default)]
    entries: Vec<LoreEntry>,
}

fn default_budget() -> usize {
    DEFAULT_RESIDENT_BUDGET
}

impl LoreDisk {
    fn from_store(store: &LoreStore) -> Self {
        // 排序 → 磁盘稳定，测试易读
        let mut entries: Vec<LoreEntry> = store.entries.values().cloned().collect();
        entries.sort_by(|a, b| a.id.cmp(&b.id));
        Self {
            schema_version: LORE_ITEMS_SCHEMA_VERSION,
            resident_budget: store.resident_budget,
            entries,
        }
    }

    fn into_store(self) -> LoreStore {
        let mut store = LoreStore {
            resident_budget: self.resident_budget,
            ..LoreStore::default()
        };
        for entry in self.entries {
            // 不走 upsert（否则会覆盖 updated_at），直接塞
            store.index.insert(&entry);
            store.entries.insert(entry.id.clone(), entry);
        }
        store
    }
}

// ─────────────────────────────────────────────────────────────────────────
// 错误
// ─────────────────────────────────────────────────────────────────────────

#[derive(Debug, Error)]
pub enum LoreStoreError {
    #[error("I/O 失败：{0}")]
    Io(#[from] io::Error),
    #[error("JSON 解析失败：{0}")]
    Json(#[from] serde_json::Error),
    #[error("items.json schema version {0} 超出本引擎支持的最高版本 {LORE_ITEMS_SCHEMA_VERSION}")]
    UnsupportedSchema(u32),
}

// ─────────────────────────────────────────────────────────────────────────
// Worldbook 桥接（便利函数）
// ─────────────────────────────────────────────────────────────────────────

/// 从 `<world>/worldbook/*.json` 目录扫描并 hydrate 到 LoreStore。
pub fn hydrate_from_world(paths: &WorldPaths) -> Result<LoreStore, LoreStoreError> {
    let mut store = LoreStore::load(paths)?;
    let wb = Worldbook::new(paths);
    let list = wb
        .list()
        .map_err(|e| LoreStoreError::Io(io::Error::new(io::ErrorKind::Other, e.to_string())))?;
    let entries: Vec<_> = list.into_iter().map(|(_, e)| e).collect();
    store.hydrate_from_worldbook(&entries);
    Ok(store)
}

// ─────────────────────────────────────────────────────────────────────────
// tests
// ─────────────────────────────────────────────────────────────────────────
#[cfg(test)]
mod tests {
    use super::*;

    fn sample(id: &str, name: &str, ty: LoreType) -> LoreEntry {
        LoreEntry::new(id, name, ty)
    }

    #[test]
    fn upsert_inserts_then_replaces() {
        let mut store = LoreStore::new();
        assert!(store.upsert(sample("id-1", "李十三", LoreType::Character)));
        assert!(!store.upsert(sample("id-1", "李十三改", LoreType::Character)));
        assert_eq!(store.len(), 1);
        assert_eq!(store.get("id-1").unwrap().name, "李十三改");
    }

    #[test]
    fn upsert_generates_id_when_empty() {
        let mut store = LoreStore::new();
        let mut e = LoreEntry::new("", "无名", LoreType::Other);
        e.id.clear();
        store.upsert(e);
        assert_eq!(store.len(), 1);
        let only = store.iter().next().unwrap();
        assert!(!only.id.is_empty(), "id 应被自动生成");
    }

    #[test]
    fn remove_purges_index() {
        let mut store = LoreStore::new();
        store.upsert(sample("id-1", "李十三", LoreType::Character));
        store.upsert(sample("id-2", "张三", LoreType::Character));
        let removed = store.remove("id-1");
        assert!(removed.is_some());
        assert!(store.lookup_by_keyword("李十三").is_empty());
        assert_eq!(store.by_type(LoreType::Character).len(), 1);
    }

    #[test]
    fn lookup_by_keyword_returns_entries() {
        let mut store = LoreStore::new();
        let mut e = sample("id-1", "李十三", LoreType::Character);
        e.keywords = vec!["十三爷".into()];
        store.upsert(e);
        assert_eq!(store.lookup_by_keyword("李十三").len(), 1);
        assert_eq!(store.lookup_by_keyword("十三爷").len(), 1);
        assert_eq!(store.lookup_by_keyword("不存在").len(), 0);
    }

    #[test]
    fn resident_entries_filters_by_mode() {
        let mut store = LoreStore::new();
        let mut a = sample("id-a", "常驻", LoreType::Rule);
        a.load_mode = LoreLoadMode::Resident;
        let mut b = sample("id-b", "自动", LoreType::Rule);
        b.load_mode = LoreLoadMode::Auto;
        store.upsert(a);
        store.upsert(b);
        let res = store.resident_entries();
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].name, "常驻");
    }

    #[test]
    fn save_load_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = WorldPaths::new(tmp.path().to_path_buf());
        paths.ensure_dirs().unwrap();

        let mut store = LoreStore::with_budget(12345);
        let mut a = sample("id-a", "李十三", LoreType::Character);
        a.importance = LoreImportance::Major;
        a.keywords = vec!["十三爷".into()];
        a.content = "正文…".into();
        store.upsert(a);
        store.upsert(sample("id-b", "长安城", LoreType::Location));

        store.save(&paths).unwrap();
        assert!(paths.lore_items().exists());

        let loaded = LoreStore::load(&paths).unwrap();
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded.resident_budget, 12345);
        assert_eq!(loaded.get("id-a").unwrap().name, "李十三");
        // index 也应被重建
        assert_eq!(loaded.lookup_by_keyword("十三爷").len(), 1);
        assert_eq!(loaded.by_type(LoreType::Location).len(), 1);
    }

    #[test]
    fn load_from_missing_returns_empty_store() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = WorldPaths::new(tmp.path().to_path_buf());
        // 故意不 ensure_dirs —— items.json 不存在
        let store = LoreStore::load(&paths).unwrap();
        assert!(store.is_empty());
        assert_eq!(store.resident_budget, DEFAULT_RESIDENT_BUDGET);
    }

    #[test]
    fn load_rejects_future_schema_version() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = WorldPaths::new(tmp.path().to_path_buf());
        paths.ensure_dirs().unwrap();
        let bogus = serde_json::json!({
            "schema_version": LORE_ITEMS_SCHEMA_VERSION + 1,
            "resident_budget": 100,
            "entries": []
        });
        std::fs::write(paths.lore_items(), bogus.to_string()).unwrap();
        let err = LoreStore::load(&paths).unwrap_err();
        assert!(matches!(err, LoreStoreError::UnsupportedSchema(_)));
    }

    #[test]
    fn save_is_atomic_no_tmp_left_behind() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = WorldPaths::new(tmp.path().to_path_buf());
        paths.ensure_dirs().unwrap();
        let mut store = LoreStore::new();
        store.upsert(sample("id", "n", LoreType::Character));
        store.save(&paths).unwrap();
        // 目录中不应留 items.json.tmp
        let leftover: Vec<_> = std::fs::read_dir(paths.lore_dir())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|d| {
                d.path()
                    .extension()
                    .and_then(|s| s.to_str())
                    .map(|s| s == "tmp")
                    .unwrap_or(false)
            })
            .collect();
        assert!(leftover.is_empty(), "atomic save 应该不留 .tmp");
    }

    #[test]
    fn hydrate_from_worldbook_lifts_and_skips_duplicates() {
        let mut store = LoreStore::new();
        let wb_entries = vec![
            crate::persistence::WorldbookEntry {
                uid: "wb-1".into(),
                keys: vec!["角色".into()],
                content: "内容1".into(),
                ..Default::default()
            },
            crate::persistence::WorldbookEntry {
                uid: "wb-2".into(),
                keys: vec!["地点".into()],
                content: "内容2".into(),
                ..Default::default()
            },
        ];
        let (added, skipped) = store.hydrate_from_worldbook(&wb_entries);
        assert_eq!(added, 2);
        assert_eq!(skipped, 0);

        // 再次 hydrate —— 应全部跳过
        let (added2, skipped2) = store.hydrate_from_worldbook(&wb_entries);
        assert_eq!(added2, 0);
        assert_eq!(skipped2, 2);
    }

    #[test]
    fn hydrate_from_world_walks_worldbook_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = WorldPaths::new(tmp.path().to_path_buf());
        paths.ensure_dirs().unwrap();

        let wb = Worldbook::new(&paths);
        let entry = crate::persistence::WorldbookEntry {
            uid: "wb-x".into(),
            keys: vec!["李十三".into()],
            content: "正文".into(),
            ..Default::default()
        };
        wb.append(&entry).unwrap();

        let store = hydrate_from_world(&paths).unwrap();
        assert_eq!(store.len(), 1);
        assert_eq!(store.get("wb-x").unwrap().name, "李十三");
    }
}
