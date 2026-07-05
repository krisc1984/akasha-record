//! `import` — 从外部资源导入世界数据（design.md §12.6 / Phase 3）。
//!
//! 子模块：
//! - [`silly_tavern`] — SillyTavern JSON 角色卡 / World Info 导入（Phase 3.1）
//! - [`png_card`]     — SillyTavern PNG 内嵌角色卡（chara tEXt chunk）导入
//!                       （feature = `world-import`）
//! - [`novel`]        — 从小说文本抽取世界观条目（feature = `world-import`）
//!
//! 顶层还暴露两个"跨格式"入口：
//! - [`import_character_card_auto`] —— 按魔术字节自动路由 PNG / JSON
//! - [`extract_embedded_character_book`] —— 把 `chara_card_v2.data.character_book`
//!   拆解为独立 worldbook 条目
//! - [`detect_user_placeholder`] / [`ensure_persona_for_card`] —— Phase 3.2 #10：
//!   角色卡里出现 `{{user}}` 时自动创建玩家 Persona

pub mod silly_tavern;

#[cfg(feature = "world-import")]
pub mod png_card;

#[cfg(feature = "world-import")]
pub mod novel;

pub use silly_tavern::{
    entries_from_worldinfo_value, import_character_card_json, import_worldbook_json, ImportError,
};

use std::fs;
use std::path::Path;

use crate::persistence::{CharacterCardV2, Persona, WorldPaths, Worldbook};

/// PNG 魔术字节。
const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// 按文件魔术字节自动选择 PNG 还是 JSON 角色卡导入。
///
/// - 以 `\x89PNG…` 开头 → 走 [`png_card::import_character_card_png`]（需要 `world-import`
///   feature）
/// - 以 `{` 开头 → 走 [`silly_tavern::import_character_card_json`]
/// - 其他 → 返回 `ImportError::Other`
///
/// 导入成功后**顺带**调用 [`ensure_persona_for_card`]：卡里出现 `{{user}}` 时
/// 会自动创建默认 [`Persona`]，从而完成"拖卡进来 → 立刻能玩"的最短路径。
/// 如果调用方需要拿到 Persona 创建结果，可以在导入后自行再调一次
/// [`ensure_persona_for_card`]（幂等）。
///
/// # 未开启 `world-import` 时
/// 依然可以导入 JSON；遇到 PNG 会返回错误提示编译特性缺失。
pub fn import_character_card_auto(
    src: impl AsRef<Path>,
    dest: &WorldPaths,
) -> Result<CharacterCardV2, ImportError> {
    let src = src.as_ref();
    // 只读前 8 字节做嗅探即可
    let head = read_head(src, 8)?;
    let card = if head.starts_with(&PNG_MAGIC) {
        #[cfg(feature = "world-import")]
        {
            png_card::import_character_card_png(src, dest)?
        }
        #[cfg(not(feature = "world-import"))]
        {
            let _ = dest; // 抑制未使用告警
            return Err(ImportError::Other(
                "检测到 PNG 角色卡，但当前构建未启用 `world-import` feature".into(),
            ));
        }
    } else if head.iter().any(|&b| b == b'{') {
        // JSON 起始一般是 `{`，允许前置 BOM/空白
        import_character_card_json(src, dest)?
    } else {
        return Err(ImportError::Other(format!(
            "无法识别的角色卡文件类型：{}",
            src.display()
        )));
    };

    // 顺带处理 `{{user}}` 玩家 Persona —— 幂等；已存在时不会覆盖。
    let _ = ensure_persona_for_card(&card, dest)?;

    Ok(card)
}

fn read_head(path: &Path, n: usize) -> Result<Vec<u8>, ImportError> {
    let bytes = fs::read(path)?;
    Ok(bytes.into_iter().take(n).collect())
}

/// 将当前世界 `card.json` 内嵌的 `character_book` 拆分为独立的 worldbook 条目。
///
/// 返回被写入的条目数量。若卡上没有 `character_book` 字段，返回 `Ok(0)` 且不做
/// 任何改动 —— 上层 UI 应据此提示"该卡不含内嵌世界书"。
///
/// # 行为
/// - 从 `dest/card.json` 读回卡（导入流程结束后保证已落盘）
/// - `character_book` 的形状与独立 World Info JSON 完全一致，直接复用
///   [`entries_from_worldinfo_value`]
/// - 逐条 `Worldbook::append` —— 与已存在的条目共存（不清空目录）
pub fn extract_embedded_character_book(dest: &WorldPaths) -> Result<usize, ImportError> {
    let card = CharacterCardV2::load(dest).map_err(|e| ImportError::Other(e.to_string()))?;
    let Some(book_value) = card.data.character_book.clone() else {
        return Ok(0);
    };
    let entries = entries_from_worldinfo_value(book_value)?;
    if entries.is_empty() {
        return Ok(0);
    }
    let wb = Worldbook::new(dest);
    for entry in &entries {
        wb.append(entry)
            .map_err(|e| ImportError::Other(e.to_string()))?;
    }
    Ok(entries.len())
}

