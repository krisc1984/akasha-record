//! SillyTavern PNG 内嵌角色卡导入（design.md §12.6 / Phase 3.2）。
//!
//! SillyTavern 会把 `chara_card_v2` JSON 用 base64 编码写进 PNG 的
//! **`tEXt`** chunk，关键字固定为 `"chara"`。本模块实现最小的 PNG chunk 遍历
//! 器 —— 手写而非依赖 `png` crate 内部结构，便于兼容第三方产出。
//!
//! # 局限
//! 目前只支持 `tEXt`（未压缩）关键字为 `chara`。`zTXt` / `iTXt`（压缩形式）
//! 遇到时会返回 `NotSupported` 提示 —— SillyTavern V2 官方导出用 `tEXt`，
//! 生产场景够用；后续如需支持可挂接 `flate2`。
//!
//! # 参考
//! - PNG 规范（RFC 2083）第 11 章"Text information"。
//! - <https://github.com/malfoyslastname/character-card-spec-v2>

use std::fs;
use std::path::Path;

use base64::{engine::general_purpose::STANDARD, Engine};

use super::silly_tavern::ImportError;
use crate::persistence::{CharacterCardV2, WorldPaths};

const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
const CHARA_KEYWORD: &str = "chara";

/// 从 PNG 文件中提取原始 JSON 字节（未解析）。
pub fn extract_chara_json_bytes(png_path: impl AsRef<Path>) -> Result<Vec<u8>, ImportError> {
    let bytes = fs::read(png_path.as_ref())?;
    extract_chara_json_bytes_from_slice(&bytes)
}

/// 从内存中的 PNG 数据提取 chara JSON。
pub fn extract_chara_json_bytes_from_slice(bytes: &[u8]) -> Result<Vec<u8>, ImportError> {
    if bytes.len() < 8 || bytes[..8] != PNG_SIGNATURE {
        return Err(ImportError::Other("不是 PNG 文件（signature mismatch）".into()));
    }
    let mut cursor = 8;
    let mut saw_compressed_chara = false;
    while cursor + 8 <= bytes.len() {
        // chunk = 4B length | 4B type | data | 4B crc
        let length = u32::from_be_bytes([
            bytes[cursor],
            bytes[cursor + 1],
            bytes[cursor + 2],
            bytes[cursor + 3],
        ]) as usize;
        let ctype = &bytes[cursor + 4..cursor + 8];
        let data_start = cursor + 8;
        let data_end = data_start + length;
        if data_end + 4 > bytes.len() {
            return Err(ImportError::Other("PNG chunk 越界".into()));
        }
        let data = &bytes[data_start..data_end];

        match ctype {
            b"tEXt" => {
                if let Some(payload) = parse_text_chunk(data, CHARA_KEYWORD) {
                    return decode_base64(payload);
                }
            }
            b"zTXt" | b"iTXt" => {
                // 只需要知道 keyword 匹配即可，不解压。
                if starts_with_keyword(data, CHARA_KEYWORD) {
                    saw_compressed_chara = true;
                }
            }
            b"IEND" => break,
            _ => {}
        }

        cursor = data_end + 4; // skip crc
    }

    if saw_compressed_chara {
        Err(ImportError::Other(
            "chara chunk 使用了 zTXt/iTXt 压缩，本版本尚未支持".into(),
        ))
    } else {
        Err(ImportError::Other(
            "PNG 中未找到 chara tEXt chunk".into(),
        ))
    }
}

fn parse_text_chunk<'a>(data: &'a [u8], want_key: &str) -> Option<&'a [u8]> {
    let nul = data.iter().position(|&b| b == 0)?;
    let key = std::str::from_utf8(&data[..nul]).ok()?;
    if key != want_key {
        return None;
    }
    Some(&data[nul + 1..])
}

fn starts_with_keyword(data: &[u8], want_key: &str) -> bool {
    let Some(nul) = data.iter().position(|&b| b == 0) else {
        return false;
    };
    std::str::from_utf8(&data[..nul])
        .map(|k| k == want_key)
        .unwrap_or(false)
}

fn decode_base64(input: &[u8]) -> Result<Vec<u8>, ImportError> {
    // SillyTavern 的 base64 里可能有换行；`STANDARD` 引擎会自动忽略空白。
    STANDARD
        .decode(input)
        .map_err(|e| ImportError::Other(format!("base64 decode failed: {e}")))
}

/// 从 PNG 文件解析出 [`CharacterCardV2`]。
pub fn parse_png_card(png_path: impl AsRef<Path>) -> Result<CharacterCardV2, ImportError> {
    let raw = extract_chara_json_bytes(png_path)?;
    let card: CharacterCardV2 = serde_json::from_slice(&raw)?;
    if !card.is_spec_valid() {
        return Err(ImportError::WrongSpec(card.spec.clone()));
    }
    Ok(card)
}

/// 将 PNG 内嵌卡导入到目标世界目录的 `card.json`。
pub fn import_character_card_png(
    src: impl AsRef<Path>,
    dest: &WorldPaths,
) -> Result<CharacterCardV2, ImportError> {
    let card = parse_png_card(src)?;
    card.save(dest)
        .map_err(|e| ImportError::Other(e.to_string()))?;
    Ok(card)
}

// ─────────────────────────────────────────────────────────────────────────
// 测试辅助：构造一个"最小 PNG"，signature + IHDR + tEXt(chara,...) + IEND。
// ─────────────────────────────────────────────────────────────────────────
#[cfg(test)]
pub(crate) mod test_helpers {
    use super::PNG_SIGNATURE;

