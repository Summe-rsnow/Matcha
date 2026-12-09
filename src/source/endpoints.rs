//! High-level CopyManga source endpoints (home, filters, ranks, search, detail, chapters, pages, novel).

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

use crate::cache::policy::{api_cache_key, novel_volume_cache_key};
use crate::cache::{self, ApiCacheLookup};
use crate::db::models::{
    AppSettings, AudienceType, ChapterGroupMeta, ChapterItem, ContentType, FilterOptions, HomeFeed,
    HomeSection, PagedWorks, RankDateType, TagItem, WorkDetail, WorkSummary,
};
use crate::novel::NovelBlock;

use super::client::{api_get, encode_query_component, fetch_bytes, fetch_web_html, hot_get};
use super::crypto::{decode_numeric_refs, decrypt_copy_web_aes, extract_web_chapter_aes_vars};
use super::parser::{cv, i_val, parse_paged, parse_tags, s_val};

// ── Public High-Level Source API ──────────────────────────────────────────────

/// Outcome of a cache-aware source fetch, indicating whether stale cached data
/// was returned as a fallback during a network error.
#[derive(Debug, Clone)]
pub struct FetchOutcome<T> {
    pub data: T,
    pub from_stale_cache: bool,
}

fn cached_api_fetch<T, F>(
    method: &str,
    params: &[(&str, &str)],
    force_refresh: bool,
    fetcher: F,
) -> Result<FetchOutcome<T>, String>
where
    T: Serialize + DeserializeOwned,
    F: FnOnce() -> Result<T, String>,
{
    let key = api_cache_key(method, params);
    let mut stale_fallback: Option<Vec<u8>> = None;

    if let Some(c) = cache::global() {
        match c.get_api(&key) {
            ApiCacheLookup::Fresh(bytes) if !force_refresh => {
                if let Ok(data) = serde_json::from_slice::<T>(&bytes) {
                    return Ok(FetchOutcome {
                        data,
                        from_stale_cache: false,
                    });
                }
            }
            ApiCacheLookup::Fresh(bytes) | ApiCacheLookup::Stale(bytes) => {
                stale_fallback = Some(bytes);
            }
            ApiCacheLookup::Miss => {}
        }
    }

    match fetcher() {
        Ok(data) => {
            if let Some(c) = cache::global() {
                if let Ok(bytes) = serde_json::to_vec(&data) {
                    c.put_api(method, &key, &bytes);
                }
            }
            Ok(FetchOutcome {
                data,
                from_stale_cache: false,
            })
        }
        Err(err) => {
            if let Some(bytes) = stale_fallback {
                if let Ok(data) = serde_json::from_slice::<T>(&bytes) {
                    return Ok(FetchOutcome {
                        data,
                        from_stale_cache: true,
                    });
                }
            }
            Err(err)
        }
    }
}

fn bool_flag(v: bool) -> &'static str {
    if v { "1" } else { "0" }
}

// ── Discover Per-Section Cached Endpoints ────────────────────────────────────

pub fn get_discover_banners_cached(
    settings: &AppSettings,
    force_refresh: bool,
) -> Result<FetchOutcome<Vec<WorkSummary>>, String> {
    cached_api_fetch(
        "discover_banners",
        &[("ct", "manga"), ("t2s", bool_flag(settings.convert_t2s))],
        force_refresh,
        || fetch_manga_banners_network(settings),
    )
}

pub fn get_discover_recs_cached(
    settings: &AppSettings,
    force_refresh: bool,
) -> Result<FetchOutcome<Vec<WorkSummary>>, String> {
    cached_api_fetch(
        "discover_recs",
        &[("ct", "manga"), ("t2s", bool_flag(settings.convert_t2s))],
        force_refresh,
        || fetch_manga_recs_network(settings),
    )
}

pub fn get_discover_newest_cached(
    settings: &AppSettings,
    force_refresh: bool,
) -> Result<FetchOutcome<Vec<WorkSummary>>, String> {
    cached_api_fetch(
        "discover_newest",
        &[("ct", "manga"), ("t2s", bool_flag(settings.convert_t2s))],
        force_refresh,
        || fetch_manga_newest_network(settings),
    )
}

