//! NarrativeStyle —— Phase 4.3 #16。
//!
//! 表达一个世界"当前的叙事风格"。落地为 `<world>/style/current.md` —— 一份
//! 人类可读的 markdown，reply_agent 每次调用会读取并注入。
//! 头部可选 YAML front-matter 提供机器友好字段（tone/pov/pacing/voice）。
//! 主体是自由描述（"你写作时应保持冷冽克制的日式笔调……"）。

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::persistence::layout::WorldPaths;

/// 视角。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum NarrativePov {
    /// 第一人称（"我"）。
    FirstPerson,
    /// 第三人称有限视角（贴着焦点角色）。
    #[default]
    ThirdPersonLimited,
    /// 戏剧化全知视角（拉远镜头）。
    DramaticScene,
}

impl NarrativePov {
    pub fn label(&self) -> &'static str {
        match self {
            Self::FirstPerson => "first_person",
            Self::ThirdPersonLimited => "third_person_limited",
            Self::DramaticScene => "dramatic_scene",
        }
    }
}

/// 节奏。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum NarrativePacing {
    /// 慢：着重氛围与心理。
    Slow,
    /// 中：兼顾情节与描写。
    #[default]
    Medium,
    /// 快：情节推进为主。
    Fast,
}

impl NarrativePacing {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Slow => "slow",
            Self::Medium => "medium",
            Self::Fast => "fast",
        }
    }
}

/// 前置的 YAML front-matter。存的字段都是可选默认。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct StyleFrontMatter {
    /// 叙事视角。
    #[serde(default)]
    pub pov: NarrativePov,
    /// 节奏。
    #[serde(default)]
    pub pacing: NarrativePacing,
    /// 主基调（"冷冽"/"温暖"/"讽刺" 等自由文本）。
    #[serde(default)]
    pub tone: String,
    /// 叙述声音（"第三人称贴着少年"/"史官式记录" 等）。
    #[serde(default)]
    pub voice: String,
    /// 可选禁忌（"避免直白色情"、"不要写现代科技名词"）。
    #[serde(default)]
    pub taboos: Vec<String>,
}

/// 叙事风格。
///
/// - `front_matter` 是可选的机器友好字段；
/// - `body` 是自由描述 markdown。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NarrativeStyle {
    pub front_matter: StyleFrontMatter,
    pub body: String,
}

impl NarrativeStyle {
    pub fn new(front_matter: StyleFrontMatter, body: impl Into<String>) -> Self {
        Self {
            front_matter,
            body: body.into(),
        }
    }

    /// 默认风格 —— 常用于 world_root 首次创建时。
    pub fn default_zh() -> Self {
        Self {
            front_matter: StyleFrontMatter {
                pov: NarrativePov::ThirdPersonLimited,
                pacing: NarrativePacing::Medium,
                tone: "冷静克制、有节奏感".into(),
                voice: "第三人称贴着焦点角色".into(),
                taboos: vec![
                    "避免露骨色情".into(),
                    "不要出现现代科技词".into(),
                ],
            },
            body: r#"# 叙事风格

你是一位擅长东方古典风格的叙事者。请以第三人称贴近焦点角色的视角进行描写，
节奏保持中等，重心放在人物动作、对白与短促的环境线索上。避免大段的内心
独白与"上帝视角"的解释。段落长度以 3–6 句为宜。

## 关键要求
- 每次叙事聚焦 1–2 个焦点事件，不铺陈所有信息。
- 环境描写为动作服务，不要为写而写。
- 台词占比控制在 30% 上下，保留人物差异。
"#
            .into(),
        }
    }

    /// 序列化到 markdown 字符串（含 YAML front-matter）。
    pub fn to_markdown(&self) -> String {
        let fm = serde_yaml::to_string(&self.front_matter)
            .unwrap_or_else(|_| String::from("{}"));
        let mut out = String::with_capacity(fm.len() + self.body.len() + 16);
        out.push_str("---\n");
        out.push_str(fm.trim_end());
        out.push_str("\n---\n\n");
        out.push_str(&self.body);
        if !self.body.ends_with('\n') {
            out.push('\n');
        }
        out
    }

    /// 从 markdown 字符串解析：允许缺 front-matter（此时全走默认）。
    pub fn from_markdown(raw: &str) -> Self {
        let trimmed = raw.trim_start_matches('\u{feff}');
        // 检测 --- 分隔的 front-matter
        if let Some(rest) = trimmed.strip_prefix("---") {
            let rest = rest.trim_start_matches(['\r', '\n']);
            if let Some(end) = find_frontmatter_end(rest) {
                let fm_text = &rest[..end];
                let after = &rest[end..];
                // after 以 --- 开头
                let body = after
                    .trim_start_matches("---")
                    .trim_start_matches(['\r', '\n']);
                let front = serde_yaml::from_str::<StyleFrontMatter>(fm_text)
                    .unwrap_or_default();
                return Self {
                    front_matter: front,
                    body: body.to_string(),
                };
            }
        }
        Self {
            front_matter: StyleFrontMatter::default(),
            body: trimmed.to_string(),
        }
    }

