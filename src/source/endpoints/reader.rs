//! Manga chapter page URL and light-novel volume content endpoints.

use serde_json::Value;

use crate::cache;
use crate::cache::policy::novel_volume_cache_key;
use crate::db::models::AppSettings;
use crate::novel::NovelBlock;

use super::super::client::{api_get, encode_query_component, fetch_bytes, fetch_web_html, hot_get};
use super::super::crypto::{
    decode_numeric_refs, decrypt_copy_web_aes, extract_web_chapter_aes_vars,
};
use super::super::parser::{i_val, s_val};
use super::{FetchOutcome, cached_api_fetch, peek_fresh_api_cache};

pub fn peek_manga_chapter_pages_cached(
    settings: &AppSettings,
    path_word: &str,
    chapter_id: &str,
) -> Option<Vec<String>> {
    let cdn = settings.cdn_region.to_string();
    peek_fresh_api_cache(
        "manga_chapter_pages",
        &[("pw", path_word), ("cid", chapter_id), ("cdn", &cdn)],
    )
}

pub fn peek_novel_volume_content_cached(
    settings: &AppSettings,
    path_word: &str,
    volume_id: &str,
) -> Option<Vec<NovelBlock>> {
    let cache_key = novel_volume_cache_key(path_word, volume_id, settings.convert_t2s);
    let c = cache::global()?;
    let bytes = c.get_content(&cache_key)?;
    serde_json::from_slice::<Vec<NovelBlock>>(&bytes).ok()
}

pub fn get_manga_chapter_pages_cached(
    settings: &AppSettings,
    path_word: &str,
    chapter_id: &str,
    force_refresh: bool,
) -> Result<FetchOutcome<Vec<String>>, String> {
    let cdn = settings.cdn_region.to_string();
    cached_api_fetch(
        "manga_chapter_pages",
        &[("pw", path_word), ("cid", chapter_id), ("cdn", &cdn)],
        force_refresh,
        || fetch_manga_chapter_pages_network(settings, path_word, chapter_id),
    )
}

pub fn get_manga_chapter_pages(
    settings: &AppSettings,
    path_word: &str,
    chapter_id: &str,
) -> Result<Vec<String>, String> {
    get_manga_chapter_pages_cached(settings, path_word, chapter_id, false).map(|o| o.data)
}

fn fetch_manga_chapter_pages_network(
    settings: &AppSettings,
    path_word: &str,
    chapter_id: &str,
) -> Result<Vec<String>, String> {
    let enc = encode_query_component(path_word);
    let chap = encode_query_component(chapter_id);

    let parse_pages = |r: &Value| -> Vec<String> {
        let ch = r.get("chapter").unwrap_or(r);
        let raw_urls: Vec<String> = ch
            .get("contents")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|o| s_val(o, "url"))
                    .filter(|u| !u.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let words: Vec<i64> = ch
            .get("words")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_i64).collect())
            .unwrap_or_default();
        if words.len() == raw_urls.len() && !words.is_empty() {
            let mut paired: Vec<(i64, String)> = words.into_iter().zip(raw_urls).collect();
            paired.sort_by_key(|(w, _)| *w);
            paired.into_iter().map(|(_, u)| u).collect()
        } else {
            raw_urls
        }
    };

    let mut primary_err: Option<String> = None;

    // 1) Fast HOT mirror
    match hot_get(
        settings,
        &format!("/api/v3/comic/{enc}/chapter/{chap}"),
        &[("platform", "3")],
    ) {
        Ok(r) => {
            let pages = parse_pages(&r);
            if !pages.is_empty() {
                return Ok(pages);
            }
        }
        Err(e) => {
            if is_non_fallback_error(&e) {
                return Err(e);
            }
            primary_err = Some(e);
        }
    }

    // 2) Copy API v3
    let api_res = match api_get(
        settings,
        &format!("/api/v3/comic/{enc}/chapter2/{chap}"),
        &[],
    ) {
        Ok(r) => Ok(r),
        Err(e) if is_non_fallback_error(&e) => return Err(e),
        Err(_) => api_get(
            settings,
            &format!("/api/v3/comic/{enc}/chapter/{chap}"),
            &[],
        ),
    };
    match api_res {
        Ok(r) => {
            let pages = parse_pages(&r);
            if !pages.is_empty() {
                return Ok(pages);
            }
        }
        Err(e) => {
            if is_non_fallback_error(&e) {
                return Err(e);
            }
            primary_err = Some(e);
        }
    }

    // 3) Web AES decrypt fallback (preserve primary API error if fallback also fails)
    let html = match fetch_web_html(settings, &format!("/comic/{enc}/chapter/{chap}")) {
        Ok(h) => h,
        Err(web_err) => {
            return Err(match primary_err {
                Some(api_e) => format!("{api_e}; {web_err}"),
                None => web_err,
            });
        }
    };
    let (cct, content_key) = extract_web_chapter_aes_vars(&html)?;
    let plain = decrypt_copy_web_aes(&content_key, &cct)?;
    let loc = bento::bento_locale_untracked();
    let arr: Value = serde_json::from_str(&plain)
        .map_err(|e| crate::i18n::tf(loc, "ErrDecryptedChapterJson", &[("err", &e.to_string())]))?;
    let pages: Vec<String> = arr
        .as_array()
        .map(|a| {
            a.iter()
                .map(|o| s_val(o, "url"))
                .filter(|u| !u.is_empty())
                .collect()
        })
        .unwrap_or_default();
    if pages.is_empty() {
        return Err(crate::i18n::t(loc, "ErrNoMangaImages").to_owned());
    }
    Ok(pages)
}