pub fn get_discover_popular_cached(
    settings: &AppSettings,
    force_refresh: bool,
) -> Result<FetchOutcome<Vec<WorkSummary>>, String> {
    cached_api_fetch(
        "discover_popular",
        &[("ct", "manga"), ("t2s", bool_flag(settings.convert_t2s))],
        force_refresh,
        || fetch_manga_popular_network(settings),
    )
}

pub fn get_discover_novel_popular_cached(
    settings: &AppSettings,
    force_refresh: bool,
) -> Result<FetchOutcome<Vec<WorkSummary>>, String> {
    cached_api_fetch(
        "discover_novel_popular",
        &[("ct", "novel"), ("t2s", bool_flag(settings.convert_t2s))],
        force_refresh,
        || fetch_novel_popular_network(settings),
    )
}

pub fn get_discover_novel_latest_cached(
    settings: &AppSettings,
    force_refresh: bool,
) -> Result<FetchOutcome<Vec<WorkSummary>>, String> {
    cached_api_fetch(
        "discover_novel_latest",
        &[("ct", "novel"), ("t2s", bool_flag(settings.convert_t2s))],
        force_refresh,
        || fetch_novel_latest_network(settings),
    )
}

fn fetch_manga_banners_network(settings: &AppSettings) -> Result<Vec<WorkSummary>, String> {
    let t2s = settings.convert_t2s;
    let r = hot_get(
        settings,
        "/api/v3/h5/discoverIndex/freeComic",
        &[("platform", "3"), ("_update", "true")],
    )?;
    let mut banners = Vec::new();
    if let Some(arr) = r.get("banners").and_then(Value::as_array) {
        for elem in arr {
            let comic = elem.get("comic").unwrap_or(elem);
            let pw = s_val(comic, "path_word");
            if pw.is_empty() {
                continue;
            }
            let title = {
                let n = s_val(comic, "name");
                if n.is_empty() {
                    s_val(elem, "brief")
                } else {
                    n
                }
            };
            let cover = {
                let c = s_val(elem, "cover");
                if c.is_empty() {
                    s_val(comic, "cover")
                } else {
                    c
                }
            };
            banners.push(WorkSummary {
                content_type: ContentType::Manga,
                path_word: pw,
                title: cv(&title, t2s),
                cover,
                brief: cv(&s_val(elem, "brief"), t2s),
                ..Default::default()
            });
        }
    }
    Ok(banners)
}

fn fetch_manga_recs_network(settings: &AppSettings) -> Result<Vec<WorkSummary>, String> {
    let t2s = settings.convert_t2s;
    let r = hot_get(
        settings,
        "/api/v3/recs",
        &[
            ("pos", "2201202"),
            ("limit", "12"),
            ("offset", "0"),
            ("free_type", "1"),
        ],
    )
    .or_else(|_| {
        api_get(
            settings,
            "/api/v3/recs",
            &[("pos", "3200102"), ("limit", "12"), ("offset", "0")],
        )
    })?;
    Ok(parse_paged(&r, ContentType::Manga, Some("comic"), 0, 12, t2s).items)
}

fn fetch_manga_newest_network(settings: &AppSettings) -> Result<Vec<WorkSummary>, String> {
    let t2s = settings.convert_t2s;
    let r = hot_get(
        settings,
        "/api/v3/comics",
        &[
            ("free_type", "1"),
            ("ordering", "-datetime_updated"),
            ("limit", "12"),
            ("offset", "0"),
        ],
    )
    .or_else(|_| {
        api_get(
            settings,
            "/api/v3/comics",
            &[
                ("free_type", "1"),
                ("ordering", "-datetime_updated"),
                ("limit", "12"),
                ("offset", "0"),
            ],
        )
    })?;
    Ok(parse_paged(&r, ContentType::Manga, None, 0, 12, t2s).items)
}