    /// 写到 `<world>/style/current.md`。会 `ensure_dirs` 保证父目录。
    pub fn save(&self, paths: &WorldPaths) -> io::Result<()> {
        paths.ensure_dirs()?;
        write_atomic(&paths.style_current(), self.to_markdown().as_bytes())
    }

    /// 从 `<world>/style/current.md` 读取；文件缺失返回 `Ok(None)`。
    pub fn load(paths: &WorldPaths) -> io::Result<Option<Self>> {
        let path = paths.style_current();
        if !path.exists() {
            return Ok(None);
        }
        let raw = fs::read_to_string(path)?;
        Ok(Some(Self::from_markdown(&raw)))
    }

    /// 组装一段可以直接扔进 prompt 的"风格提示片段"。
    /// 保持简短：前置若干关键字，然后 body 全文。
    pub fn to_prompt_fragment(&self) -> String {
        let fm = &self.front_matter;
        let mut out = String::new();
        out.push_str("<NarrativeStyle>\n");
        out.push_str(&format!("- pov: {}\n", fm.pov.label()));
        out.push_str(&format!("- pacing: {}\n", fm.pacing.label()));
        if !fm.tone.is_empty() {
            out.push_str(&format!("- tone: {}\n", fm.tone));
        }
        if !fm.voice.is_empty() {
            out.push_str(&format!("- voice: {}\n", fm.voice));
        }
        if !fm.taboos.is_empty() {
            out.push_str("- taboos:\n");
            for t in &fm.taboos {
                out.push_str(&format!("  * {t}\n"));
            }
        }
        out.push_str("</NarrativeStyle>\n\n");
        out.push_str(&self.body);
        if !self.body.ends_with('\n') {
            out.push('\n');
        }
        out
    }
}

/// 找到 YAML front-matter 结尾（第一次出现 `\n---` 的位置，返回相对偏移）。
fn find_frontmatter_end(s: &str) -> Option<usize> {
    // 期望 `key: value\n...\n---`
    // 我们扫描每行；首个以 "---" 独立开头的行认为是结束标记
    let mut cursor = 0usize;
    for line in s.split_inclusive('\n') {
        let stripped = line.trim_end_matches(['\r', '\n']);
        if stripped == "---" {
            return Some(cursor);
        }
        cursor += line.len();
    }
    None
}

/// 原子写：先写 `.tmp` 再 rename。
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

    #[test]
    fn default_zh_is_third_person_limited() {
        let s = NarrativeStyle::default_zh();
        assert_eq!(s.front_matter.pov, NarrativePov::ThirdPersonLimited);
        assert!(!s.body.is_empty());
    }

    #[test]
    fn markdown_roundtrip_preserves_fields() {
        let mut s = NarrativeStyle::default_zh();
        s.front_matter.tone = "苍凉悲壮".into();
        s.front_matter.taboos = vec!["禁提元朝".into()];
        s.body = "一些自由描述\n第二行\n".into();
        let md = s.to_markdown();
        let back = NarrativeStyle::from_markdown(&md);
        assert_eq!(back.front_matter.tone, "苍凉悲壮");
        assert_eq!(back.front_matter.taboos, vec!["禁提元朝".to_string()]);
        assert!(back.body.starts_with("一些自由描述"));
    }

    #[test]
    fn from_markdown_without_frontmatter_uses_defaults() {
        let s = NarrativeStyle::from_markdown("just a body\nsecond\n");
        assert_eq!(s.front_matter, StyleFrontMatter::default());
        assert_eq!(s.body, "just a body\nsecond\n");
    }

    #[test]
    fn save_and_load_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = WorldPaths::new(tmp.path());
        paths.ensure_dirs().unwrap();
        let s = NarrativeStyle::default_zh();
        s.save(&paths).unwrap();
        assert!(paths.style_current().exists());
        let back = NarrativeStyle::load(&paths).unwrap().unwrap();
        assert_eq!(back.front_matter, s.front_matter);
        // body 会被 markdown roundtrip；末尾换行差异不影响
        assert!(back.body.contains("叙事风格"));
    }

    #[test]
    fn load_missing_file_returns_none() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = WorldPaths::new(tmp.path());
        assert!(NarrativeStyle::load(&paths).unwrap().is_none());
    }

    #[test]
    fn prompt_fragment_includes_pov_and_taboos() {
        let s = NarrativeStyle::default_zh();
        let frag = s.to_prompt_fragment();
        assert!(frag.contains("<NarrativeStyle>"));
        assert!(frag.contains("pov: third_person_limited"));
        assert!(frag.contains("taboos:"));
        assert!(frag.contains("避免露骨色情"));
    }

    #[test]
    fn from_markdown_tolerates_bom_and_bad_frontmatter() {
        let raw = "\u{feff}---\nbad_yaml: [oops\n---\nbody\n";
        let s = NarrativeStyle::from_markdown(raw);
        // 解析失败 → 走默认 front-matter；body 应可拿到
        assert_eq!(s.front_matter, StyleFrontMatter::default());
        assert!(s.body.contains("body"));
    }
}