    fn crc32(data: &[u8]) -> u32 {
        // 表驱动 CRC-32，多项式 0xedb88320。避免引入额外依赖。
        let mut table = [0u32; 256];
        for (i, entry) in table.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xedb88320 ^ (c >> 1) } else { c >> 1 };
            }
            *entry = c;
        }
        let mut c = 0xffff_ffffu32;
        for &b in data {
            c = table[((c ^ b as u32) & 0xff) as usize] ^ (c >> 8);
        }
        c ^ 0xffff_ffff
    }

    fn write_chunk(out: &mut Vec<u8>, ctype: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(ctype);
        out.extend_from_slice(data);
        let mut crc_input = Vec::with_capacity(4 + data.len());
        crc_input.extend_from_slice(ctype);
        crc_input.extend_from_slice(data);
        out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
    }

    pub fn make_png_with_text(keyword: &str, text: &[u8]) -> Vec<u8> {
        let mut png = Vec::new();
        png.extend_from_slice(&PNG_SIGNATURE);

        // IHDR: 1x1 灰度图 —— 只要 chunk 结构合法即可，我们不实际渲染
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&1u32.to_be_bytes()); // width
        ihdr.extend_from_slice(&1u32.to_be_bytes()); // height
        ihdr.push(8); // bit depth
        ihdr.push(0); // color type: greyscale
        ihdr.push(0); // compression
        ihdr.push(0); // filter
        ihdr.push(0); // interlace
        write_chunk(&mut png, b"IHDR", &ihdr);

        // tEXt: keyword | 0x00 | text
        let mut text_data = Vec::new();
        text_data.extend_from_slice(keyword.as_bytes());
        text_data.push(0);
        text_data.extend_from_slice(text);
        write_chunk(&mut png, b"tEXt", &text_data);

        // IDAT: 空数据（我们不实际解码像素）
        write_chunk(&mut png, b"IDAT", &[]);
        write_chunk(&mut png, b"IEND", &[]);
        png
    }

    pub fn make_png_with_ztext_chara() -> Vec<u8> {
        let mut png = Vec::new();
        png.extend_from_slice(&PNG_SIGNATURE);

        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&1u32.to_be_bytes());
        ihdr.extend_from_slice(&1u32.to_be_bytes());
        ihdr.push(8);
        ihdr.push(0);
        ihdr.push(0);
        ihdr.push(0);
        ihdr.push(0);
        write_chunk(&mut png, b"IHDR", &ihdr);

        // zTXt: keyword | 0x00 | compression method | fake compressed data
        let mut ztext = Vec::new();
        ztext.extend_from_slice(b"chara");
        ztext.push(0);
        ztext.push(0); // method
        ztext.extend_from_slice(b"\x00\x01\x02"); // 不合法的 zlib，占位
        write_chunk(&mut png, b"zTXt", &ztext);
        write_chunk(&mut png, b"IEND", &[]);
        png
    }
}

#[cfg(test)]
mod tests {
    use super::test_helpers::{make_png_with_text, make_png_with_ztext_chara};
    use super::*;

    #[test]
    fn extracts_chara_text_chunk() {
        let card = CharacterCardV2::empty("Ada");
        let json = serde_json::to_vec(&card).unwrap();
        let b64 = STANDARD.encode(&json);
        let png = make_png_with_text(CHARA_KEYWORD, b64.as_bytes());

        let bytes = extract_chara_json_bytes_from_slice(&png).unwrap();
        assert_eq!(bytes, json);
    }

    #[test]
    fn rejects_non_png() {
        let e = extract_chara_json_bytes_from_slice(b"not a png").unwrap_err();
        assert!(matches!(e, ImportError::Other(_)));
    }

    #[test]
    fn parse_png_card_end_to_end() {
        let mut card = CharacterCardV2::empty("Ada");
        card.data.description = "银发少女".into();
        let json = serde_json::to_vec(&card).unwrap();
        let b64 = STANDARD.encode(&json);
        let png = make_png_with_text(CHARA_KEYWORD, b64.as_bytes());

        let tmp = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), &png).unwrap();

        let parsed = parse_png_card(tmp.path()).unwrap();
        assert_eq!(parsed.data.name, "Ada");
        assert_eq!(parsed.data.description, "银发少女");
    }

    #[test]
    fn import_png_writes_card_json() {
        let card = CharacterCardV2::empty("Ada");
        let json = serde_json::to_vec(&card).unwrap();
        let b64 = STANDARD.encode(&json);
        let png = make_png_with_text(CHARA_KEYWORD, b64.as_bytes());

        let src = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(src.path(), &png).unwrap();

        let dest_dir = tempfile::tempdir().unwrap();
        let dest = WorldPaths::new(dest_dir.path());
        dest.ensure_dirs().unwrap();

        let imported = import_character_card_png(src.path(), &dest).unwrap();
        assert_eq!(imported.data.name, "Ada");
        assert!(dest.card().exists());

        let round: CharacterCardV2 =
            serde_json::from_slice(&std::fs::read(dest.card()).unwrap()).unwrap();
        assert!(round.is_spec_valid());
    }

    #[test]
    fn missing_chara_chunk_errors_cleanly() {
        let png = make_png_with_text("comment", b"nothing useful");
        let e = extract_chara_json_bytes_from_slice(&png).unwrap_err();
        match e {
            ImportError::Other(msg) => assert!(msg.contains("chara")),
            _ => panic!("expected Other error"),
        }
    }

    #[test]
    fn ztext_chara_reports_not_supported() {
        let png = make_png_with_ztext_chara();
        let e = extract_chara_json_bytes_from_slice(&png).unwrap_err();
        match e {
            ImportError::Other(msg) => assert!(msg.contains("zTXt")),
            _ => panic!("expected Other error with zTXt hint"),
        }
    }
}