// ─────────────────────────────────────────────────────────────────────────
// Phase 3.2 #10 — `{{user}}` 占位符检测 + 自动 Persona 创建
// ─────────────────────────────────────────────────────────────────────────

/// 角色卡里可能出现 `{{user}}` 的所有字段扫描一遍。
///
/// SillyTavern 的模板变量语义是"prompt 拼接阶段替换" —— 只要在任意面向 LLM 的
/// 文本里出现，就意味着这个故事**期望有一个玩家 Persona**。我们不做全量的
/// 模板求值，只做"是否存在"检测。
pub fn detect_user_placeholder(card: &CharacterCardV2) -> bool {
    count_user_placeholders(card) > 0
}

/// 统计 `{{user}}` 在角色卡文本字段里出现的总次数（供 UI 展示"这张卡引用了
/// N 处玩家名"）。
pub fn count_user_placeholders(card: &CharacterCardV2) -> usize {
    const NEEDLE: &str = "{{user}}";
    let d = &card.data;
    let mut n = 0usize;

    for field in [
        &d.description,
        &d.personality,
        &d.scenario,
        &d.first_mes,
        &d.mes_example,
        &d.system_prompt,
        &d.post_history_instructions,
        &d.creator_notes,
    ] {
        n += count_needle(field, NEEDLE);
    }
    for g in &d.alternate_greetings {
        n += count_needle(g, NEEDLE);
    }
    // character_book 里的 content / keys / comment 都可能出现
    if let Some(book) = &d.character_book {
        n += count_needle_in_json(book, NEEDLE);
    }
    n
}

fn count_needle(hay: &str, needle: &str) -> usize {
    if needle.is_empty() {
        return 0;
    }
    hay.matches(needle).count()
}

fn count_needle_in_json(value: &serde_json::Value, needle: &str) -> usize {
    match value {
        serde_json::Value::String(s) => count_needle(s, needle),
        serde_json::Value::Array(arr) => arr.iter().map(|v| count_needle_in_json(v, needle)).sum(),
        serde_json::Value::Object(map) => map
            .values()
            .map(|v| count_needle_in_json(v, needle))
            .sum(),
        _ => 0,
    }
}

/// Persona 自动创建的处理结果 —— 便于调用方向 UI 展示状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PersonaAutoResult {
    /// 卡里没有 `{{user}}`，什么都没做。
    NotNeeded,
    /// 已经存在 `persona.json`，尊重用户已有档案不覆盖。
    AlreadyExists,
    /// 新建了默认 Persona（含 `{{user}}` 占位符次数供 UI 提示）。
    Created { occurrences: usize },
}

