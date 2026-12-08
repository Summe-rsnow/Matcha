//! Discover, Category, Rank, and Search state & fetching.
#[allow(unused_imports)]
use std::collections::{HashMap, HashSet};
#[allow(unused_imports)]
use std::path::{Path, PathBuf};
#[allow(unused_imports)]
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
#[allow(unused_imports)]
use std::sync::{Arc, LazyLock};

#[allow(unused_imports)]
use bento::shell::{open_directory, NoticeCenter, ThemeMode};
#[allow(unused_imports)]
use bento::updater::{check_latest_release, UpdateStatus};
#[allow(unused_imports)]
use bento::{set_bento_locale, AppMeta, BentoLocale};
#[allow(unused_imports)]
use nsh_core::element::ImageSrc;
#[allow(unused_imports)]
use nsh_core::prelude::*;
#[allow(unused_imports)]
use parking_lot::Mutex;
#[allow(unused_imports)]
use redb::Database;

#[allow(unused_imports)]
use crate::db::models::{
    AppSettings, AudienceType, BookshelfItem, CachedWorkMeta, ChapterItem, ContentType,
    DownloadStatus, DownloadTask, FilterOptions, FitMode, HistoryItem, HomeFeed, NodeSpeedResult,
    PageLayout, PagedWorks, ProxyMode, RankDateType, ReadingMode, WorkDetail,
};
#[allow(unused_imports)]
use crate::db::{self, operations};
#[allow(unused_imports)]
use crate::downloader;
#[allow(unused_imports)]
use crate::i18n::{self, Locale};
#[allow(unused_imports)]
use crate::image_loader;
#[allow(unused_imports)]
use crate::novel::{NovelBlock, NovelColumns, NovelPageMode, NovelThemePreset};
#[allow(unused_imports)]
use crate::source;
#[allow(unused_imports)]
use super::*;
#[allow(unused_imports)]
use super::settings::locale;
#[allow(unused_imports)]
use super::state::*;

// ── Discover ─────────────────────────────────────────────────────────────────

pub fn discover_feed() -> Option<HomeFeed> {
    global::<DiscoverFeedState>().get().0
}
pub fn discover_loading() -> bool {
    global::<DiscoverLoadingState>().get().0
}
pub fn discover_error() -> Option<String> {
    global::<DiscoverErrorState>().get().0
}

pub fn load_discover() {
    load_discover_inner(false);
}

pub fn refresh_discover() {
    load_discover_inner(true);
}

fn load_discover_inner(force_refresh: bool) {
    let ct = global::<ContentTypeState>().get_untracked().0;
    let cfg = global::<SettingsState>().get_untracked().0;
    let seq = DISCOVER_REQ_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    batch(|| {
        global::<DiscoverLoadingState>().set(DiscoverLoadingState(true));
        global::<DiscoverErrorState>().set(DiscoverErrorState(None));
    });
    spawn_root(async move {
        let res = blocking(move || source::get_home_cached(&cfg, ct, force_refresh)).await;
        if let Ok(Ok(ref outcome)) = res {
            CONTENT_CACHE.lock().discover.insert(ct, outcome.data.clone());
        }
        if global::<ContentTypeState>().get_untracked().0 != ct
            || DISCOVER_REQ_SEQ.load(Ordering::Relaxed) != seq
        {
            return;
        }
        match res {
            Ok(Ok(outcome)) => {
                if outcome.from_stale_cache {
                    notices().notify_info(i18n::t(locale(), "NoticeStaleCache"));
                }
                batch(|| {
                    global::<DiscoverFeedState>().set(DiscoverFeedState(Some(outcome.data)));
                    global::<DiscoverErrorState>().set(DiscoverErrorState(None));
                    global::<DiscoverLoadingState>().set(DiscoverLoadingState(false));
                });
            }
            Ok(Err(e)) => batch(|| {
                global::<DiscoverErrorState>().set(DiscoverErrorState(Some(e)));
                global::<DiscoverLoadingState>().set(DiscoverLoadingState(false));
            }),
            Err(e) => batch(|| {
                global::<DiscoverErrorState>().set(DiscoverErrorState(Some(e.to_string())));
                global::<DiscoverLoadingState>().set(DiscoverLoadingState(false));
            }),
        }
    });
}

