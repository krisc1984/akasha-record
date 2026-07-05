//! 从小说文本抽取世界观条目（design.md §12.6 / Phase 3.3）。
//!
//! 目标场景：作者手上已经有一份完成度较高的小说草稿，希望将其中的**人名 /
//! 地名 / 组织名 / 关键道具**批量抽取为 SillyTavern World Info 条目，作为
//! 后续 Coding Agent 编辑器角色的参考素材。
//!
//! 本模块专注于"离线可解释的启发式抽取"—— **不**调用 LLM，输出结果被视作
//! 候选列表，用户可以在 UI 里勾选、合并、丢弃。这与 §12.6 的"半自动导入"
//! 定位一致：机器负责扫描 + 分块，人负责鉴别 + 命名。
//!
//! # 流程
//! 1. [`segment_chapters`]：按常见章节标题正则切分文本
//! 2. [`extract_candidates`]：在整个文本上扫描高频专有名词
//! 3. [`build_worldbook_entries`]：把候选合并为 [`WorldbookEntry`]，
//!    `content` 字段取该名字首次出现的段落作为 seed
//! 4. [`import_novel_to_worldbook`]：一站式，落盘到 `worlds/{id}/worldbook/`

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::silly_tavern::ImportError;
use crate::persistence::{worldbook::Worldbook, WorldPaths, WorldbookEntry};

/// 内置的章节标题正则 —— 中文 `第X章`、英文 `Chapter N`、Markdown `#` 一级标题。
pub const BUILTIN_CHAPTER_PATTERN: &str =
    r"(?m)^\s*(?:第[\s]*[0-9零一二三四五六七八九十百千万两]+[\s]*[章回节篇卷]|Chapter\s+[0-9IVXLCDM]+|#\s+.+)[^\n]*$";

// ─────────────────────────────────────────────────────────────────────────
// Phase 3.3 #14：NovelImportConfig（分割策略 / 正则 / 章节命名）
// ─────────────────────────────────────────────────────────────────────────

/// 章节分割策略。四个变体对齐 tasks.md #15–#18；本 crate 目前只把 `Builtin`
/// 和 `CustomRegex` 做**功能级**支持，`LocalRegex`（从样本推断）/ `AIAgentRegex`
/// （借 expansion_agent 推断）以配置形式先存在，具体推断逻辑由后续 tasks
/// 补齐。三者从"数据格式"层已经就绪 —— 上层 UI / 存档可以序列化任何变体。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SplitStrategy {
    /// 使用内置正则（[`BUILTIN_CHAPTER_PATTERN`]）。**已实现**。
    Builtin,
    /// 由本地 heuristics 从样本推断出的正则；调用方（UI 或 CLI）负责推断，
    /// 推断结果落到 `pattern`。**当前**：等价于 [`SplitStrategy::CustomRegex`]。
    LocalRegex { pattern: String },
    /// 由 `expansion_agent` 推断的正则；`hint` 是给 Agent 的样本或指令。
    /// 具体推断路径见 tasks.md Phase 3.3 #17；本 crate 只序列化配置，不执行推断。
    AiAgentRegex { hint: String },
    /// 用户手工填入的正则。**已实现**。
    CustomRegex { pattern: String },
}

impl SplitStrategy {
    /// 若该策略能在纯本地无 IO 情况下解析为一个 `Regex`，返回它；否则返回
    /// `None`（例如 `AiAgentRegex` 尚未拿到推断结果）。
    pub fn resolve_regex(&self) -> Option<Result<Regex, regex::Error>> {
        match self {
            SplitStrategy::Builtin => Some(Regex::new(BUILTIN_CHAPTER_PATTERN)),
            SplitStrategy::LocalRegex { pattern } | SplitStrategy::CustomRegex { pattern } => {
                if pattern.is_empty() {
                    None
                } else {
                    Some(Regex::new(pattern))
                }
            }
            SplitStrategy::AiAgentRegex { .. } => None,
        }
    }
}

impl Default for SplitStrategy {
    fn default() -> Self {
        SplitStrategy::Builtin
    }
}

/// 章节命名模板。
///
/// - `template`：`{index}` 替换为 1-based 序号（可用 `start_index` 偏移），
///   `{title}` 替换为原文中的标题（可用 `keep_original_title` 关掉，避免重复）。
/// - `start_index`：`{index}` 的起始值。默认 1。
/// - `keep_original_title`：若为 false，`{title}` 被替换为空串。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChapterNaming {
    pub template: String,
    pub start_index: usize,
    pub keep_original_title: bool,
}

impl Default for ChapterNaming {
    fn default() -> Self {
        Self {
            template: "第{index}章 {title}".to_string(),
            start_index: 1,
            keep_original_title: true,
        }
    }
}

impl ChapterNaming {
    /// 按 `template` 渲染最终的章节名。空 `{title}` 会导致模板末尾的空格被裁剪。
    pub fn format(&self, ordinal: usize, original_title: &str) -> String {
        let index = self.start_index + ordinal.saturating_sub(1);
        let title = if self.keep_original_title {
            original_title.trim().to_string()
        } else {
            String::new()
        };
        let rendered = self
            .template
            .replace("{index}", &index.to_string())
            .replace("{title}", &title);
        // 去掉因为空 title 造成的尾部悬挂空白 / 标点
        rendered.trim_end_matches(|c: char| c.is_whitespace() || c == ':' || c == '：').to_string()
    }
}