fn fetch_manga_popular_network(settings: &AppSettings) -> Result<Vec<WorkSummary>, String> {
    let t2s = settings.convert_t2s;
    let r = hot_get(
        settings,
        "/api/v3/comics",
        &[
            ("free_type", "1"),
            ("ordering", "-popular"),
            ("limit", "12"),
            ("offset", "0"),
        ],
    )
    .or_else(|_| {
        api_get(
            settings,
            "/api/v3/comics",
            &[
                ("free_type", "1"),
                ("ordering", "-popular"),
                ("limit", "12"),
                ("offset", "0"),
            ],
        )
    })?;
    Ok(parse_paged(&r, ContentType::Manga, None, 0, 12, t2s).items)
}

fn fetch_novel_popular_network(settings: &AppSettings) -> Result<Vec<WorkSummary>, String> {
    let t2s = settings.convert_t2s;
    let pop_r = api_get(
        settings,
        "/api/v3/books",
        &[("ordering", "-popular"), ("limit", "18"), ("offset", "0")],
    )?;
    Ok(parse_paged(&pop_r, ContentType::Novel, None, 0, 18, t2s).items)
}

fn fetch_novel_latest_network(settings: &AppSettings) -> Result<Vec<WorkSummary>, String> {
    let t2s = settings.convert_t2s;
    let latest_r = api_get(
        settings,
        "/api/v3/books",
        &[
            ("ordering", "-datetime_updated"),
            ("limit", "18"),
            ("offset", "0"),
        ],
    )?;
    Ok(parse_paged(&latest_r, ContentType::Novel, None, 0, 18, t2s).items)
}

pub fn get_home_cached(
    settings: &AppSettings,
    ct: ContentType,
    force_refresh: bool,
) -> Result<FetchOutcome<HomeFeed>, String> {
    cached_api_fetch(
        "home",
        &[("ct", ct.key_prefix()), ("t2s", bool_flag(settings.convert_t2s))],
        force_refresh,
        || fetch_home_network(settings, ct),
    )
}

pub fn get_home(settings: &AppSettings, ct: ContentType) -> Result<HomeFeed, String> {
    get_home_cached(settings, ct, false).map(|o| o.data)
}

fn fetch_home_network(settings: &AppSettings, ct: ContentType) -> Result<HomeFeed, String> {
    match ct {
        ContentType::Manga => {
            let mut banners = fetch_manga_banners_network(settings).unwrap_or_default();
            let recs = fetch_manga_recs_network(settings).unwrap_or_default();
            let newest = fetch_manga_newest_network(settings).unwrap_or_default();
            let popular = fetch_manga_popular_network(settings).unwrap_or_default();
            let mut sections = Vec::new();

            if !recs.is_empty() {
                sections.push(HomeSection {
                    key: "manga_recs".into(),
                    title: "推荐漫画".into(),
                    items: recs.clone(),
                });
            }
            if !newest.is_empty() {
                sections.push(HomeSection {
                    key: "manga_newest".into(),
                    title: "最新更新".into(),
                    items: newest,
                });
            }
            if !popular.is_empty() {
                sections.push(HomeSection {
                    key: "manga_popular".into(),
                    title: "热门人气".into(),
                    items: popular.clone(),
                });
            }
            if sections.is_empty() {
                return Err("首页加载失败，请在「设置 -> 网络工具箱」测速或配置代理".to_owned());
            }
            if banners.is_empty() {
                banners = recs.into_iter().chain(popular).take(6).collect();
            }
            Ok(HomeFeed { banners, sections })
        }
        ContentType::Novel => {
            let pop = fetch_novel_popular_network(settings)?;
            let latest = fetch_novel_latest_network(settings)?;
            let banners = pop.iter().take(6).cloned().collect();
            Ok(HomeFeed {
                banners,
                sections: vec![
                    HomeSection {
                        key: "novel_popular".into(),
                        title: "人气轻小说".into(),
                        items: pop,
                    },
                    HomeSection {
                        key: "novel_latest".into(),
                        title: "最近更新".into(),
                        items: latest,
                    },
                ],
            })
        }
    }
}

