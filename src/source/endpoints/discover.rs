//! Discover feed & home section endpoints.

use serde_json::Value;

use crate::db::models::{AppSettings, ContentType, HomeFeed, HomeSection, WorkSummary};

use super::super::client::{api_get, hot_get};
use super::super::parser::{cv, parse_paged, s_val};
use super::{FetchOutcome, bool_flag, cached_api_fetch};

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
        &[
            ("ct", ct.key_prefix()),
            ("t2s", bool_flag(settings.convert_t2s)),
        ],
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
                return Err(
                    crate::i18n::t(bento::bento_locale_untracked(), "ErrHomeLoadFailed").to_owned(),
                );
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
