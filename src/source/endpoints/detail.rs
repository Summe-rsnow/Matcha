//! Work detail and paginated chapter list endpoints.

use serde_json::Value;

use crate::db::models::{
    AppSettings, ChapterGroupMeta, ChapterItem, ContentType, TagItem, WorkDetail,
};

use super::super::client::{api_get, encode_query_component, hot_get};
use super::super::parser::{cv, i_val, s_val};
use super::{FetchOutcome, bool_flag, cached_api_fetch, peek_fresh_api_cache};

pub fn peek_work_detail_cached(
    settings: &AppSettings,
    ct: ContentType,
    path_word: &str,
) -> Option<WorkDetail> {
    peek_fresh_api_cache(
        "work_detail",
        &[
            ("ct", ct.key_prefix()),
            ("pw", path_word),
            ("t2s", bool_flag(settings.convert_t2s)),
        ],
    )
}

pub fn peek_chapters_cached(
    settings: &AppSettings,
    ct: ContentType,
    path_word: &str,
    group: &str,
) -> Option<Vec<ChapterItem>> {
    let g = if group.is_empty() { "default" } else { group };
    let method = match ct {
        ContentType::Manga => "chapters_manga",
        ContentType::Novel => "chapters_novel",
    };
    peek_fresh_api_cache(
        method,
        &[
            ("ct", ct.key_prefix()),
            ("pw", path_word),
            ("group", g),
            ("t2s", bool_flag(settings.convert_t2s)),
        ],
    )
}

pub fn get_work_detail_cached(
    settings: &AppSettings,
    ct: ContentType,
    path_word: &str,
    force_refresh: bool,
) -> Result<FetchOutcome<WorkDetail>, String> {
    cached_api_fetch(
        "work_detail",
        &[
            ("ct", ct.key_prefix()),
            ("pw", path_word),
            ("t2s", bool_flag(settings.convert_t2s)),
        ],
        force_refresh,
        || fetch_work_detail_network(settings, ct, path_word),
    )
}

pub fn get_work_detail(
    settings: &AppSettings,
    ct: ContentType,
    path_word: &str,
) -> Result<WorkDetail, String> {
    get_work_detail_cached(settings, ct, path_word, false).map(|o| o.data)
}