/// 小说导入总配置（tasks.md Phase 3.3 #14）。
///
/// 序列化格式：JSON / TOML 均可（`serde` 支持）；`SplitStrategy` 使用带 `kind`
/// 标签的内部枚举，容错、可读。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NovelImportConfig {
    /// 分割策略。
    pub strategy: SplitStrategy,
    /// 章节命名模板。
    pub naming: ChapterNaming,
    /// 少于此字数的章节被判为噪声（如空标题行）而丢弃。默认 0 = 不过滤。
    pub min_chapter_chars: usize,
    /// 是否顺带扫描候选专有名词并写入 worldbook。
    pub extract_lore: bool,
    /// 候选专有名词至少要出现多少次才写入。默认 2。
    pub min_occurrences: usize,
}

impl Default for NovelImportConfig {
    fn default() -> Self {
        Self {
            strategy: SplitStrategy::default(),
            naming: ChapterNaming::default(),
            min_chapter_chars: 0,
            extract_lore: true,
            min_occurrences: 2,
        }
    }
}

impl NovelImportConfig {
    /// 便利构造：使用内置分割策略 + 默认命名 + lore 扫描。
    pub fn builtin() -> Self {
        Self::default()
    }

    /// 便利构造：使用用户自定义正则（tasks.md Phase 3.3 #18）。
    pub fn with_custom_regex(pattern: impl Into<String>) -> Self {
        Self {
            strategy: SplitStrategy::CustomRegex {
                pattern: pattern.into(),
            },
            ..Self::default()
        }
    }
}


/// 章节切片。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chapter {
    /// 章节序号（1-based，按出现顺序）。
    pub index: usize,
    /// 原文中出现的标题（`第X章 XXX` / `Chapter 1: ...`）；无标题时为空字符串。
    pub title: String,
    /// 该章节的正文（不含标题行）。
    pub body: String,
}

/// 候选专有名词及其首次出现的段落。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoreCandidate {
    /// 候选关键词（人名 / 地名 / 组织名）。
    pub key: String,
    /// 出现次数（全文）。
    pub occurrences: usize,
    /// 首次出现的段落 —— 作为 worldbook 条目的 seed content。
    pub first_seen_paragraph: String,
}

// ─────────────────────────────────────────────────────────────────────────
// 章节切分
// ─────────────────────────────────────────────────────────────────────────

/// 按常见的章节标题格式切分小说。
///
/// 支持的模式（每行首匹配即可）：
/// - 中文：`第1章`、`第一章`、`第 1 章 名字`
/// - 英文：`Chapter 1`、`Chapter I: Title`
/// - 通用：`# Title`（Markdown 一级标题）
///
/// 若整篇没有匹配到任何标题，返回一个 `index = 1` 的单章节。
pub fn segment_chapters(text: &str) -> Vec<Chapter> {
    let re = Regex::new(BUILTIN_CHAPTER_PATTERN).expect("chapter regex compiles");
    segment_with_regex(text, &re)
}

/// 按 [`NovelImportConfig`] 分割章节，并按 [`ChapterNaming`] 重命名标题。
///
/// - 策略无法本地解析（例如 `AiAgentRegex` 尚未拿到推断结果）→ 落回 [`Builtin`]，
///   同时在章节 body 前缀里附一条 comment 提示。**不**抛错 —— 该函数要在 UI
///   预览阶段被大量调用，容错优先。
/// - `min_chapter_chars` 过滤空章节 / 只有标题的章节。
///
/// [`Builtin`]: SplitStrategy::Builtin
pub fn segment_chapters_with(text: &str, cfg: &NovelImportConfig) -> Vec<Chapter> {
    let re = match cfg.strategy.resolve_regex() {
        Some(Ok(r)) => r,
        _ => Regex::new(BUILTIN_CHAPTER_PATTERN).expect("chapter regex compiles"),
    };
    let raw = segment_with_regex(text, &re);
    raw.into_iter()
        .filter(|c| c.body.chars().count() >= cfg.min_chapter_chars)
        .enumerate()
        .map(|(i, mut c)| {
            let ordinal = i + 1;
            let original = std::mem::take(&mut c.title);
            c.index = ordinal;
            c.title = cfg.naming.format(ordinal, &original);
            c
        })
        .collect()
}

fn segment_with_regex(text: &str, re: &Regex) -> Vec<Chapter> {
    let mut chapters = Vec::new();
    let mut last_end = 0usize;
    let mut last_title = String::new();

    for m in re.find_iter(text) {
        if !last_title.is_empty() || last_end > 0 {
            let body = text[last_end..m.start()].trim().to_string();
            chapters.push(Chapter {
                index: chapters.len() + 1,
                title: std::mem::take(&mut last_title),
                body,
            });
        } else if m.start() > 0 {
            // 首个标题之前有正文 —— 视为"前言"章节
            let body = text[..m.start()].trim().to_string();
            if !body.is_empty() {
                chapters.push(Chapter {
                    index: chapters.len() + 1,
                    title: String::new(),
                    body,
                });
            }
        }
        last_title = m.as_str().trim().to_string();
        last_end = m.end();
    }

    // 收尾：最后一个标题之后剩下的文本
    let tail = text[last_end..].trim();
    if !last_title.is_empty() || !tail.is_empty() {
        chapters.push(Chapter {
            index: chapters.len() + 1,
            title: last_title,
            body: tail.to_string(),
        });
    }

    if chapters.is_empty() {
        // 没有任何匹配 —— 整篇作为单章节
        chapters.push(Chapter {
            index: 1,
            title: String::new(),
            body: text.trim().to_string(),
        });
    }

    chapters
}

// ─────────────────────────────────────────────────────────────────────────
// 候选抽取
// ─────────────────────────────────────────────────────────────────────────