// ── Category ─────────────────────────────────────────────────────────────────

pub fn filter_options() -> FilterOptions {
    global::<FilterOptsState>().get().0
}
pub fn cat_theme() -> String {
    global::<CatThemeState>().get().0
}
pub fn cat_region() -> String {
    global::<CatRegionState>().get().0
}
pub fn cat_ordering() -> String {
    global::<CatOrderingState>().get().0
}
pub fn cat_works() -> PagedWorks {
    global::<CatWorksState>().get().0
}
pub fn cat_loading() -> bool {
    global::<CatLoadingState>().get().0
}

pub fn set_cat_theme(theme: String) {
    global::<CatThemeState>().set(CatThemeState(theme));
    load_category_works(false);
}
pub fn set_cat_region(region: String) {
    global::<CatRegionState>().set(CatRegionState(region));
    load_category_works(false);
}
pub fn set_cat_ordering(ord: String) {
    global::<CatOrderingState>().set(CatOrderingState(ord));
    load_category_works(false);
}

pub fn load_category_options_and_works() {
    let ct = global::<ContentTypeState>().get_untracked().0;
    let cfg = global::<SettingsState>().get_untracked().0;
    let seq = CAT_REQ_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    global::<CatLoadingState>().set(CatLoadingState(true));
    spawn_root(async move {
        let cfg2 = cfg.clone();
        let opts = blocking(move || source::get_filter_options(&cfg2, ct)).await;
        if let Ok(Ok(ref o)) = opts {
            let mut cache = CONTENT_CACHE.lock();
            let entry = cache.category.entry(ct).or_insert_with(|| CategoryCacheEntry {
                ordering: "-popular".to_owned(),
                ..Default::default()
            });
            entry.filter_options = o.clone();
        }
        if global::<ContentTypeState>().get_untracked().0 != ct
            || CAT_REQ_SEQ.load(Ordering::Relaxed) != seq
        {
            return;
        }
        if let Ok(Ok(o)) = opts {
            global::<FilterOptsState>().set(FilterOptsState(o));
        }
        load_category_works(false);
    });
}

pub fn load_category_works(append: bool) {
    let ct = global::<ContentTypeState>().get_untracked().0;
    let cfg = global::<SettingsState>().get_untracked().0;
    let theme = global::<CatThemeState>().get_untracked().0;
    let region = global::<CatRegionState>().get_untracked().0;
    let ord = global::<CatOrderingState>().get_untracked().0;
    let seq = CAT_REQ_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    let offset = if append {
        global::<CatWorksState>().get_untracked().0.items.len()
    } else {
        0
    };
    if !append {
        global::<CatWorksState>().set(CatWorksState(PagedWorks::default()));
    }
    global::<CatLoadingState>().set(CatLoadingState(true));
    spawn_root(async move {
        let theme_c = theme.clone();
        let region_c = region.clone();
        let ord_c = ord.clone();
        let res = blocking(move || {
            source::filter_works(&cfg, ct, &theme_c, &region_c, &ord_c, offset, 24)
        })
        .await;
        if global::<ContentTypeState>().get_untracked().0 != ct
            || CAT_REQ_SEQ.load(Ordering::Relaxed) != seq
        {
            return;
        }
        if let Ok(Ok(mut page)) = res {
            if append {
                let mut cur = global::<CatWorksState>().get_untracked().0;
                cur.items.extend(page.items);
                cur.total = page.total;
                page = cur;
            }
            {
                let mut cache = CONTENT_CACHE.lock();
                let entry = cache.category.entry(ct).or_insert_with(|| CategoryCacheEntry {
                    ordering: "-popular".to_owned(),
                    ..Default::default()
                });
                entry.theme = theme;
                entry.region = region;
                entry.ordering = ord;
                entry.works = page.clone();
            }
            global::<CatWorksState>().set(CatWorksState(page));
        }
        global::<CatLoadingState>().set(CatLoadingState(false));
    });
}

