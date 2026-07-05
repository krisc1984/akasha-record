//! Phase 3.4 #22 — expansion_agent 的 prompt 与 AGENTS.md 附录。
//!
//! # 设计要点
//!
//! - expansion_agent 与 reply_agent / editor_agent 是**同一后端**下的一个
//!   独立"角色"。它不写 `response.txt`，也不改 `worldbook/`。它**只**在
//!   `inbox/pending_lore.jsonl` 追加行。
//! - Prompt 是**自包含**的 —— Agent 不需要读世界目录里的其它文件即可完成
//!   任务（尽管它读也没问题）。这样在无文件系统的测试后端里也能工作。
//! - Prompt 里嵌入两个 XML 块以便解析器可靠地提取：
//!   `<WorldFramework>{...}</WorldFramework>` 和 `<ExpansionRequest>{...}</ExpansionRequest>`。
//!
//! # 输出契约（写给 Agent 看的）
//!
//! ```jsonl
//! {"request_id":"exp-...","subject":"李十三","lore_type":"character",
//!  "entry":{"keys":["李十三"],"content":"...","comment":"...","order":100},
//!  "agent_note":"生成于第 2 段落"}
//! ```
//!
//! 其中 `entry` 遵循 SillyTavern World Info 字段命名（我们的 `WorldbookEntry`
//! 已经与之兼容）。

use crate::persistence::WorldMeta;

use super::types::{ExpansionDepth, ExpansionRequest, WorldFramework};

/// 用作 `WorldMeta.agents_profile` 的键，触发[`render_expansion_agents_md`]
/// 追加专用附录。
pub const EXPANSION_PROFILE_KEY: &str = "expansion";

/// 渲染 expansion_agent 的**单次调用 prompt**。
///
/// 输入是完整的 [`ExpansionRequest`]（含 [`WorldFramework`] 与 hint），
/// 输出是可以直接塞进 `AgentInvocation.prompt` 的字符串。
pub fn render_expansion_prompt(req: &ExpansionRequest) -> String {
    let framework_json =
        serde_json::to_string_pretty(&req.framework).unwrap_or_else(|_| "{}".into());
    let request_json = serde_json::to_string_pretty(req).unwrap_or_else(|_| "{}".into());
    let (lo, hi) = req.depth.target_chars();
    let depth_desc = match req.depth {
        ExpansionDepth::Brief => "brief（简版，约 200 字，只包含核心特征与一句话钩子）",
        ExpansionDepth::Detailed => {
            "detailed（详版，约 800 字，包含背景、关系网、场景钩子、可能的冲突）"
        }
    };

    let existing = if req.framework.existing_keys.is_empty() {
        "（暂无既有条目）".to_string()
    } else {
        req.framework
            .existing_keys
            .iter()
            .take(30) // 别塞太多，保持 prompt 精简
            .map(|k| format!("- {k}"))
            .collect::<Vec<_>>()
            .join("\n")
    };

    let hint_block = match req.hint.as_deref() {
        Some(h) if !h.trim().is_empty() => format!(
            "\n## 参考素材（可选）\n\n以下段落来自源文本，仅作背景参考，不必逐句引用：\n\n```\n{}\n```\n",
            h.trim()
        ),
        _ => String::new(),
    };

    format!(
        r#"# 任务：为世界《{world_name}》扩充一条 **{lore_zh}** 词条

你现在扮演 `expansion_agent`。你的**唯一**产出是向
`inbox/pending_lore.jsonl` 追加**一行** JSON。请勿写 `response.txt`，
勿修改 `worldbook/`。

## 目标主体

- 名称：`{subject}`
- 类别：`{lore_type}`（{lore_zh}）
- 生成深度：{depth_desc}
- 字数目标：{lo}–{hi} 字

## 世界大框架（保持一致性）

<WorldFramework>
{framework_json}
</WorldFramework>

已有条目（勿重复命名、并在必要时呼应）：

{existing}
{hint_block}
## 完整请求原文（供你回填 `request_id`）

<ExpansionRequest>
{request_json}
</ExpansionRequest>

## 你要输出的 JSON 行

**严格**遵循以下结构，作为**单行**追加到 `inbox/pending_lore.jsonl`
（不要用 pretty-print，不要输出多行）：

```json
{{"request_id":"{req_id}","subject":"{subject}","lore_type":"{lore_type}","entry":{{"keys":["{subject}"],"content":"<在此填写正文>","comment":"<一句话摘要>","order":100}},"agent_note":"<任何附注，可留空>"}}
```

规则：
1. `keys[0]` 必须与 `subject` 一致；可追加别名。
2. `content` 必须与世界基调（`{tone}`）吻合，避免与已有条目冲突。
3. 若你判断该主体不适合扩充（例如它其实是常用词，非专有名词），
   仍然输出一行，但把 `entry.disable=true`，并在 `agent_note` 里说明原因。
4. 输出**只**能是那一行 JSON —— 不要加 Markdown 代码块围栏，不要加解释文字。
"#,
        world_name = if req.framework.name.is_empty() {
            "(未命名)"
        } else {
            req.framework.name.as_str()
        },
        lore_zh = req.lore_type.display_zh(),
        subject = req.subject,
        lore_type = req.lore_type.as_snake(),
        depth_desc = depth_desc,
        lo = lo,
        hi = hi,
        framework_json = framework_json,
        existing = existing,
        hint_block = hint_block,
        request_json = request_json,
        req_id = req.id,
        tone = if req.framework.tone.is_empty() {
            "未指定"
        } else {
            req.framework.tone.as_str()
        },
    )
}