pub fn get_filter_options_cached(
    settings: &AppSettings,
    ct: ContentType,
    force_refresh: bool,
) -> Result<FetchOutcome<FilterOptions>, String> {
    cached_api_fetch(
        "filter_options",
        &[("ct", ct.key_prefix()), ("t2s", bool_flag(settings.convert_t2s))],
        force_refresh,
        || fetch_filter_options_network(settings, ct),
    )
}

pub fn get_filter_options(settings: &AppSettings, ct: ContentType) -> Result<FilterOptions, String> {
    get_filter_options_cached(settings, ct, false).map(|o| o.data)
}

fn fetch_filter_options_network(
    settings: &AppSettings,
    ct: ContentType,
) -> Result<FilterOptions, String> {
    let t2s = settings.convert_t2s;
    let all_tag = TagItem {
        name: "全部".into(),
        path_word: String::new(),
        count: 0,
    };
    let orderings = vec![
        TagItem { name: "最热门".into(), path_word: "-popular".into(), count: 0 },
        TagItem { name: "最新更新".into(), path_word: "-datetime_updated".into(), count: 0 },
    ];
    match ct {
        ContentType::Manga => {
            let r = hot_get(
                settings,
                "/api/v3/theme/comic/count",
                &[("free_type", "1"), ("limit", "200"), ("offset", "0"), ("_update", "true")],
            )
            .or_else(|_| {
                api_get(
                    settings,
                    "/api/v3/theme/comic/count",
                    &[("free_type", "1"), ("limit", "200"), ("offset", "0")],
                )
            })?;
            let mut themes = vec![all_tag.clone()];
            themes.extend(parse_tags(&r, t2s).into_iter().take(30));
            let regions = vec![
                all_tag,
                TagItem { name: "已完结".into(), path_word: "finish".into(), count: 0 },
                TagItem { name: "韩漫".into(), path_word: "korea".into(), count: 0 },
                TagItem { name: "欧美".into(), path_word: "west".into(), count: 0 },
            ];
            Ok(FilterOptions { themes, regions, orderings })
        }
        ContentType::Novel => {
            let r = api_get(
                settings,
                "/api/v3/theme/book/count",
                &[("free_type", "1"), ("limit", "200"), ("offset", "0")],
            )?;
            let mut themes = vec![all_tag.clone()];
            themes.extend(parse_tags(&r, t2s).into_iter().take(30));
            Ok(FilterOptions {
                themes,
                regions: vec![all_tag],
                orderings,
            })
        }
    }
}

pub fn filter_works_cached(
    settings: &AppSettings,
    ct: ContentType,
    theme: &str,
    top: &str,
    ordering: &str,
    offset: usize,
    limit: usize,
    force_refresh: bool,
) -> Result<FetchOutcome<PagedWorks>, String> {
    let off_s = offset.to_string();
    let lim_s = limit.to_string();
    let method = if ordering == "-datetime_updated" && top != "finish" {
        "filter_works_latest"
    } else {
        "filter_works_popular"
    };
    cached_api_fetch(
        method,
        &[
            ("ct", ct.key_prefix()),
            ("theme", theme),
            ("top", top),
            ("ordering", ordering),
            ("offset", &off_s),
            ("limit", &lim_s),
            ("t2s", bool_flag(settings.convert_t2s)),
        ],
        force_refresh,
        || fetch_filter_works_network(settings, ct, theme, top, ordering, offset, limit),
    )
}

pub fn filter_works(
    settings: &AppSettings,
    ct: ContentType,
    theme: &str,
    top: &str,
    ordering: &str,
    offset: usize,
    limit: usize,
) -> Result<PagedWorks, String> {
    filter_works_cached(settings, ct, theme, top, ordering, offset, limit, false).map(|o| o.data)
}