// ── Rank ─────────────────────────────────────────────────────────────────────

pub fn rank_date() -> RankDateType {
    global::<RankDateState>().get().0
}
pub fn rank_audience() -> AudienceType {
    global::<RankAudienceState>().get().0
}
pub fn rank_works() -> PagedWorks {
    global::<RankWorksState>().get().0
}
pub fn rank_loading() -> bool {
    global::<RankLoadingState>().get().0
}

pub fn set_rank_date(d: RankDateType) {
    global::<RankDateState>().set(RankDateState(d));
    load_ranks(false);
}
pub fn set_rank_audience(a: AudienceType) {
    global::<RankAudienceState>().set(RankAudienceState(a));
    load_ranks(false);
}

pub fn load_ranks(append: bool) {
    let ct = global::<ContentTypeState>().get_untracked().0;
    let cfg = global::<SettingsState>().get_untracked().0;
    let d = global::<RankDateState>().get_untracked().0;
    let a = global::<RankAudienceState>().get_untracked().0;
    let seq = RANK_REQ_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    let offset = if append {
        global::<RankWorksState>().get_untracked().0.items.len()
    } else {
        0
    };
    if !append {
        global::<RankWorksState>().set(RankWorksState(PagedWorks::default()));
    }
    global::<RankLoadingState>().set(RankLoadingState(true));
    spawn_root(async move {
        let res = blocking(move || source::get_ranks(&cfg, ct, d, a, offset, 24)).await;
        if global::<ContentTypeState>().get_untracked().0 != ct
            || RANK_REQ_SEQ.load(Ordering::Relaxed) != seq
        {
            return;
        }
        if let Ok(Ok(mut page)) = res {
            if append {
                let mut cur = global::<RankWorksState>().get_untracked().0;
                cur.items.extend(page.items);
                cur.total = page.total;
                page = cur;
            }
            CONTENT_CACHE.lock().rank.insert(ct, page.clone());
            global::<RankWorksState>().set(RankWorksState(page));
        }
        global::<RankLoadingState>().set(RankLoadingState(false));
    });
}

// ── Search ───────────────────────────────────────────────────────────────────

pub fn search_query() -> String {
    global::<SearchQueryState>().get().0
}
pub fn set_search_query(q: impl Into<String>) {
    global::<SearchQueryState>().set(SearchQueryState(q.into()));
}
pub fn search_works() -> PagedWorks {
    global::<SearchWorksState>().get().0
}
pub fn search_loading() -> bool {
    global::<SearchLoadingState>().get().0
}

pub fn submit_search() {
    let q = global::<SearchQueryState>().get_untracked().0;
    if q.trim().is_empty() {
        return;
    }
    navigate(Route::Search);
    run_search(q, false);
}

pub fn run_search(keyword: String, append: bool) {
    let ct = global::<ContentTypeState>().get_untracked().0;
    let cfg = global::<SettingsState>().get_untracked().0;
    let seq = SEARCH_REQ_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    let offset = if append {
        global::<SearchWorksState>().get_untracked().0.items.len()
    } else {
        0
    };
    if !append {
        global::<SearchWorksState>().set(SearchWorksState(PagedWorks::default()));
    }
    global::<SearchLoadingState>().set(SearchLoadingState(true));
    spawn_root(async move {
        let kw_bg = keyword.clone();
        let res = blocking(move || source::search_works(&cfg, ct, &kw_bg, offset, 24)).await;
        if global::<ContentTypeState>().get_untracked().0 != ct
            || SEARCH_REQ_SEQ.load(Ordering::Relaxed) != seq
        {
            return;
        }
        if let Ok(Ok(mut page)) = res {
            if append {
                let mut cur = global::<SearchWorksState>().get_untracked().0;
                cur.items.extend(page.items);
                cur.total = page.total;
                page = cur;
            }
            CONTENT_CACHE.lock().search.insert(
                ct,
                SearchCacheEntry {
                    query: keyword,
                    works: page.clone(),
                },
            );
            global::<SearchWorksState>().set(SearchWorksState(page));
        }
        global::<SearchLoadingState>().set(SearchLoadingState(false));
    });
}