fn is_non_fallback_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("代理配置无效")
        || lower.contains("invalid proxy")
        || lower.contains("blocked request")
        || lower.contains("已阻止访问内网")
}

pub fn get_novel_volume_content(
    settings: &AppSettings,
    path_word: &str,
    volume_id: &str,
) -> Result<Vec<NovelBlock>, String> {
    let cache_key = novel_volume_cache_key(path_word, volume_id, settings.convert_t2s);
    if let Some(c) = cache::global()
        && let Some(bytes) = c.get_content(&cache_key)
        && let Ok(blocks) = serde_json::from_slice::<Vec<NovelBlock>>(&bytes)
    {
        return Ok(blocks);
    }
    let blocks = fetch_novel_volume_content_network(settings, path_word, volume_id)?;
    if let Some(c) = cache::global()
        && let Ok(bytes) = serde_json::to_vec(&blocks)
    {
        c.put_content(&cache_key, "json", &bytes);
    }
    Ok(blocks)
}

fn fetch_novel_volume_content_network(
    settings: &AppSettings,
    path_word: &str,
    volume_id: &str,
) -> Result<Vec<NovelBlock>, String> {
    let enc = encode_query_component(path_word);
    let vid = encode_query_component(volume_id);
    let r = api_get(settings, &format!("/api/v3/book/{enc}/volume/{vid}"), &[])?;
    let vol = r.get("volume").unwrap_or(&r);
    let txt_addr = s_val(vol, "txt_addr");
    if txt_addr.is_empty() {
        return Err(
            crate::i18n::t(bento::bento_locale_untracked(), "ErrNovelVolumeUnavailable").to_owned(),
        );
    }
    let enc_name = s_val(vol, "txt_encoding").to_ascii_lowercase();
    let bytes = fetch_bytes(settings, &txt_addr)?;
    let decoded = if enc_name.contains("gb") || enc_name.contains("936") {
        let (cow, _, _) = encoding_rs::GB18030.decode(&bytes);
        cow.into_owned()
    } else if let Ok(s) = std::str::from_utf8(&bytes) {
        s.trim_start_matches('\u{FEFF}').to_owned()
    } else {
        let (cow, _, _) = encoding_rs::GB18030.decode(&bytes);
        cow.into_owned()
    };

    let normalized = decoded.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalized.lines().collect();
    let entries = vol.get("contents").and_then(Value::as_array);

    let mut blocks = Vec::new();
    let mut offset = 0usize;

    if let Some(arr) = entries.filter(|a| !a.is_empty()) {
        for e in arr {
            let name = s_val(e, "name").trim().to_owned();
            if !name.is_empty() {
                let len = name.chars().count();
                blocks.push(NovelBlock::Heading {
                    text: name,
                    char_offset: offset,
                });
                offset += len;
            }
            let ctype = i_val(e, "content_type");
            if ctype == 1 {
                let start = (i_val(e, "start_lines").max(0) as usize).min(lines.len());
                let end = (i_val(e, "end_lines").max(0) as usize).clamp(start, lines.len());
                for &raw in &lines[start..end] {
                    let clean = decode_numeric_refs(raw).trim().to_owned();
                    if !clean.is_empty() {
                        let len = clean.chars().count();
                        blocks.push(NovelBlock::Paragraph {
                            text: clean,
                            char_offset: offset,
                        });
                        offset += len + 1;
                    }
                }
            } else if ctype == 2 {
                let img_url = s_val(e, "content").trim().to_owned();
                if !img_url.is_empty() {
                    blocks.push(NovelBlock::Illustration {
                        src: img_url,
                        char_offset: offset,
                    });
                    offset += 1;
                }
            }
        }
    } else {
        for raw in lines {
            let clean = decode_numeric_refs(raw).trim().to_owned();
            if !clean.is_empty() {
                let len = clean.chars().count();
                blocks.push(NovelBlock::Paragraph {
                    text: clean,
                    char_offset: offset,
                });
                offset += len + 1;
            }
        }
    }

    Ok(blocks)
}