fn fetch_filter_works_network(
    settings: &AppSettings,
    ct: ContentType,
    theme: &str,
    top: &str,
    ordering: &str,
    offset: usize,
    limit: usize,
) -> Result<PagedWorks, String> {
    let t2s = settings.convert_t2s;
    let lim_s = limit.to_string();
    let off_s = offset.to_string();
    let mut params: Vec<(&str, &str)> = vec![
        ("ordering", ordering),
        ("limit", &lim_s),
        ("offset", &off_s),
    ];
    if !theme.is_empty() {
        params.push(("theme", theme));
    }
    match ct {
        ContentType::Manga => {
            params.push(("free_type", "1"));
            let r = if top.is_empty() {
                hot_get(settings, "/api/v3/comics", &params)
                    .or_else(|_| api_get(settings, "/api/v3/comics", &params))?
            } else {
                params.push(("top", top));
                api_get(settings, "/api/v3/comics", &params)?
            };
            Ok(parse_paged(&r, ContentType::Manga, None, offset, limit, t2s))
        }
        ContentType::Novel => {
            let r = api_get(settings, "/api/v3/books", &params)?;
            Ok(parse_paged(&r, ContentType::Novel, None, offset, limit, t2s))
        }
    }
}

pub fn get_ranks_cached(
    settings: &AppSettings,
    ct: ContentType,
    date_type: RankDateType,
    audience: AudienceType,
    offset: usize,
    limit: usize,
    force_refresh: bool,
) -> Result<FetchOutcome<PagedWorks>, String> {
    let off_s = offset.to_string();
    let lim_s = limit.to_string();
    let method = match date_type {
        RankDateType::Day => "ranks_day",
        RankDateType::Week => "ranks_week",
        RankDateType::Month => "ranks_month",
        RankDateType::Total => "ranks_total",
    };
    cached_api_fetch(
        method,
        &[
            ("ct", ct.key_prefix()),
            ("date", date_type.api_value()),
            ("aud", audience.api_value()),
            ("offset", &off_s),
            ("limit", &lim_s),
            ("t2s", bool_flag(settings.convert_t2s)),
        ],
        force_refresh,
        || fetch_ranks_network(settings, ct, date_type, audience, offset, limit),
    )
}

pub fn get_ranks(
    settings: &AppSettings,
    ct: ContentType,
    date_type: RankDateType,
    audience: AudienceType,
    offset: usize,
    limit: usize,
) -> Result<PagedWorks, String> {
    get_ranks_cached(settings, ct, date_type, audience, offset, limit, false).map(|o| o.data)
}

fn fetch_ranks_network(
    settings: &AppSettings,
    ct: ContentType,
    date_type: RankDateType,
    audience: AudienceType,
    offset: usize,
    limit: usize,
) -> Result<PagedWorks, String> {
    let t2s = settings.convert_t2s;
    let lim_s = limit.to_string();
    let off_s = offset.to_string();
    match ct {
        ContentType::Manga => {
            let r = api_get(
                settings,
                "/api/v3/ranks",
                &[
                    ("type", "1"),
                    ("date_type", date_type.api_value()),
                    ("audience_type", audience.api_value()),
                    ("limit", &lim_s),
                    ("offset", &off_s),
                ],
            )?;
            Ok(parse_paged(&r, ContentType::Manga, Some("comic"), offset, limit, t2s))
        }
        ContentType::Novel => {
            let ord = if matches!(date_type, RankDateType::Day | RankDateType::Week) {
                "-datetime_updated"
            } else {
                "-popular"
            };
            let r = api_get(
                settings,
                "/api/v3/books",
                &[("ordering", ord), ("limit", &lim_s), ("offset", &off_s)],
            )?;
            Ok(parse_paged(&r, ContentType::Novel, None, offset, limit, t2s))
        }
    }
}

pub fn search_works_cached(
    settings: &AppSettings,
    ct: ContentType,
    keyword: &str,
    offset: usize,
    limit: usize,
    force_refresh: bool,
) -> Result<FetchOutcome<PagedWorks>, String> {
    let q = keyword.trim();
    if q.is_empty() {
        return Ok(FetchOutcome {
            data: PagedWorks::default(),
            from_stale_cache: false,
        });
    }
    let off_s = offset.to_string();
    let lim_s = limit.to_string();
    cached_api_fetch(
        "search_works",
        &[
            ("ct", ct.key_prefix()),
            ("q", q),
            ("offset", &off_s),
            ("limit", &lim_s),
            ("t2s", bool_flag(settings.convert_t2s)),
        ],
        force_refresh,
        || fetch_search_works_network(settings, ct, q, offset, limit),
    )
}

