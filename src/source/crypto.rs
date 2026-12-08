//! Cryptographic helpers and HTML numeric entity decoding for CopyManga web fallbacks.

use std::sync::LazyLock;

use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, KeyIvInit};
use regex_lite::Regex;

type Aes128CbcDec = cbc::Decryptor<aes::Aes128>;

static NUMERIC_REF_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"&#(?:([0-9]+)|[xX]([0-9a-fA-F]+));").expect("valid numeric ref regex")
});

static WEB_CCT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"var\s+cct\s*=\s*['"]([^'"]+)['"]"#).expect("valid cct regex")
});

static WEB_CONTENT_KEY_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"var\s+contentKey\s*=\s*['"]([^'"]+)['"]"#).expect("valid contentKey regex")
});

/// Decrypts CopyManga web AES-128-CBC hex payload (`raw[0..16]` = IV ASCII, `raw[16..]` = hex ciphertext).
pub fn decrypt_copy_web_aes(raw: &str, key: &str) -> Result<String, String> {
    let key_bytes = key.as_bytes();
    if key_bytes.len() != 16 {
        return Err("Invalid AES key length".to_owned());
    }
    if !raw.is_ascii() || raw.len() <= 16 {
        return Err("Invalid AES payload".to_owned());
    }
    let iv_bytes = &raw.as_bytes()[..16];
    let hex = &raw[16..];
    if hex.len() % 2 != 0 {
        return Err("Invalid hex ciphertext length".to_owned());
    }
    let mut buf = Vec::with_capacity(hex.len() / 2);
    for i in (0..hex.len()).step_by(2) {
        let byte = u8::from_str_radix(&hex[i..i + 2], 16)
            .map_err(|_| "Invalid hex byte in ciphertext".to_owned())?;
        buf.push(byte);
    }
    let dec = Aes128CbcDec::new_from_slices(key_bytes, iv_bytes)
        .map_err(|e| format!("AES init failed: {e}"))?;
    let plain = dec
        .decrypt_padded_vec_mut::<Pkcs7>(&buf)
        .map_err(|e| format!("AES decrypt failed: {e:?}"))?;
    String::from_utf8(plain).map_err(|e| format!("UTF-8 decode failed: {e}"))
}

/// Extracts `(cct, contentKey)` variables from a CopyManga web chapter HTML page.
pub(super) fn extract_web_chapter_aes_vars(html: &str) -> Result<(String, String), String> {
    let cct = WEB_CCT_RE
        .captures(html)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_owned())
        .ok_or_else(|| "网页缺少章节密钥 cct".to_owned())?;
    let content_key = WEB_CONTENT_KEY_RE
        .captures(html)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_owned())
        .ok_or_else(|| "网页缺少章节密文 contentKey".to_owned())?;
    Ok((cct, content_key))
}

/// Decodes decimal (`&#123;`) and hex (`&#x4E16;`) HTML numeric character references.
pub(super) fn decode_numeric_refs(input: &str) -> String {
    if !input.contains("&#") {
        return input.to_owned();
    }
    NUMERIC_REF_RE
        .replace_all(input, |caps: &regex_lite::Captures<'_>| {
            let cp = caps
                .get(1)
                .and_then(|m| m.as_str().parse::<u32>().ok())
                .or_else(|| caps.get(2).and_then(|m| u32::from_str_radix(m.as_str(), 16).ok()));
            match cp.and_then(char::from_u32) {
                Some(c) if (c as u32) >= 0x20 => c.to_string(),
                _ => caps.get(0).map(|m| m.as_str()).unwrap_or("").to_owned(),
            }
        })
        .into_owned()
}