/// 抽取候选专有名词。
///
/// 启发式规则：
/// 1. **中文引号内的短串**：`「小明」`、`『长安城』` —— 引号在中文小说里几乎
///    专属对话或强调名词，命中率高。
/// 2. **英文连续大写词**：`Ada Lovelace`、`The Great Library` —— 至少两个词
///    或单词 ≥ 4 字符。
/// 3. **中文常见姓氏 + 单/双名**：极简白名单，命中即收。
///
/// 多种启发式的命中如果落在**同一个字符区间**，只按一次计数（避免"张三"被
/// 引号规则和姓氏规则双计）。
///
/// `min_occurrences`：出现次数低于该阈值的候选被丢弃（默认建议 2）。
pub fn extract_candidates(text: &str, min_occurrences: usize) -> Vec<LoreCandidate> {
    // 先收集所有 (start_byte, end_byte, key) 三元组，然后按 start 位置去重 ——
    // 保证同一段文本不会被多个规则重复计数。
    let mut spans: Vec<(usize, usize, String)> = Vec::new();

    // 1. 中文引号
    let quoted_zh = Regex::new(r"[「『]([^「」『』\n]{1,20})[」』]").expect("re");
    for cap in quoted_zh.captures_iter(text) {
        if let Some(m) = cap.get(1) {
            let s = m.as_str().trim();
            if is_reasonable_key(s) {
                spans.push((m.start(), m.end(), s.to_string()));
            }
        }
    }

    // 2. 英文专有名词（大写开头，可多词）
    let en_proper =
        Regex::new(r"\b([A-Z][a-zA-Z]{2,}(?:\s+[A-Z][a-zA-Z]{2,}){0,3})\b").expect("re");
    for cap in en_proper.captures_iter(text) {
        if let Some(m) = cap.get(1) {
            let s = m.as_str().trim();
            if !is_common_english_stopword(s) && is_reasonable_key(s) {
                spans.push((m.start(), m.end(), s.to_string()));
            }
        }
    }

    // 3. 中文姓氏 + 名（2~3 字）
    let zh_name = Regex::new(
        r"(?:王|李|张|刘|陈|杨|黄|赵|吴|周|徐|孙|马|朱|胡|林|郭|何|高|罗|郑|梁|谢|宋|唐|许|韩|冯|邓|曹|彭|苏|叶|吕|魏|蒋|沈|田|杜|丁|贾|范|傅|方|石|白|崔|程|龙|万|段|雷|钱|汤|尹|黎|易|常|武|乔|贺|赖|龚|文|夏|余|潘|袁|于|董|阎|温|阮|钟|凌|皇甫|欧阳|司马|上官|东方|独孤|轩辕|慕容|司徒|司空)[\u4e00-\u9fa5]{1,2}",
    )
    .expect("re");
    for m in zh_name.find_iter(text) {
        let s = m.as_str().trim();
        if is_reasonable_key(s) {
            spans.push((m.start(), m.end(), s.to_string()));
        }
    }

    // 按 start 排序后去重：任何两个命中如果 start 相同或存在包含关系，都只保留一次。
    spans.sort_by_key(|(s, _, _)| *s);
    let mut deduped: Vec<(usize, usize, String)> = Vec::with_capacity(spans.len());
    for span in spans {
        if let Some(last) = deduped.last() {
            // 完全重叠或后者被前者包含 —— 跳过
            if span.0 < last.1 && span.1 <= last.1 {
                continue;
            }
        }
        deduped.push(span);
    }

    // 汇总
    let mut hits: BTreeMap<String, usize> = BTreeMap::new();
    for (_, _, key) in deduped {
        *hits.entry(key).or_insert(0) += 1;
    }

    let mut out = Vec::new();
    for (key, count) in hits {
        if count < min_occurrences {
            continue;
        }
        let para = first_paragraph_containing(text, &key).unwrap_or_default();
        out.push(LoreCandidate {
            key,
            occurrences: count,
            first_seen_paragraph: para,
        });
    }
    // 按出现次数降序 —— 更热门的名字排前面
    out.sort_by(|a, b| b.occurrences.cmp(&a.occurrences).then_with(|| a.key.cmp(&b.key)));
    out
}

fn is_reasonable_key(s: &str) -> bool {
    let len = s.chars().count();
    (2..=20).contains(&len)
}

fn is_common_english_stopword(s: &str) -> bool {
    // 只处理单个大写词的极常见起始 —— 多词组合几乎不会误伤
    matches!(
        s,
        "The" | "This" | "That" | "There" | "These" | "Those"
            | "And" | "But" | "For" | "Nor" | "Yet" | "So"
            | "When" | "Where" | "Why" | "How" | "What" | "Who"
            | "It" | "Is" | "Are" | "Was" | "Were" | "Be" | "Been"
            | "I" | "You" | "We" | "They" | "He" | "She"
    )
}

fn first_paragraph_containing(text: &str, needle: &str) -> Option<String> {
    text.split("\n\n")
        .map(|p| p.trim())
        .find(|p| p.contains(needle))
        .map(|p| {
            // 段落太长时截断，保留前 400 字符（按 char 数，避免 UTF-8 边界问题）
            let mut out: String = p.chars().take(400).collect();
            if p.chars().count() > 400 {
                out.push('…');
            }
            out
        })
}

// ─────────────────────────────────────────────────────────────────────────
// 组装为 WorldbookEntry
// ─────────────────────────────────────────────────────────────────────────

