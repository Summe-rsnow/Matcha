//! Cryptographic helpers and HTML numeric entity decoding for CopyManga web fallbacks.

use std::sync::LazyLock;

use aes::cipher::{BlockModeDecrypt, KeyIvInit, block_padding::Pkcs7};
use regex_lite::Regex;

type Aes128CbcDec = cbc::Decryptor<aes::Aes128>;

static NUMERIC_REF_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"&#(?:([0-9]+)|[xX]([0-9a-fA-F]+));").expect("valid numeric ref regex")
});

static WEB_CCT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"var\s+cct\s*=\s*['"]([^'"]+)['"]"#).expect("valid cct regex"));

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
    if !hex.len().is_multiple_of(2) {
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
        .decrypt_padded_vec::<Pkcs7>(&buf)
        .map_err(|e| format!("AES decrypt failed: {e:?}"))?;
    String::from_utf8(plain).map_err(|e| format!("UTF-8 decode failed: {e}"))
}

/// Extracts `(cct, contentKey)` variables from a CopyManga web chapter HTML page.
pub(super) fn extract_web_chapter_aes_vars(html: &str) -> Result<(String, String), String> {
    let loc = bento::bento_locale_untracked();
    let cct = WEB_CCT_RE
        .captures(html)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_owned())
        .ok_or_else(|| crate::i18n::t(loc, "ErrWebMissingCct").to_owned())?;
    let content_key = WEB_CONTENT_KEY_RE
        .captures(html)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_owned())
        .ok_or_else(|| crate::i18n::t(loc, "ErrWebMissingContentKey").to_owned())?;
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
                .or_else(|| {
                    caps.get(2)
                        .and_then(|m| u32::from_str_radix(m.as_str(), 16).ok())
                });
            match cp.and_then(char::from_u32) {
                Some(c) if (c as u32) >= 0x20 => c.to_string(),
                _ => caps.get(0).map(|m| m.as_str()).unwrap_or("").to_owned(),
            }
        })
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use aes::cipher::BlockModeEncrypt;

    type Aes128CbcEnc = cbc::Encryptor<aes::Aes128>;

    #[test]
    fn decrypts_copy_web_aes_roundtrip_and_rejects_invalid_inputs() {
        let key = "xxxmanga.woo.key";
        let iv = "0123456789abcdef";
        let plaintext = "第一话 序章\nHello Matcha!";
        let ct = Aes128CbcEnc::new_from_slices(key.as_bytes(), iv.as_bytes())
            .expect("valid key/iv")
            .encrypt_padded_vec::<Pkcs7>(plaintext.as_bytes());
        let mut hex = String::with_capacity(ct.len() * 2);
        for b in ct {
            hex.push_str(&format!("{b:02x}"));
        }
        let raw = format!("{iv}{hex}");
        let decrypted = decrypt_copy_web_aes(&raw, key).expect("decrypt succeeds");
        assert_eq!(decrypted, plaintext);

        assert!(decrypt_copy_web_aes(&raw, "short").is_err());
        assert!(decrypt_copy_web_aes("short_iv", key).is_err());
        assert!(decrypt_copy_web_aes(&format!("{iv}abc"), key).is_err());
        assert!(decrypt_copy_web_aes(&format!("{iv}zzzz"), key).is_err());
    }

    #[test]
    fn extracts_web_vars_and_decodes_numeric_refs() {
        let html =
            r#"<script>var cct='abc123';var contentKey="0123456789abcdefdeadbeef";</script>"#;
        let (cct, ck) = extract_web_chapter_aes_vars(html).expect("vars found");
        assert_eq!(cct, "abc123");
        assert_eq!(ck, "0123456789abcdefdeadbeef");
        assert_eq!(decode_numeric_refs("A&#66;&#x43;&#0;"), "ABC&#0;");
    }
}
