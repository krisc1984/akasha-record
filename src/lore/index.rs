//! Phase 3.5 #31 —— `LoreIndex`：`LoreEntry` 的检索索引。
//!
//! # 定位
//!
//! `LoreStore` 持有 `HashMap<LoreId, LoreEntry>` 作为主存储；`LoreIndex`
//! 是它的**倒排索引副本**，用于两类查询：
//! 1. **keyword → LoreId**：拼 prompt 时"当前段落里出现了 'Alice'，找相关设定"
//! 2. **type → LoreId**：UI 分组、按类型批量注入
//!
//! # 关键约束
//!
//! - 索引不是权威源 —— 任何变更都通过 `LoreStore` 的 CRUD 触发
//!   `insert` / `remove_by_id`。**避免**外部直接 mutate。
//! - keyword 匹配采用**大小写不敏感 + 精确串**（`==`），不做分词/子串匹配。
//!   这样索引小、行为可预期；模糊匹配交给上层。
//! - 同一个 `LoreId` 可以被多个 keyword 引用；`Vec<LoreId>` 保留插入顺序 ——
//!   便于测试与稳定注入。

use std::collections::BTreeMap;

use super::entry::{LoreEntry, LoreId, LoreType};

/// 检索索引 —— 建议只由 [`LoreStore`](super::store::LoreStore) 拥有并维护。
#[derive(Debug, Clone, Default)]
pub struct LoreIndex {
    by_keyword: BTreeMap<String, Vec<LoreId>>,
    by_type: BTreeMap<LoreType, Vec<LoreId>>,
}

impl LoreIndex {
    pub fn new() -> Self {
        Self::default()
    }

    /// 插入一条 `entry`，把 `name` + `keywords` + `tags` 全部计入 keyword 索引。
    ///
    /// 若同一 `id` 之前已被 `insert` 过，请先调用 [`Self::remove_by_id`]，否则
    /// 索引里会重复出现该 id。
    pub fn insert(&mut self, entry: &LoreEntry) {
        for kw in entry.all_keywords() {
            let norm = normalize(kw);
            if norm.is_empty() {
                continue;
            }
            let list = self.by_keyword.entry(norm).or_default();
            if !list.contains(&entry.id) {
                list.push(entry.id.clone());
            }
        }
        let list = self.by_type.entry(entry.entry_type).or_default();
        if !list.contains(&entry.id) {
            list.push(entry.id.clone());
        }
    }

    /// 从所有索引里剔除 `id`。缺失时静默返回。
    pub fn remove_by_id(&mut self, id: &str) {
        for v in self.by_keyword.values_mut() {
            v.retain(|x| x != id);
        }
        for v in self.by_type.values_mut() {
            v.retain(|x| x != id);
        }
        // 清理空桶，避免长期泄漏
        self.by_keyword.retain(|_, v| !v.is_empty());
        self.by_type.retain(|_, v| !v.is_empty());
    }

    /// 精确 keyword 查找（大小写不敏感）。
    pub fn lookup_keyword(&self, kw: &str) -> &[LoreId] {
        let norm = normalize(kw);
        self.by_keyword
            .get(&norm)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    /// 按类型返回 id 列表（插入顺序）。
    pub fn by_type(&self, t: LoreType) -> &[LoreId] {
        self.by_type.get(&t).map(|v| v.as_slice()).unwrap_or(&[])
    }

    /// 已索引的 keyword 数（诊断/测试用）。
    pub fn keyword_count(&self) -> usize {
        self.by_keyword.len()
    }

    /// 已索引的类型桶数。
    pub fn type_bucket_count(&self) -> usize {
        self.by_type.len()
    }

    /// 清空索引（`LoreStore::clear` 会用到）。
    pub fn clear(&mut self) {
        self.by_keyword.clear();
        self.by_type.clear();
    }
}

fn normalize(s: &str) -> String {
    // ASCII lowercase；对中文/其它 UTF-8 字符是 no-op。
    s.trim().to_lowercase()
}

// ─────────────────────────────────────────────────────────────────────────
// tests
// ─────────────────────────────────────────────────────────────────────────
#[cfg(test)]
mod tests {
    use super::*;

    fn sample(id: &str, name: &str, ty: LoreType, keywords: &[&str]) -> LoreEntry {
        let mut e = LoreEntry::new(id, name, ty);
        e.keywords = keywords.iter().map(|s| s.to_string()).collect();
        e
    }

    #[test]
    fn insert_indexes_name_keywords_and_type() {
        let mut idx = LoreIndex::new();
        let e = sample("id-1", "李十三", LoreType::Character, &["李郎", "十三爷"]);
        idx.insert(&e);
        assert_eq!(idx.lookup_keyword("李十三"), &["id-1".to_string()]);
        assert_eq!(idx.lookup_keyword("李郎"), &["id-1".to_string()]);
        assert_eq!(idx.by_type(LoreType::Character), &["id-1".to_string()]);
    }

    #[test]
    fn lookup_is_case_insensitive() {
        let mut idx = LoreIndex::new();
        idx.insert(&sample("id-1", "Ada Lovelace", LoreType::Character, &[]));
        assert_eq!(idx.lookup_keyword("ada lovelace"), &["id-1".to_string()]);
        assert_eq!(idx.lookup_keyword("ADA LOVELACE"), &["id-1".to_string()]);
    }

    #[test]
    fn remove_purges_all_references() {
        let mut idx = LoreIndex::new();
        idx.insert(&sample("id-1", "李十三", LoreType::Character, &["李郎"]));
        idx.insert(&sample("id-2", "张三", LoreType::Character, &["三哥"]));

        idx.remove_by_id("id-1");
        assert!(idx.lookup_keyword("李十三").is_empty());
        assert!(idx.lookup_keyword("李郎").is_empty());
        assert_eq!(idx.by_type(LoreType::Character), &["id-2".to_string()]);
    }

    #[test]
    fn empty_keyword_is_ignored() {
        let mut idx = LoreIndex::new();
        let mut e = LoreEntry::new("id", "", LoreType::Other);
        e.keywords = vec!["".into(), "   ".into(), "有效".into()];
        idx.insert(&e);
        assert!(idx.lookup_keyword("").is_empty());
        assert_eq!(idx.lookup_keyword("有效"), &["id".to_string()]);
    }

    #[test]
    fn re_insert_same_id_is_idempotent() {
        // 同一个 entry 被 insert 两次 —— id 不应在同一 keyword 桶里重复
        let mut idx = LoreIndex::new();
        let e = sample("id-1", "李十三", LoreType::Character, &["李郎"]);
        idx.insert(&e);
        idx.insert(&e);
        assert_eq!(idx.lookup_keyword("李十三"), &["id-1".to_string()]);
        assert_eq!(idx.lookup_keyword("李郎"), &["id-1".to_string()]);
    }

    #[test]
    fn clear_empties_all_buckets() {
        let mut idx = LoreIndex::new();
        idx.insert(&sample("id", "n", LoreType::Rule, &["kw"]));
        idx.clear();
        assert_eq!(idx.keyword_count(), 0);
        assert_eq!(idx.type_bucket_count(), 0);
    }

    #[test]
    fn multiple_ids_per_keyword_preserves_order() {
        let mut idx = LoreIndex::new();
        idx.insert(&sample("id-a", "长安", LoreType::Location, &["长安城"]));
        idx.insert(&sample("id-b", "长安故人", LoreType::Character, &["长安城"]));
        assert_eq!(
            idx.lookup_keyword("长安城"),
            &["id-a".to_string(), "id-b".to_string()]
        );
    }
}