/// 将候选列表转成 SillyTavern World Info 条目。
pub fn build_worldbook_entries(candidates: &[LoreCandidate]) -> Vec<WorldbookEntry> {
    candidates
        .iter()
        .map(|c| WorldbookEntry {
            uid: c.key.clone(),
            keys: vec![c.key.clone()],
            secondary_keys: Vec::new(),
            content: if c.first_seen_paragraph.is_empty() {
                format!("[候选条目] {}（全文出现 {} 次）", c.key, c.occurrences)
            } else {
                format!(
                    "[候选条目] {}\n\n（首次出现，全文 {} 次）\n{}",
                    c.key, c.occurrences, c.first_seen_paragraph
                )
            },
            comment: format!("auto-extracted from novel; occurrences={}", c.occurrences),
            constant: false,
            selective: true,
            order: 100,
            position: 0,
            disable: false,
            probability: 100,
            extensions: Default::default(),
        })
        .collect()
}

/// 一站式：读小说 → 抽候选 → 写入 worldbook/。
///
/// 返回实际写入的条目数量。已存在的 slug 会被覆盖 —— 调用方负责事先备份。
pub fn import_novel_to_worldbook(
    novel_path: impl AsRef<Path>,
    dest: &WorldPaths,
    min_occurrences: usize,
) -> Result<usize, ImportError> {
    let cfg = NovelImportConfig {
        min_occurrences,
        ..Default::default()
    };
    import_novel_to_worldbook_with(novel_path, dest, &cfg)
}

/// [`import_novel_to_worldbook`] 的 config 版本 —— 走完整的 [`NovelImportConfig`]。
///
/// 返回：`(章节数, 写入的 worldbook 条目数)` 合流为单个数字（条目数）以便调用方
/// 关心的场景；章节可另外通过 [`segment_chapters_with`] 获取用于预览 UI。
pub fn import_novel_to_worldbook_with(
    novel_path: impl AsRef<Path>,
    dest: &WorldPaths,
    cfg: &NovelImportConfig,
) -> Result<usize, ImportError> {
    let text = fs::read_to_string(novel_path.as_ref())?;
    dest.ensure_dirs()
        .map_err(|e| ImportError::Other(e.to_string()))?;

    // 章节切分 —— 目前仅用于消费方 UI 预览；lore 抽取直接在全文进行。
    let _chapters = segment_chapters_with(&text, cfg);

    if !cfg.extract_lore {
        return Ok(0);
    }
    let candidates = extract_candidates(&text, cfg.min_occurrences);
    let entries = build_worldbook_entries(&candidates);
    let wb = Worldbook::new(dest);
    for entry in &entries {
        wb.append(entry)
            .map_err(|e| ImportError::Other(e.to_string()))?;
    }
    Ok(entries.len())
}

// ─────────────────────────────────────────────────────────────────────────
// Phase 3.3 #18：CustomRegex 用户输入实时预览
// ─────────────────────────────────────────────────────────────────────────

/// UI 预览用的紧凑章节视图。**不含**正文全文，只截取一小段用于展示。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChapterPreview {
    pub index: usize,
    pub title: String,
    /// 该章节正文的字符数（按 UTF-8 char 计，非字节）。
    pub char_count: usize,
    /// 首段截断，默认 200 字符。用户在 UI 里能立即看到"分对没分对"。
    pub body_snippet: String,
}

/// 每章预览截取的最大字符数。
pub const PREVIEW_SNIPPET_CHARS: usize = 200;

/// `preview_segments` 的返回：**要么给出章节列表，要么给出用户可读的错误**。
///
/// UI 层典型用法（伪码）：
/// ```text
/// on_text_input_change(pattern):
///     cfg = NovelImportConfig::with_custom_regex(pattern)
///     match preview_segments(novel_text, &cfg):
///         Ok { chapters, .. } => update_chapter_list(chapters)
///         InvalidPattern { message } => show_inline_error(message)
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PreviewOutcome {
    /// 成功切分。
    Ok {
        chapters: Vec<ChapterPreview>,
        /// 总字符数（含所有章节 body）。UI 可用于展示"共 X 字，Y 章"。
        total_chars: usize,
    },
    /// 策略配置无法产生 regex —— 常见为用户在 `CustomRegex` 输入框里
    /// 打了半截 / 写错了转义。`message` 是给终端用户的中文提示。
    InvalidPattern { message: String },
}

impl PreviewOutcome {
    pub fn is_ok(&self) -> bool {
        matches!(self, PreviewOutcome::Ok { .. })
    }
    pub fn chapters(&self) -> Option<&[ChapterPreview]> {
        match self {
            PreviewOutcome::Ok { chapters, .. } => Some(chapters),
            PreviewOutcome::InvalidPattern { .. } => None,
        }
    }
}