pub fn search_works(
    settings: &AppSettings,
    ct: ContentType,
    keyword: &str,
    offset: usize,
    limit: usize,
) -> Result<PagedWorks, String> {
    search_works_cached(settings, ct, keyword, offset, limit, false).map(|o| o.data)
}

fn fetch_search_works_network(
    settings: &AppSettings,
    ct: ContentType,
    keyword: &str,
    offset: usize,
    limit: usize,
) -> Result<PagedWorks, String> {
    let q = keyword.trim();
    if q.is_empty() {
        return Ok(PagedWorks::default());
    }
    let t2s = settings.convert_t2s;
    let lim_s = limit.to_string();
    let off_s = offset.to_string();
    match ct {
        ContentType::Manga => {
            let params = [
                ("platform", "3"),
                ("q", q),
                ("limit", &lim_s),
                ("offset", &off_s),
                ("free_type", "1"),
                ("_update", "true"),
            ];
            let r = hot_get(settings, "/api/v3/search/comic", &params)
                .or_else(|_| api_get(settings, "/api/v3/search/comic", &params))?;
            Ok(parse_paged(&r, ContentType::Manga, None, offset, limit, t2s))
        }
        ContentType::Novel => {
            let r = api_get(
                settings,
                "/api/v3/search/books",
                &[("q", q), ("q_type", ""), ("limit", &lim_s), ("offset", &off_s)],
            )?;
            Ok(parse_paged(&r, ContentType::Novel, None, offset, limit, t2s))
        }
    }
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
            let r = hot_get(settings, &format!("/api/v3/comic2/{enc}"), &[("platform", "3")])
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
                    .or_else(|_| api_get(settings, &path, &[("limit", &lim_s), ("offset", &off_s)]))?;
                let list = r.get("list").and_then(Value::as_array).cloned().unwrap_or_default();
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

    // 1) Fast HOT mirror
    if let Ok(r) = hot_get(
        settings,
        &format!("/api/v3/comic/{enc}/chapter/{chap}"),
        &[("platform", "3")],
    ) {
        let pages = parse_pages(&r);
        if !pages.is_empty() {
            return Ok(pages);
        }
    }

    // 2) Copy API v3
    if let Ok(r) = api_get(settings, &format!("/api/v3/comic/{enc}/chapter2/{chap}"), &[])
        .or_else(|_| api_get(settings, &format!("/api/v3/comic/{enc}/chapter/{chap}"), &[]))
    {
        let pages = parse_pages(&r);
        if !pages.is_empty() {
            return Ok(pages);
        }
    }

    // 3) Web AES decrypt fallback
    let html = fetch_web_html(settings, &format!("/comic/{enc}/chapter/{chap}"))?;
    let (cct, content_key) = extract_web_chapter_aes_vars(&html)?;
    let plain = decrypt_copy_web_aes(&content_key, &cct)?;
    let arr: Value =
        serde_json::from_str(&plain).map_err(|e| format!("解密后章节 JSON 解析失败: {e}"))?;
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
        return Err("未能获取漫画章节图片".to_owned());
    }
    Ok(pages)
}


pub fn get_novel_volume_content(
    settings: &AppSettings,
    path_word: &str,
    volume_id: &str,
) -> Result<Vec<NovelBlock>, String> {
    let cache_key = novel_volume_cache_key(path_word, volume_id, settings.convert_t2s);
    if let Some(c) = cache::global() {
        if let Some(bytes) = c.get_content(&cache_key) {
            if let Ok(blocks) = serde_json::from_slice::<Vec<NovelBlock>>(&bytes) {
                return Ok(blocks);
            }
        }
    }
    let blocks = fetch_novel_volume_content_network(settings, path_word, volume_id)?;
    if let Some(c) = cache::global() {
        if let Ok(bytes) = serde_json::to_vec(&blocks) {
            c.put_content(&cache_key, "json", &bytes);
        }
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
        return Err("该轻小说分卷暂不可用或需要登录解锁".to_owned());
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

