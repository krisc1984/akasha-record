//! `agents_md` — 生成 `AGENTS.md` 的模板（design.md §11.5）。
//!
//! `AGENTS.md` 是 Coding Agent 的操作契约：它规定 Agent 可以读写哪些文件、
//! 输出格式（含 `<UpdateVariable>` 块）以及叙事风格。文件按世界模板变体
//! 生成，玩家可手动编辑。

use crate::persistence::{WorldMeta, WorldPaths};

/// AGENTS.md 模板变体。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentsProfile {
    Default,
    DarkFantasy,
    SliceOfLife,
}

impl AgentsProfile {
    pub fn from_key(key: &str) -> Self {
        match key {
            "dark-fantasy" => Self::DarkFantasy,
            "slice-of-life" => Self::SliceOfLife,
            _ => Self::Default,
        }
    }

    fn style_hint(self) -> &'static str {
        match self {
            Self::Default => "文风保持温和克制、以角色驱动叙事为主。",
            Self::DarkFantasy => "文风偏黑暗、克苏鲁式的隐喻与压抑感；避免过度渲染血腥。",
            Self::SliceOfLife => "文风柔和、生活化；重视细节与情感变化。",
        }
    }
}

/// 生成 `AGENTS.md` 文本。
pub fn render(meta: &WorldMeta) -> String {
    let profile = AgentsProfile::from_key(&meta.agents_profile);
    format!(
        r#"---
world_id: {id}
world_name: {name}
version: {version}
profile: {profile}
sillytavern_compat: {compat}
---

# {name} — Coding Agent 操作契约

> 此文件由阿卡夏记录引擎生成，也是 Coding Agent 每次会话读取的第一份指令。

## 1. 世界背景

{description}

## 2. 可读文件（相对世界目录）

- `world.json`         — 世界元数据（不要修改）
- `card.json`          — 主角角色卡（SillyTavern chara_card_v2）
- `worldbook/*.json`   — 世界书条目
- `chat_log.json`      — 对话/事件历史
- `memory/*.md`        — 长期记忆文件
- `memory/.worldbook_index.json` — 世界书关键词索引

## 3. 可写文件

reply_agent 只应写：
- `inbox/response.txt`  — 你对玩家最新输入的回复正文（覆盖式）

editor_agent 只应写：
- `inbox/pending_lore.jsonl`  — 每行一条待摄取的世界书 JSON

**禁止**直接修改 `world.json`、`card.json`、`worldbook/*.json`、`chat_log.json`。

## 4. 输出格式

所有回复以叙事文本开头。如需更新变量，追加 XML 块：

```xml
<UpdateVariable>
<JSONPatch>
[
  {{ "op": "replace", "path": "/npc/alice/mood", "value": "cautious" }},
  {{ "op": "delta",   "path": "/player/hp", "value": -3 }},
  {{ "op": "insert",  "path": "/inventory", "index": 0, "value": "银钥匙" }}
]
</JSONPatch>
</UpdateVariable>
```

支持的 op：`add` / `remove` / `replace` / `move` / `copy` / `test` /
`delta`（数值增量）/ `insert`（数组任意位置插入）。

## 5. 叙事守则

- {style}
- 优先推进玩家已表达的意图，而不是替玩家做决定。
- 若信息不足，向玩家提问一个具体、可回答的问题，而不是编造事实。
- 每个 NPC 的对白要与其在 `worldbook/` 中的设定保持一致。

## 6. 长度与节奏

- 单次回复 200–500 字为宜；玩家明确要求"短一点/长一点"时遵循。
- 若一段中出现 3 次以上主语切换，请拆行以提高可读性。
"#,
        id = meta.id,
        name = meta.name,
        version = meta.version,
        profile = meta.agents_profile,
        compat = meta.sillytavern_compat,
        description = if meta.description.is_empty() {
            "(尚未填写世界背景)".to_string()
        } else {
            meta.description.clone()
        },
        style = profile.style_hint(),
    )
}

/// 生成并写入 `<world>/AGENTS.md`（幂等）。
pub fn write(paths: &WorldPaths, meta: &WorldMeta) -> std::io::Result<()> {
    paths.ensure_dirs()?;
    let content = render(meta);
    std::fs::write(paths.agents_md(), content)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contains_key_sections() {
        let meta = WorldMeta::new("w-1", "赛博阿卡迪亚");
        let md = render(&meta);
        assert!(md.contains("world_id: w-1"));
        assert!(md.contains("Coding Agent 操作契约"));
        assert!(md.contains("<UpdateVariable>"));
        assert!(md.contains("inbox/response.txt"));
        assert!(md.contains("inbox/pending_lore.jsonl"));
    }

    #[test]
    fn dark_fantasy_style_hint() {
        let mut meta = WorldMeta::new("w", "黑暗世界");
        meta.agents_profile = "dark-fantasy".into();
        let md = render(&meta);
        assert!(md.contains("克苏鲁"));
    }
}