/// 给定 config 和小说文本，产出章节预览。
///
/// # 契约（Phase 3.3 #18）
/// - **`CustomRegex` 时不做 fallback**：正则编译失败或 pattern 为空 → 直接返回
///   [`PreviewOutcome::InvalidPattern`]，让 UI 提示用户改正。这是"实时预览"
///   的关键 UX —— 不能默默替换用户的输入。
/// - **`LocalRegex` 同理**：`pattern` 为空视为"推断尚未产出结果"，同样返回
///   `InvalidPattern`，提示上层跑 heuristics。
/// - **`AiAgentRegex`**：hint 是给 Agent 的指令，本地无法执行，返回
///   `InvalidPattern` 提示"等待 expansion_agent 响应"。
/// - **`Builtin`**：一律成功。
pub fn preview_segments(text: &str, cfg: &NovelImportConfig) -> PreviewOutcome {
    // 严格分派：不像 segment_chapters_with 那样静默 fallback。
    let re = match &cfg.strategy {
        SplitStrategy::Builtin => match Regex::new(BUILTIN_CHAPTER_PATTERN) {
            Ok(r) => r,
            Err(e) => {
                return PreviewOutcome::InvalidPattern {
                    message: format!("内置正则编译失败（bug）：{e}"),
                }
            }
        },
        SplitStrategy::CustomRegex { pattern } => {
            if pattern.is_empty() {
                return PreviewOutcome::InvalidPattern {
                    message: "自定义正则为空，请输入分割模式".to_string(),
                };
            }
            match Regex::new(pattern) {
                Ok(r) => r,
                Err(e) => {
                    return PreviewOutcome::InvalidPattern {
                        message: format!("正则编译失败：{e}"),
                    }
                }
            }
        }
        SplitStrategy::LocalRegex { pattern } => {
            if pattern.is_empty() {
                return PreviewOutcome::InvalidPattern {
                    message: "本地推断尚未产生正则，请先运行样本推断".to_string(),
                };
            }
            match Regex::new(pattern) {
                Ok(r) => r,
                Err(e) => {
                    return PreviewOutcome::InvalidPattern {
                        message: format!("本地推断的正则无法编译：{e}"),
                    }
                }
            }
        }
        SplitStrategy::AiAgentRegex { .. } => {
            return PreviewOutcome::InvalidPattern {
                message: "该策略需要 expansion_agent 推断结果，暂无法本地预览"
                    .to_string(),
            }
        }
    };

    // 用底层切分器 —— 不走 segment_chapters_with 是为了不重复做正则编译。
    let raw = segment_with_regex(text, &re);
    let previews: Vec<ChapterPreview> = raw
        .into_iter()
        .filter(|c| c.body.chars().count() >= cfg.min_chapter_chars)
        .enumerate()
        .map(|(i, c)| {
            let ordinal = i + 1;
            let final_title = cfg.naming.format(ordinal, &c.title);
            let char_count = c.body.chars().count();
            let body_snippet = truncate_chars(&c.body, PREVIEW_SNIPPET_CHARS);
            ChapterPreview {
                index: ordinal,
                title: final_title,
                char_count,
                body_snippet,
            }
        })
        .collect();

    let total_chars: usize = previews.iter().map(|p| p.char_count).sum();
    PreviewOutcome::Ok {
        chapters: previews,
        total_chars,
    }
}

/// 按字符数（不是字节）安全截断字符串，超长部分尾巴加省略号 `…`。
fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut out: String = s.chars().take(max_chars).collect();
    if s.chars().count() > max_chars {
        out.push('…');
    }
    out
}

