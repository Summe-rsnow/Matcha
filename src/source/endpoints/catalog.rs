//! Category filter, ranking, and keyword search endpoints.

use crate::db::models::{
    AppSettings, AudienceType, ContentType, FilterOptions, PagedWorks, RankDateType, TagItem,
};

use super::super::client::{api_get, hot_get};
use super::super::parser::{parse_paged, parse_tags};
use super::{FetchOutcome, bool_flag, cached_api_fetch};

pub fn get_filter_options_cached(
    settings: &AppSettings,
    ct: ContentType,
    force_refresh: bool,
) -> Result<FetchOutcome<FilterOptions>, String> {
    cached_api_fetch(
        "filter_options",
        &[
            ("ct", ct.key_prefix()),
            ("t2s", bool_flag(settings.convert_t2s)),
        ],
        force_refresh,
        || fetch_filter_options_network(settings, ct),
    )
}

pub fn get_filter_options(
    settings: &AppSettings,
    ct: ContentType,
) -> Result<FilterOptions, String> {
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
        TagItem {
            name: "最热门".into(),
            path_word: "-popular".into(),
            count: 0,
        },
        TagItem {
            name: "最新更新".into(),
            path_word: "-datetime_updated".into(),
            count: 0,
        },
    ];
    match ct {
        ContentType::Manga => {
            let r = hot_get(
                settings,
                "/api/v3/theme/comic/count",
                &[
                    ("free_type", "1"),
                    ("limit", "200"),
                    ("offset", "0"),
                    ("_update", "true"),
                ],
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
                TagItem {
                    name: "已完结".into(),
                    path_word: "finish".into(),
                    count: 0,
                },
                TagItem {
                    name: "韩漫".into(),
                    path_word: "korea".into(),
                    count: 0,
                },
                TagItem {
                    name: "欧美".into(),
                    path_word: "west".into(),
                    count: 0,
                },
            ];
            Ok(FilterOptions {
                themes,
                regions,
                orderings,
            })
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
            Ok(parse_paged(
                &r,
                ContentType::Manga,
                None,
                offset,
                limit,
                t2s,
            ))
        }
        ContentType::Novel => {
            let r = api_get(settings, "/api/v3/books", &params)?;
            Ok(parse_paged(
                &r,
                ContentType::Novel,
                None,
                offset,
                limit,
                t2s,
            ))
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
            Ok(parse_paged(
                &r,
                ContentType::Manga,
                Some("comic"),
                offset,
                limit,
                t2s,
            ))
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
            Ok(parse_paged(
                &r,
                ContentType::Novel,
                None,
                offset,
                limit,
                t2s,
            ))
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
            Ok(parse_paged(
                &r,
                ContentType::Manga,
                None,
                offset,
                limit,
                t2s,
            ))
        }
        ContentType::Novel => {
            let r = api_get(
                settings,
                "/api/v3/search/books",
                &[
                    ("q", q),
                    ("q_type", ""),
                    ("limit", &lim_s),
                    ("offset", &off_s),
                ],
            )?;
            Ok(parse_paged(
                &r,
                ContentType::Novel,
                None,
                offset,
                limit,
                t2s,
            ))
        }
    }
}