fn fetch_work_detail_network(
    settings: &AppSettings,
    ct: ContentType,
    path_word: &str,
) -> Result<WorkDetail, String> {
    let t2s = settings.convert_t2s;
    let enc = encode_query_component(path_word);
    match ct {
        ContentType::Manga => {
            let r = hot_get(
                settings,
                &format!("/api/v3/comic2/{enc}"),
                &[("platform", "3")],
            )
            .or_else(|_| api_get(settings, &format!("/api/v3/comic2/{enc}"), &[]))?;
            let comic = r.get("comic").unwrap_or(&r);
            let mut groups: Vec<ChapterGroupMeta> = r
                .get("groups")
                .and_then(Value::as_object)
                .map(|m| {
                    m.iter()
                        .map(|(k, v)| ChapterGroupMeta {
                            path_word: {
                                let pw = s_val(v, "path_word");
                                if pw.is_empty() { k.clone() } else { pw }
                            },
                            name: cv(
                                &{
                                    let n = s_val(v, "name");
                                    if n.is_empty() { k.clone() } else { n }
                                },
                                t2s,
                            ),
                            count: i_val(v, "count"),
                        })
                        .collect()
                })
                .unwrap_or_default();
            if groups.is_empty() {
                groups.push(ChapterGroupMeta {
                    path_word: "default".into(),
                    name: "默认".into(),
                    count: 0,
                });
            }
            let last_obj = comic.get("last_chapter");
            Ok(WorkDetail {
                content_type: ContentType::Manga,
                path_word: s_val(comic, "path_word"),
                title: cv(&s_val(comic, "name"), t2s),
                alias: cv(&s_val(comic, "alias"), t2s),
                cover: s_val(comic, "cover"),
                brief: cv(&s_val(comic, "brief"), t2s),
                authors: comic
                    .get("author")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .map(|o| TagItem {
                                name: cv(&s_val(o, "name"), t2s),
                                path_word: s_val(o, "path_word"),
                                count: 0,
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                themes: comic
                    .get("theme")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .map(|o| TagItem {
                                name: cv(&s_val(o, "name"), t2s),
                                path_word: s_val(o, "path_word"),
                                count: 0,
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                status_display: comic
                    .get("status")
                    .map(|o| cv(&s_val(o, "display"), t2s))
                    .unwrap_or_default(),
                region_display: comic
                    .get("region")
                    .map(|o| cv(&s_val(o, "display"), t2s))
                    .unwrap_or_default(),
                popular: i_val(comic, "popular"),
                updated_at: s_val(comic, "datetime_updated"),
                last_chapter_id: last_obj.map(|o| s_val(o, "uuid")).filter(|s| !s.is_empty()),
                last_chapter_name: last_obj
                    .map(|o| cv(&s_val(o, "name"), t2s))
                    .filter(|s| !s.is_empty()),
                groups,
            })
        }
        ContentType::Novel => {
            let r = api_get(settings, &format!("/api/v3/book/{enc}"), &[])?;
            let book = r.get("book").unwrap_or(&r);
            let last_obj = book.get("last_chapter");
            Ok(WorkDetail {
                content_type: ContentType::Novel,
                path_word: s_val(book, "path_word"),
                title: cv(&s_val(book, "name"), t2s),
                alias: String::new(),
                cover: s_val(book, "cover"),
                brief: cv(&s_val(book, "brief"), t2s),
                authors: book
                    .get("author")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .map(|o| TagItem {
                                name: cv(&s_val(o, "name"), t2s),
                                path_word: s_val(o, "path_word"),
                                count: 0,
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                themes: book
                    .get("theme")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .map(|o| TagItem {
                                name: cv(&s_val(o, "name"), t2s),
                                path_word: s_val(o, "path_word"),
                                count: 0,
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                status_display: book
                    .get("status")
                    .map(|o| cv(&s_val(o, "display"), t2s))
                    .unwrap_or_default(),
                region_display: book
                    .get("region")
                    .map(|o| cv(&s_val(o, "display"), t2s))
                    .unwrap_or_default(),
                popular: i_val(book, "popular"),
                updated_at: s_val(book, "datetime_updated"),
                last_chapter_id: last_obj.map(|o| s_val(o, "id")).filter(|s| !s.is_empty()),
                last_chapter_name: last_obj
                    .map(|o| cv(&s_val(o, "name"), t2s))
                    .filter(|s| !s.is_empty()),
                groups: vec![ChapterGroupMeta {
                    path_word: "volumes".into(),
                    name: "分卷目录".into(),
                    count: 0,
                }],
            })
        }
    }
}

pub fn get_chapters_cached(
    settings: &AppSettings,
    ct: ContentType,
    path_word: &str,
    group: &str,
    force_refresh: bool,
) -> Result<FetchOutcome<Vec<ChapterItem>>, String> {
    let g = if group.is_empty() { "default" } else { group };
    let method = match ct {
        ContentType::Manga => "chapters_manga",
        ContentType::Novel => "chapters_novel",
    };
    cached_api_fetch(
        method,
        &[
            ("ct", ct.key_prefix()),
            ("pw", path_word),
            ("group", g),
            ("t2s", bool_flag(settings.convert_t2s)),
        ],
        force_refresh,
        || fetch_chapters_network(settings, ct, path_word, group),
    )
}

pub fn get_chapters(
    settings: &AppSettings,
    ct: ContentType,
    path_word: &str,
    group: &str,
) -> Result<Vec<ChapterItem>, String> {
    get_chapters_cached(settings, ct, path_word, group, false).map(|o| o.data)
}

fn fetch_chapters_network(
    settings: &AppSettings,
    ct: ContentType,
    path_word: &str,
    group: &str,
) -> Result<Vec<ChapterItem>, String> {
    let t2s = settings.convert_t2s;
    let enc = encode_query_component(path_word);
    match ct {
        ContentType::Manga => {
            let enc_g = encode_query_component(if group.is_empty() { "default" } else { group });
            let path = format!("/api/v3/comic/{enc}/group/{enc_g}/chapters");
            let mut all = Vec::new();
            let mut offset = 0usize;
            let limit = 100usize;
            for _ in 0..20 {
                let lim_s = limit.to_string();
                let off_s = offset.to_string();
                let r = hot_get(settings, &path, &[("limit", &lim_s), ("offset", &off_s)])
                    .or_else(|_| {
                        api_get(settings, &path, &[("limit", &lim_s), ("offset", &off_s)])
                    })?;
                let list = r
                    .get("list")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let total = i_val(&r, "total") as usize;
                let batch_len = list.len();
                for o in list {
                    let id = s_val(&o, "uuid");
                    if id.is_empty() {
                        continue;
                    }
                    all.push(ChapterItem {
                        id,
                        name: cv(&s_val(&o, "name"), t2s),
                        index: i_val(&o, "index"),
                        size: i_val(&o, "size"),
                        group_path_word: group.to_owned(),
                        prev_id: Some(s_val(&o, "prev")).filter(|s| !s.is_empty()),
                        next_id: Some(s_val(&o, "next")).filter(|s| !s.is_empty()),
                        updated_at: s_val(&o, "datetime_created"),
                    });
                }
                if batch_len == 0 || all.len() >= total || batch_len < limit {
                    break;
                }
                offset += batch_len;
            }
            Ok(all)
        }
        ContentType::Novel => {
            let r = api_get(settings, &format!("/api/v3/book/{enc}/volumes"), &[])?;
            let list = r
                .get("list")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|o| {
                            let id = s_val(o, "id");
                            if id.is_empty() {
                                return None;
                            }
                            Some(ChapterItem {
                                id,
                                name: cv(&s_val(o, "name"), t2s),
                                index: i_val(o, "index"),
                                size: i_val(o, "count"),
                                group_path_word: "volumes".into(),
                                prev_id: Some(s_val(o, "prev")).filter(|s| !s.is_empty()),
                                next_id: Some(s_val(o, "next")).filter(|s| !s.is_empty()),
                                updated_at: String::new(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            Ok(list)
        }
    }
}