// ─────────────────────────────────────────────────────────────────────────
// tests
// ─────────────────────────────────────────────────────────────────────────
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_chinese_chapters() {
        let text = "\
第一章 序幕
夜色沉沉。

第二章 长安
长安城下着雨。

第三章 归途
终于回家。
";
        let chapters = segment_chapters(text);
        assert_eq!(chapters.len(), 3);
        assert!(chapters[0].title.starts_with("第一章"));
        assert!(chapters[1].body.contains("长安城"));
    }

    #[test]
    fn segments_english_chapters() {
        let text = "\
Chapter 1: The Beginning
Ada opened her eyes.

Chapter 2: The Library
Ada walked into the Great Library.
";
        let chapters = segment_chapters(text);
        assert_eq!(chapters.len(), 2);
        assert!(chapters[1].title.contains("Chapter 2"));
    }

    #[test]
    fn no_headings_yields_single_chapter() {
        let text = "just some running prose without headings.";
        let chapters = segment_chapters(text);
        assert_eq!(chapters.len(), 1);
        assert_eq!(chapters[0].index, 1);
        assert!(chapters[0].title.is_empty());
    }

    #[test]
    fn extracts_quoted_chinese_names() {
        let text = "「小明」走进屋里。\n\n后来「小明」又出去了。";
        let cands = extract_candidates(text, 2);
        assert!(cands.iter().any(|c| c.key == "小明" && c.occurrences >= 2));
    }

    #[test]
    fn extracts_english_proper_nouns() {
        let text = "Ada Lovelace wrote the notes.\n\nAda Lovelace was brilliant.";
        let cands = extract_candidates(text, 2);
        assert!(cands.iter().any(|c| c.key == "Ada Lovelace"));
    }

    #[test]
    fn filters_by_min_occurrences() {
        let text = "「张三」出场了一次。「李四」也只出现这一次。";
        let cands = extract_candidates(text, 2);
        assert!(cands.is_empty(), "min_occurrences=2 应过滤掉单次出现");
    }

    #[test]
    fn common_english_stopwords_are_not_candidates() {
        let text = "The quick brown fox. The lazy dog. There is nothing here.";
        let cands = extract_candidates(text, 2);
        assert!(cands.iter().all(|c| c.key != "The" && c.key != "There"));
    }

    #[test]
    fn candidates_sorted_by_frequency_desc() {
        let text = "\
「阿甲」出场。\n\n「阿甲」又出现。\n\n「阿甲」再来。\n\n「阿乙」出场。\n\n「阿乙」再来。";
        let cands = extract_candidates(text, 2);
        assert!(cands.len() >= 2, "expected ≥2 candidates, got {}", cands.len());
        assert_eq!(cands[0].key, "阿甲");
        assert!(cands[0].occurrences >= cands[1].occurrences);
    }

    #[test]
    fn build_entries_seeds_content_from_first_paragraph() {
        let cand = LoreCandidate {
            key: "Ada".into(),
            occurrences: 3,
            first_seen_paragraph: "Ada opened her eyes.".into(),
        };
        let entries = build_worldbook_entries(&[cand]);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].keys, vec!["Ada".to_string()]);
        assert!(entries[0].content.contains("Ada opened her eyes"));
        assert!(entries[0].content.contains("3 次"));
    }

    #[test]
    fn import_novel_writes_worldbook_files() {
        let tmp_novel = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(
            tmp_novel.path(),
            "「小明」走进屋里。\n\n「小明」看着窗外。\n\nAda Lovelace smiled. Ada Lovelace was here.\n",
        )
        .unwrap();

        let dest_dir = tempfile::tempdir().unwrap();
        let dest = crate::persistence::WorldPaths::new(dest_dir.path());

        let n = import_novel_to_worldbook(tmp_novel.path(), &dest, 2).unwrap();
        assert!(n >= 2, "expected ≥2 imported entries, got {n}");

        // 至少 n 个 NNNN-<slug>.json 文件被写入
        let mut count = 0;
        for entry in std::fs::read_dir(dest.worldbook_dir()).unwrap() {
            let e = entry.unwrap();
            if e.path().extension().and_then(|s| s.to_str()) == Some("json") {
                count += 1;
            }
        }
        assert_eq!(count, n, "worldbook 目录中的 json 文件数应等于导入的条目数");

        // 抽查其中一个，反序列化应成功且 key 非空
        let wb = crate::persistence::worldbook::Worldbook::new(&dest);
        let listed = wb.list().unwrap();
        assert_eq!(listed.len(), n);
        assert!(!listed[0].1.keys.is_empty());
    }

    // ──────────────── Phase 3.3 #14 — NovelImportConfig ────────────────

    #[test]
    fn default_config_uses_builtin_strategy() {
        let cfg = NovelImportConfig::default();
        assert_eq!(cfg.strategy, SplitStrategy::Builtin);
        assert_eq!(cfg.min_occurrences, 2);
        assert!(cfg.extract_lore);
        assert_eq!(cfg.naming.start_index, 1);
        assert!(cfg.naming.keep_original_title);
    }

    #[test]
    fn config_roundtrips_through_json() {
        // 各种策略变体一遍，确认 tag 化编码可读且能回环
        let cases = [
            NovelImportConfig::default(),
            NovelImportConfig {
                strategy: SplitStrategy::CustomRegex {
                    pattern: r"(?m)^卷[一二三]".into(),
                },
                naming: ChapterNaming {
                    template: "Vol.{index} — {title}".into(),
                    start_index: 0,
                    keep_original_title: true,
                },
                min_chapter_chars: 10,
                extract_lore: false,
                min_occurrences: 5,
            },
            NovelImportConfig {
                strategy: SplitStrategy::LocalRegex {
                    pattern: r"(?m)^Section \d+".into(),
                },
                ..Default::default()
            },
            NovelImportConfig {
                strategy: SplitStrategy::AiAgentRegex {
                    hint: "章节以「话」结尾".into(),
                },
                ..Default::default()
            },
        ];
        for cfg in cases {
            let json = serde_json::to_string(&cfg).unwrap();
            let round: NovelImportConfig = serde_json::from_str(&json).unwrap();
            assert_eq!(cfg, round, "roundtrip mismatch: {json}");
        }
    }

    #[test]
    fn split_strategy_tag_format_is_snake_case_kind() {
        // 契约：JSON 使用 { "kind": "builtin" } 形态；便于 UI 直接读写
        let json = serde_json::to_string(&SplitStrategy::Builtin).unwrap();
        assert!(json.contains("\"kind\":\"builtin\""), "got {json}");

        let json = serde_json::to_string(&SplitStrategy::CustomRegex {
            pattern: "abc".into(),
        })
        .unwrap();
        assert!(json.contains("\"kind\":\"custom_regex\""), "got {json}");
        assert!(json.contains("\"pattern\":\"abc\""), "got {json}");

        let json = serde_json::to_string(&SplitStrategy::AiAgentRegex {
            hint: "hint".into(),
        })
        .unwrap();
        assert!(json.contains("\"kind\":\"ai_agent_regex\""), "got {json}");
    }

    #[test]
    fn resolve_regex_returns_none_for_ai_and_empty() {
        assert!(SplitStrategy::AiAgentRegex {
            hint: "x".into(),
        }
        .resolve_regex()
        .is_none());
        assert!(SplitStrategy::CustomRegex { pattern: "".into() }
            .resolve_regex()
            .is_none());
        assert!(SplitStrategy::LocalRegex { pattern: "".into() }
            .resolve_regex()
            .is_none());
    }

    #[test]
    fn resolve_regex_returns_regex_for_builtin_and_custom() {
        let r = SplitStrategy::Builtin.resolve_regex().unwrap().unwrap();
        assert!(r.is_match("第1章 开场"));

        let r = SplitStrategy::CustomRegex {
            pattern: r"(?m)^卷".into(),
        }
        .resolve_regex()
        .unwrap()
        .unwrap();
        assert!(r.is_match("卷一 开场"));
    }

    #[test]
    fn chapter_naming_formats_index_and_title() {
        let n = ChapterNaming::default();
        assert_eq!(n.format(1, "序幕"), "第1章 序幕");
        assert_eq!(n.format(3, "  归途 "), "第3章 归途");
    }

    #[test]
    fn chapter_naming_can_drop_original_title() {
        let n = ChapterNaming {
            template: "Chapter {index}: {title}".into(),
            start_index: 10,
            keep_original_title: false,
        };
        assert_eq!(n.format(1, "ignored"), "Chapter 10");
        assert_eq!(n.format(2, "still ignored"), "Chapter 11");
    }

    #[test]
    fn segment_with_custom_regex_via_config() {
        let text = "\
卷一 开端
故事从这里开始。

卷二 转折
关键剧情。

卷三 尾声
落幕。
";
        let cfg = NovelImportConfig {
            strategy: SplitStrategy::CustomRegex {
                pattern: r"(?m)^卷[一二三四五六七八九十]".into(),
            },
            naming: ChapterNaming {
                template: "第{index}卷 {title}".into(),
                start_index: 1,
                keep_original_title: true,
            },
            ..Default::default()
        };
        let chapters = segment_chapters_with(text, &cfg);
        assert_eq!(chapters.len(), 3);
        assert!(chapters[0].title.starts_with("第1卷"));
        assert!(chapters[2].title.starts_with("第3卷"));
    }

    #[test]
    fn segment_with_min_chapter_chars_filters_short_ones() {
        let text = "\
第一章
第二章
一段有意义的正文，超过阈值。

第三章
";
        let cfg = NovelImportConfig {
            strategy: SplitStrategy::Builtin,
            min_chapter_chars: 5,
            ..Default::default()
        };
        let chapters = segment_chapters_with(text, &cfg);
        // 前两章 body 都很短，末章 body 为空 —— 只保留第二章
        assert_eq!(chapters.len(), 1);
        assert!(chapters[0].body.contains("超过阈值"));
    }

    #[test]
    fn ai_agent_regex_falls_back_to_builtin() {
        let text = "第一章 序幕\n夜色沉沉。\n\n第二章 长安\n长安下雨。";
        let cfg = NovelImportConfig {
            strategy: SplitStrategy::AiAgentRegex {
                hint: "尚未推断".into(),
            },
            ..Default::default()
        };
        let chapters = segment_chapters_with(text, &cfg);
        assert_eq!(chapters.len(), 2, "should fall back to builtin, got {chapters:?}");
    }

    #[test]
    fn import_novel_with_config_extract_lore_false_skips_worldbook() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(
            tmp.path(),
            "「小明」出场。\n\n「小明」再来。\n",
        )
        .unwrap();
        let dest_dir = tempfile::tempdir().unwrap();
        let dest = crate::persistence::WorldPaths::new(dest_dir.path());

        let cfg = NovelImportConfig {
            extract_lore: false,
            ..Default::default()
        };
        let n = import_novel_to_worldbook_with(tmp.path(), &dest, &cfg).unwrap();
        assert_eq!(n, 0);
        assert!(!dest.worldbook_dir().exists() || std::fs::read_dir(dest.worldbook_dir()).unwrap().next().is_none());
    }

    // ─────────── Phase 3.3 #18 — CustomRegex 实时预览 ───────────

    const SAMPLE_NOVEL: &str = "\
第一章 序幕
夜色沉沉，风声呼啸。