/// 若卡中出现 `{{user}}` 且当前世界还没有 `persona.json`，则写入一份默认
/// [`Persona`]。**已存在时不会覆盖**。
///
/// 该函数是幂等的，可以在每次导入 / 加载世界后安全地调用。
pub fn ensure_persona_for_card(
    card: &CharacterCardV2,
    dest: &WorldPaths,
) -> Result<PersonaAutoResult, ImportError> {
    let occurrences = count_user_placeholders(card);
    if occurrences == 0 {
        return Ok(PersonaAutoResult::NotNeeded);
    }
    if Persona::exists(dest) {
        return Ok(PersonaAutoResult::AlreadyExists);
    }
    Persona::new_default()
        .save(dest)
        .map_err(|e| ImportError::Other(e.to_string()))?;
    Ok(PersonaAutoResult::Created { occurrences })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn auto_detect_routes_json() {
        let src_dir = tempdir().unwrap();
        let src = src_dir.path().join("card.json");
        let card = CharacterCardV2::empty("Ada");
        fs::write(&src, serde_json::to_vec_pretty(&card).unwrap()).unwrap();

        let dest_dir = tempdir().unwrap();
        let dest = WorldPaths::new(dest_dir.path());
        dest.ensure_dirs().unwrap();

        let out = import_character_card_auto(&src, &dest).unwrap();
        assert_eq!(out.data.name, "Ada");
    }

    #[test]
    fn auto_detect_rejects_unknown_bytes() {
        let src_dir = tempdir().unwrap();
        let src = src_dir.path().join("weird.bin");
        fs::write(&src, b"\x00\x01\x02random").unwrap();

        let dest_dir = tempdir().unwrap();
        let dest = WorldPaths::new(dest_dir.path());
        dest.ensure_dirs().unwrap();

        let e = import_character_card_auto(&src, &dest).unwrap_err();
        assert!(matches!(e, ImportError::Other(_)));
    }

    #[test]
    fn extract_embedded_character_book_writes_entries() {
        let dest_dir = tempdir().unwrap();
        let dest = WorldPaths::new(dest_dir.path());
        dest.ensure_dirs().unwrap();

        let mut card = CharacterCardV2::empty("Ada");
        card.data.character_book = Some(serde_json::json!({
            "entries": {
                "0": { "keys": ["Arcadia"], "content": "浮空之城" },
                "1": { "keys": ["Well"],    "content": "魔力之井" }
            }
        }));
        card.save(&dest).unwrap();

        let n = extract_embedded_character_book(&dest).unwrap();
        assert_eq!(n, 2);
        let listed = crate::persistence::worldbook::Worldbook::new(&dest)
            .list()
            .unwrap();
        assert_eq!(listed.len(), 2);
    }

    #[test]
    fn extract_embedded_returns_zero_when_absent() {
        let dest_dir = tempdir().unwrap();
        let dest = WorldPaths::new(dest_dir.path());
        dest.ensure_dirs().unwrap();

        let card = CharacterCardV2::empty("Ada");
        card.save(&dest).unwrap();

        let n = extract_embedded_character_book(&dest).unwrap();
        assert_eq!(n, 0);
    }

    #[cfg(feature = "world-import")]
    #[test]
    fn auto_detect_routes_png() {
        use base64::{engine::general_purpose::STANDARD, Engine};

        let card = CharacterCardV2::empty("Ada");
        let json = serde_json::to_vec(&card).unwrap();
        let b64 = STANDARD.encode(&json);
        let png = png_card::test_helpers::make_png_with_text("chara", b64.as_bytes());

        let src_dir = tempdir().unwrap();
        let src = src_dir.path().join("card.png");
        fs::write(&src, &png).unwrap();

        let dest_dir = tempdir().unwrap();
        let dest = WorldPaths::new(dest_dir.path());
        dest.ensure_dirs().unwrap();

        let out = import_character_card_auto(&src, &dest).unwrap();
        assert_eq!(out.data.name, "Ada");
        assert!(dest.card().exists());
    }

    // ────────────── Phase 3.2 #10 — {{user}} 检测 + Persona ──────────────

    fn card_with(field_setter: impl FnOnce(&mut CharacterCardV2)) -> CharacterCardV2 {
        let mut card = CharacterCardV2::empty("Ada");
        field_setter(&mut card);
        card
    }

    #[test]
    fn detect_user_placeholder_hits_each_text_field() {
        // 逐个字段设一份含占位符的文本，全部应命中
        for placer in [
            (|c: &mut CharacterCardV2| c.data.description = "Hi {{user}}".into())
                as fn(&mut CharacterCardV2),
            |c: &mut CharacterCardV2| c.data.personality = "cares about {{user}}".into(),
            |c: &mut CharacterCardV2| c.data.scenario = "meets {{user}}".into(),
            |c: &mut CharacterCardV2| c.data.first_mes = "Hello {{user}}!".into(),
            |c: &mut CharacterCardV2| c.data.mes_example = "{{user}}: hi\nAda: hi".into(),
            |c: &mut CharacterCardV2| c.data.system_prompt = "you talk to {{user}}".into(),
            |c: &mut CharacterCardV2| c.data.post_history_instructions = "keep {{user}} safe".into(),
            |c: &mut CharacterCardV2| c.data.creator_notes = "for {{user}}".into(),
        ] {
            let card = card_with(placer);
            assert!(detect_user_placeholder(&card), "field should trigger detection");
            assert_eq!(count_user_placeholders(&card), 1);
        }
    }

    #[test]
    fn detect_user_placeholder_scans_alternate_greetings() {
        let card = card_with(|c| {
            c.data.alternate_greetings = vec![
                "Hi there".into(),
                "Hey {{user}}, again?".into(),
                "{{user}} — welcome back".into(),
            ];
        });
        assert!(detect_user_placeholder(&card));
        assert_eq!(count_user_placeholders(&card), 2);
    }

    #[test]
    fn detect_user_placeholder_scans_character_book() {
        let card = card_with(|c| {
            c.data.character_book = Some(serde_json::json!({
                "entries": {
                    "0": { "keys": ["greeting"], "content": "Ada waves at {{user}}" }
                }
            }));
        });
        assert!(detect_user_placeholder(&card));
        assert_eq!(count_user_placeholders(&card), 1);
    }

    #[test]
    fn no_placeholder_no_detection() {
        let card = card_with(|c| {
            c.data.description = "just describing Ada".into();
            c.data.first_mes = "Hello traveler.".into();
        });
        assert!(!detect_user_placeholder(&card));
        assert_eq!(count_user_placeholders(&card), 0);
    }

    #[test]
    fn ensure_persona_creates_when_placeholder_present() {
        let dest_dir = tempdir().unwrap();
        let dest = WorldPaths::new(dest_dir.path());
        dest.ensure_dirs().unwrap();

        let card = card_with(|c| c.data.first_mes = "Hi {{user}}, again {{user}}?".into());

        let result = ensure_persona_for_card(&card, &dest).unwrap();
        assert_eq!(result, PersonaAutoResult::Created { occurrences: 2 });
        assert!(dest.persona().exists());

        // 内容合理
        let persona = Persona::load(&dest).unwrap();
        assert_eq!(persona.name, "You");
        assert!(persona.description.is_empty());
    }

    #[test]
    fn ensure_persona_does_not_overwrite_existing() {
        let dest_dir = tempdir().unwrap();
        let dest = WorldPaths::new(dest_dir.path());
        dest.ensure_dirs().unwrap();

        // 用户已有一份自定义 persona
        let mut mine = Persona::with_name("旅人");
        mine.description = "初出茅庐的剑客".into();
        mine.save(&dest).unwrap();

        let card = card_with(|c| c.data.scenario = "meets {{user}}".into());
        let result = ensure_persona_for_card(&card, &dest).unwrap();
        assert_eq!(result, PersonaAutoResult::AlreadyExists);

        let after = Persona::load(&dest).unwrap();
        assert_eq!(after.name, "旅人");
        assert_eq!(after.description, "初出茅庐的剑客");
    }

    #[test]
    fn ensure_persona_skips_when_placeholder_absent() {
        let dest_dir = tempdir().unwrap();
        let dest = WorldPaths::new(dest_dir.path());
        dest.ensure_dirs().unwrap();

        let card = card_with(|c| c.data.description = "no placeholder here".into());
        let result = ensure_persona_for_card(&card, &dest).unwrap();
        assert_eq!(result, PersonaAutoResult::NotNeeded);
        assert!(!dest.persona().exists());
    }

    #[test]
    fn ensure_persona_is_idempotent() {
        let dest_dir = tempdir().unwrap();
        let dest = WorldPaths::new(dest_dir.path());
        dest.ensure_dirs().unwrap();

        let card = card_with(|c| c.data.first_mes = "Hi {{user}}".into());

        let r1 = ensure_persona_for_card(&card, &dest).unwrap();
        let r2 = ensure_persona_for_card(&card, &dest).unwrap();
        let r3 = ensure_persona_for_card(&card, &dest).unwrap();
        assert!(matches!(r1, PersonaAutoResult::Created { .. }));
        assert_eq!(r2, PersonaAutoResult::AlreadyExists);
        assert_eq!(r3, PersonaAutoResult::AlreadyExists);
    }

    #[test]
    fn auto_import_provisions_persona_for_placeholder_card() {
        // 端到端：导入 JSON 卡（含 {{user}}）→ persona.json 自动出现
        let src_dir = tempdir().unwrap();
        let src = src_dir.path().join("card.json");

        let mut card = CharacterCardV2::empty("Ada");
        card.data.first_mes = "Hello {{user}}!".into();
        fs::write(&src, serde_json::to_vec_pretty(&card).unwrap()).unwrap();

        let dest_dir = tempdir().unwrap();
        let dest = WorldPaths::new(dest_dir.path());
        dest.ensure_dirs().unwrap();

        let out = import_character_card_auto(&src, &dest).unwrap();
        assert_eq!(out.data.name, "Ada");
        assert!(dest.persona().exists(), "persona.json should be auto-created");
    }

    #[test]
    fn auto_import_does_not_create_persona_for_plain_card() {
        let src_dir = tempdir().unwrap();
        let src = src_dir.path().join("card.json");
        let card = CharacterCardV2::empty("Plain");
        fs::write(&src, serde_json::to_vec_pretty(&card).unwrap()).unwrap();

        let dest_dir = tempdir().unwrap();
        let dest = WorldPaths::new(dest_dir.path());
        dest.ensure_dirs().unwrap();

        import_character_card_auto(&src, &dest).unwrap();
        assert!(!dest.persona().exists());
    }
}
