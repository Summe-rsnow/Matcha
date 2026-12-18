//! Shared JSON parsing helpers for CopyManga API payloads.

use serde_json::Value;

use crate::db::models::{ContentType, PagedWorks, TagItem, WorkSummary};
use crate::novel::converter;

pub(super) fn s_val(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(|x| match x {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        })
        .unwrap_or_default()
}

pub(super) fn i_val(v: &Value, key: &str) -> i64 {
    v.get(key)
        .and_then(|x| match x {
            Value::Number(n) => n.as_i64(),
            Value::String(s) => s.parse::<i64>().ok(),
            _ => None,
        })
        .unwrap_or(0)
}

pub(super) fn cv(s: &str, t2s: bool) -> String {
    converter::to_simplified(s, t2s)
}

pub(super) fn parse_summary(obj: &Value, ct: ContentType, t2s: bool) -> Option<WorkSummary> {
    let path_word = s_val(obj, "path_word");
    if path_word.is_empty() {
        return None;
    }
    let authors: Vec<String> = obj
        .get("author")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|a| {
                    let n = s_val(a, "name");
                    if n.is_empty() {
                        None
                    } else {
                        Some(cv(&n, t2s))
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let status_display = obj
        .get("status")
        .map(|st| cv(&s_val(st, "display"), t2s))
        .unwrap_or_default();
    let last_obj = obj.get("last_chapter");
    let last_chapter_id = last_obj
        .and_then(|o| {
            let u = s_val(o, "uuid");
            if !u.is_empty() {
                Some(u)
            } else {
                let id = s_val(o, "id");
                if id.is_empty() { None } else { Some(id) }
            }
        })
        .or_else(|| {
            let id = s_val(obj, "last_chapter_id");
            if id.is_empty() { None } else { Some(id) }
        });
    let last_chapter_name = last_obj
        .and_then(|o| {
            let n = s_val(o, "name");
            if n.is_empty() {
                None
            } else {
                Some(cv(&n, t2s))
            }
        })
        .or_else(|| {
            let n = s_val(obj, "last_chapter_name");
            if n.is_empty() {
                None
            } else {
                Some(cv(&n, t2s))
            }
        });
    Some(WorkSummary {
        content_type: ct,
        path_word,
        title: cv(&s_val(obj, "name"), t2s),
        cover: s_val(obj, "cover"),
        brief: cv(&s_val(obj, "brief"), t2s),
        authors,
        popular: i_val(obj, "popular"),
        updated_at: s_val(obj, "datetime_updated"),
        last_chapter_id,
        last_chapter_name,
        status_display,
    })
}

pub(super) fn parse_paged(
    results: &Value,
    ct: ContentType,
    nested_key: Option<&str>,
    offset: usize,
    limit: usize,
    t2s: bool,
) -> PagedWorks {
    let items: Vec<WorkSummary> = results
        .get("list")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|e| {
                    let target = nested_key.and_then(|k| e.get(k)).unwrap_or(e);
                    parse_summary(target, ct, t2s)
                })
                .collect()
        })
        .unwrap_or_default();
    let total = i_val(results, "total").max(items.len() as i64) as usize;
    PagedWorks {
        items,
        total,
        offset,
        limit,
    }
}

pub(super) fn parse_tags(results: &Value, t2s: bool) -> Vec<TagItem> {
    results
        .get("list")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|e| {
                    let name = s_val(e, "name");
                    if name.is_empty() {
                        return None;
                    }
                    Some(TagItem {
                        name: cv(&name, t2s),
                        path_word: s_val(e, "path_word"),
                        count: i_val(e, "count"),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}