第二章 长安
长安城下着雨，商队没入城门。

第三章 归途
终于走上归家的路。
";

    #[test]
    fn preview_builtin_succeeds() {
        let cfg = NovelImportConfig::default();
        let out = preview_segments(SAMPLE_NOVEL, &cfg);
        match out {
            PreviewOutcome::Ok {
                chapters,
                total_chars,
            } => {
                assert_eq!(chapters.len(), 3);
                assert!(chapters[0].title.starts_with("第1章"));
                assert!(chapters[0].body_snippet.contains("夜色"));
                let sum: usize = chapters.iter().map(|c| c.char_count).sum();
                assert_eq!(sum, total_chars);
                assert!(total_chars > 0);
            }
            other => panic!("expected Ok, got {other:?}"),
        }
    }

    #[test]
    fn preview_custom_regex_valid_pattern_succeeds() {
        let cfg = NovelImportConfig::with_custom_regex(r"(?m)^第[一二三四五六七八九十]章.*$");
        let out = preview_segments(SAMPLE_NOVEL, &cfg);
        assert!(out.is_ok(), "got {out:?}");
        assert_eq!(out.chapters().unwrap().len(), 3);
    }

    #[test]
    fn preview_custom_regex_empty_pattern_reports_invalid() {
        let cfg = NovelImportConfig::with_custom_regex("");
        match preview_segments(SAMPLE_NOVEL, &cfg) {
            PreviewOutcome::InvalidPattern { message } => {
                assert!(message.contains("为空") || message.contains("请输入"), "got {message}");
            }
            other => panic!("expected InvalidPattern, got {other:?}"),
        }
    }

    #[test]
    fn preview_custom_regex_broken_pattern_reports_compile_error() {
        // 未闭合的字符类 `[abc`
        let cfg = NovelImportConfig::with_custom_regex("[abc");
        match preview_segments(SAMPLE_NOVEL, &cfg) {
            PreviewOutcome::InvalidPattern { message } => {
                assert!(message.contains("正则") && message.contains("编译失败"), "got {message}");
            }
            other => panic!("expected InvalidPattern, got {other:?}"),
        }
    }

    #[test]
    fn preview_ai_agent_regex_reports_needs_agent() {
        let cfg = NovelImportConfig {
            strategy: SplitStrategy::AiAgentRegex {
                hint: "章节以'话'结尾".into(),
            },
            ..Default::default()
        };
        match preview_segments(SAMPLE_NOVEL, &cfg) {
            PreviewOutcome::InvalidPattern { message } => {
                assert!(message.contains("expansion_agent") || message.contains("推断"));
            }
            other => panic!("expected InvalidPattern, got {other:?}"),
        }
    }

    #[test]
    fn preview_local_regex_empty_and_broken() {
        // 空 pattern
        let cfg = NovelImportConfig {
            strategy: SplitStrategy::LocalRegex {
                pattern: String::new(),
            },
            ..Default::default()
        };
        assert!(matches!(
            preview_segments(SAMPLE_NOVEL, &cfg),
            PreviewOutcome::InvalidPattern { .. }
        ));

        // 损坏 pattern
        let cfg = NovelImportConfig {
            strategy: SplitStrategy::LocalRegex {
                pattern: "(unclosed".to_string(),
            },
            ..Default::default()
        };
        match preview_segments(SAMPLE_NOVEL, &cfg) {
            PreviewOutcome::InvalidPattern { message } => {
                assert!(message.contains("无法编译") || message.contains("编译失败"));
            }
            other => panic!("expected InvalidPattern, got {other:?}"),
        }
    }

    #[test]
    fn preview_snippet_is_truncated_to_char_limit() {
        // 造一个正文极长的章节：超过 PREVIEW_SNIPPET_CHARS
        let long_body: String = "床前明月光，疑是地上霜。".repeat(50); // ≈ 600 chars
        let text = format!("第一章 长歌\n{long_body}");
        let cfg = NovelImportConfig::default();
        let out = preview_segments(&text, &cfg);
        let chapters = out.chapters().expect("ok");
        assert_eq!(chapters.len(), 1);
        assert_eq!(
            chapters[0].body_snippet.chars().count(),
            PREVIEW_SNIPPET_CHARS + 1,
            "snippet should be N chars + `…`"
        );
        assert!(chapters[0].body_snippet.ends_with('…'));
        assert!(chapters[0].char_count > PREVIEW_SNIPPET_CHARS);
    }

    #[test]
    fn preview_min_chapter_chars_filters_previews() {
        let cfg = NovelImportConfig {
            strategy: SplitStrategy::Builtin,
            min_chapter_chars: 100, // 大于示例章节的 body 长度
            ..Default::default()
        };
        let out = preview_segments(SAMPLE_NOVEL, &cfg);
        match out {
            PreviewOutcome::Ok { chapters, .. } => assert!(chapters.is_empty()),
            other => panic!("expected Ok(empty), got {other:?}"),
        }
    }

    #[test]
    fn preview_outcome_serde_roundtrip() {
        let out = PreviewOutcome::Ok {
            chapters: vec![ChapterPreview {
                index: 1,
                title: "第1章 序幕".into(),
                char_count: 42,
                body_snippet: "夜色沉沉…".into(),
            }],
            total_chars: 42,
        };
        let json = serde_json::to_string(&out).unwrap();
        let round: PreviewOutcome = serde_json::from_str(&json).unwrap();
        assert_eq!(out, round);
        assert!(json.contains("\"kind\":\"ok\""), "got {json}");

        let err = PreviewOutcome::InvalidPattern {
            message: "regex 编译失败".into(),
        };
        let json = serde_json::to_string(&err).unwrap();
        assert!(json.contains("\"kind\":\"invalid_pattern\""), "got {json}");
    }

    /// UX 关键契约：模拟用户在输入框里一个字符一个字符地敲正则。中间态
    /// 必须报错（`InvalidPattern`），最终态必须成功。
    #[test]
    fn preview_live_typing_transitions_invalid_to_ok() {
        // 目标正则：`(?m)^第[一二三]章`
        // 依次经过若干半成品，最后一步才有效。
        let keystrokes = [
            "(",             // 不合法：未闭合括号
            "(?",            // 不合法
            "(?m",           // 不合法
            "(?m)",          // 合法但空匹配 —— 走 segment fallback
            "(?m)^第",       // 合法但匹配不到
            "(?m)^第[一二三", // 未闭合字符类
            "(?m)^第[一二三]章", // 最终：合法
        ];
        let mut saw_invalid = false;
        let mut final_ok = false;
        for (i, k) in keystrokes.iter().enumerate() {
            let cfg = NovelImportConfig::with_custom_regex(*k);
            let out = preview_segments(SAMPLE_NOVEL, &cfg);
            let is_last = i == keystrokes.len() - 1;
            match &out {
                PreviewOutcome::InvalidPattern { .. } => {
                    saw_invalid = true;
                    assert!(
                        !is_last,
                        "last keystroke must resolve to Ok, got {out:?}"
                    );
                }
                PreviewOutcome::Ok { chapters, .. } => {
                    if is_last {
                        final_ok = true;
                        assert_eq!(chapters.len(), 3);
                    }
                }
            }
        }
        assert!(saw_invalid, "至少有一个中间态应报 InvalidPattern");
        assert!(final_ok, "最终态应成功切出 3 章");
    }

    #[test]
    fn preview_empty_text_returns_ok_with_single_chapter() {
        // 契约：即使文本为空，也返回 Ok（0 或 1 章），不返回 InvalidPattern。
        let cfg = NovelImportConfig::default();
        match preview_segments("", &cfg) {
            PreviewOutcome::Ok {
                chapters,
                total_chars,
            } => {
                // segment_with_regex 空输入返回 1 个空 body 章节
                assert!(chapters.len() <= 1);
                let sum: usize = chapters.iter().map(|c| c.char_count).sum();
                assert_eq!(total_chars, sum);
            }
            other => panic!("expected Ok, got {other:?}"),
        }
    }
}