/// 渲染世界目录内的 `AGENTS.md` **expansion 附录段**。
///
/// 与 [`crate::agents_md::render`] 是并列关系 —— 上层可以选择在世界初始化
/// 时把两段拼在一起，也可以在 `agents_profile = "expansion"` 时用这一段完全
/// 替换默认段。这里返回独立字符串，让调用点自己决定拼接策略。
pub fn render_expansion_agents_md(meta: &WorldMeta, framework: &WorldFramework) -> String {
    let genre = if framework.genre.is_empty() {
        meta.agents_profile.as_str()
    } else {
        framework.genre.as_str()
    };
    let tone = if framework.tone.is_empty() {
        "未指定"
    } else {
        framework.tone.as_str()
    };
    let summary = if framework.setting_summary.is_empty() {
        meta.description.as_str()
    } else {
        framework.setting_summary.as_str()
    };

    format!(
        r#"# expansion_agent 附录

你是 `{name}` 世界的**世界观扩充员**。除本节所述外，其它约定继承主
`AGENTS.md`。

## 世界速览

- 类型：`{genre}`
- 基调：`{tone}`
- 概要：{summary}

## 允许写入

- `inbox/pending_lore.jsonl`（append-only）

## 禁止写入

- `world.json` / `card.json` / `worldbook/*.json` / `chat_log.json` /
  `inbox/response.txt` / `memory/*`

## 每次调用的输入

调用者会用 `<ExpansionRequest>...</ExpansionRequest>` 与
`<WorldFramework>...</WorldFramework>` 两个 XML 块给你上下文。你**只**需
要输出一行 JSON，见 §"你要输出的 JSON 行"。

## 一致性要求

1. 保持与既有条目命名、语气一致；发现冲突时优先呼应而非覆盖。
2. 不要引入超出 `genre` 的元素（例如 wuxia 世界不要出现 laser gun）。
3. 若被要求扩充某个已有 key，请合并新增信息，不要重复既有段落。
"#,
        name = meta.name,
        genre = genre,
        tone = tone,
        summary = if summary.is_empty() {
            "(未填写)"
        } else {
            summary
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expansion::types::LoreType;

    fn sample_req() -> ExpansionRequest {
        let mut fw = WorldFramework::default();
        fw.name = "阿卡迪亚".into();
        fw.genre = "wuxia".into();
        fw.tone = "克制".into();
        fw.setting_summary = "武林中的边陲小镇".into();
        fw.existing_keys = vec!["长安城".into(), "月神教".into()];
        ExpansionRequest::new(LoreType::Character, "李十三")
            .with_id("exp-fixed-1")
            .with_framework(fw)
            .with_depth(ExpansionDepth::Detailed)
            .with_hint("那天他背着酒葫芦走进酒馆。")
    }

    #[test]
    fn prompt_contains_subject_and_type() {
        let p = render_expansion_prompt(&sample_req());
        assert!(p.contains("李十三"));
        assert!(p.contains("character"));
        assert!(p.contains("角色"));
        assert!(p.contains("阿卡迪亚"));
    }

    #[test]
    fn prompt_contains_xml_blocks_for_parsing() {
        let p = render_expansion_prompt(&sample_req());
        assert!(p.contains("<WorldFramework>"));
        assert!(p.contains("</WorldFramework>"));
        assert!(p.contains("<ExpansionRequest>"));
        assert!(p.contains("</ExpansionRequest>"));
        // request 里的 id 必须在 prompt 里被回显出来
        assert!(p.contains("exp-fixed-1"));
    }

    #[test]
    fn prompt_embeds_hint_when_present() {
        let p = render_expansion_prompt(&sample_req());
        assert!(p.contains("那天他背着酒葫芦"));

        // 没 hint 时不应出现"参考素材"标题
        let mut req = sample_req();
        req.hint = None;
        let p2 = render_expansion_prompt(&req);
        assert!(!p2.contains("参考素材"));
    }

    #[test]
    fn prompt_lists_existing_keys() {
        let p = render_expansion_prompt(&sample_req());
        assert!(p.contains("长安城"));
        assert!(p.contains("月神教"));
    }

    #[test]
    fn prompt_target_chars_reflect_depth() {
        let brief = ExpansionRequest::new(LoreType::Item, "银钥匙")
            .with_id("x")
            .with_depth(ExpansionDepth::Brief);
        let p = render_expansion_prompt(&brief);
        let (lo, hi) = ExpansionDepth::Brief.target_chars();
        assert!(p.contains(&lo.to_string()));
        assert!(p.contains(&hi.to_string()));
    }

    #[test]
    fn prompt_forbids_pretty_output() {
        // 关键契约：Agent 必须**单行**输出。稳定地把这段规则挂在 prompt 里
        // 有助于我们在 backend fixture 里也能反向核对。
        let p = render_expansion_prompt(&sample_req());
        assert!(p.contains("单行") || p.contains("不要用 pretty-print"));
    }

    #[test]
    fn agents_md_appendix_covers_permissions() {
        let mut meta = WorldMeta::new("w-1", "阿卡迪亚");
        meta.description = "武林小镇".into();
        let fw = WorldFramework {
            name: "阿卡迪亚".into(),
            genre: "wuxia".into(),
            tone: "克制".into(),
            ..Default::default()
        };
        let md = render_expansion_agents_md(&meta, &fw);
        assert!(md.contains("expansion_agent"));
        assert!(md.contains("inbox/pending_lore.jsonl"));
        assert!(md.contains("禁止写入"));
        assert!(md.contains("wuxia"));
    }

    #[test]
    fn agents_md_falls_back_to_meta_when_framework_empty() {
        let mut meta = WorldMeta::new("w-1", "赛博阿卡迪亚");
        meta.description = "浮空都市".into();
        meta.agents_profile = "cyberpunk".into();
        let md = render_expansion_agents_md(&meta, &WorldFramework::default());
        // 类型退化到 meta.agents_profile
        assert!(md.contains("cyberpunk"));
        // 概要退化到 meta.description
        assert!(md.contains("浮空都市"));
    }
}
