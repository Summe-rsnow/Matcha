//! Discover, Category, Rank, and Search state & fetching.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use nsh_core::prelude::*;

use crate::db::models::{
    AppSettings, AudienceType, ContentType, FilterOptions, HomeFeed, PagedWorks, RankDateType,
};
use crate::i18n;
use crate::source;

use super::settings::locale;
use super::state::*;
use super::*;

// ── Discover ─────────────────────────────────────────────────────────────────

pub fn discover_feed() -> Option<HomeFeed> {
    global::<DiscoverFeedState>().get().0
}
pub fn discover_slots() -> DiscoverSlots {
    global::<DiscoverSlotsState>().get().0
}
pub fn discover_loading() -> bool {
    let ct = global::<ContentTypeState>().get().0;
    global::<DiscoverLoadingState>().get().0
        || global::<DiscoverSlotsState>().with(|s| s.0.is_loading_for(ct))
}
pub fn discover_error() -> Option<String> {
    global::<DiscoverErrorState>().get().0
}

pub fn seed_discover_slots(slots: DiscoverSlots) {
    let ct = global::<ContentTypeState>().get_untracked().0;
    let loading = slots.is_loading_for(ct);
    CONTENT_CACHE
        .lock()
        .discover_slots
        .insert(ct, slots.clone());
    batch(|| {
        global::<DiscoverSlotsState>().set(DiscoverSlotsState(slots));
        global::<DiscoverLoadingState>().set(DiscoverLoadingState(loading));
        global::<DiscoverErrorState>().set(DiscoverErrorState(None));
    });
}

pub fn load_discover() {
    load_discover_inner(false);
}

pub fn refresh_discover() {
    let ct = global::<ContentTypeState>().get_untracked().0;
    if global::<DiscoverSlotsState>().with_untracked(|s| s.0.is_loading_for(ct)) {
        return;
    }
    super::navigation::trigger_scroll_top("discover");
    load_discover_inner(true);
}

pub fn retry_discover_slot(kind: DiscoverSlotKind) {
    let ct = global::<ContentTypeState>().get_untracked().0;
    let cfg = global::<SettingsState>().get_untracked().0;
    let seq = DISCOVER_REQ_SEQ.load(Ordering::Relaxed);
    let stale_notified = Arc::new(AtomicBool::new(false));
    let done_notified = Arc::new(AtomicBool::new(true));
    spawn_discover_slot(ct, cfg, seq, kind, true, stale_notified, done_notified);
}

fn set_slot_in(slots: &mut DiscoverSlots, kind: DiscoverSlotKind, val: DiscoverSlot) {
    match kind {
        DiscoverSlotKind::MangaBanners => slots.banners = val,
        DiscoverSlotKind::MangaRecs => slots.recs = val,
        DiscoverSlotKind::MangaNewest => slots.newest = val,
        DiscoverSlotKind::MangaPopular => slots.popular = val,
        DiscoverSlotKind::NovelPopular => slots.novel_popular = val,
        DiscoverSlotKind::NovelLatest => slots.novel_latest = val,
    }
}

fn spawn_discover_slot(
    ct: ContentType,
    cfg: AppSettings,
    seq: u64,
    kind: DiscoverSlotKind,
    force_refresh: bool,
    stale_notified: Arc<AtomicBool>,
    done_notified: Arc<AtomicBool>,
) {
    global::<DiscoverSlotsState>().update(|s| {
        set_slot_in(&mut s.0, kind, DiscoverSlot::Loading);
    });
    global::<DiscoverLoadingState>().set(DiscoverLoadingState(true));

    spawn_root(async move {
        let res = blocking(move || match kind {
            DiscoverSlotKind::MangaBanners => {
                source::get_discover_banners_cached(&cfg, force_refresh)
            }
            DiscoverSlotKind::MangaRecs => source::get_discover_recs_cached(&cfg, force_refresh),
            DiscoverSlotKind::MangaNewest => {
                source::get_discover_newest_cached(&cfg, force_refresh)
            }
            DiscoverSlotKind::MangaPopular => {
                source::get_discover_popular_cached(&cfg, force_refresh)
            }
            DiscoverSlotKind::NovelPopular => {
                source::get_discover_novel_popular_cached(&cfg, force_refresh)
            }
            DiscoverSlotKind::NovelLatest => {
                source::get_discover_novel_latest_cached(&cfg, force_refresh)
            }
        })
        .await;

        let slot_val = match res {
            Ok(Ok(outcome)) => {
                if outcome.from_stale_cache
                    && !stale_notified.swap(true, Ordering::SeqCst)
                    && global::<ContentTypeState>().get_untracked().0 == ct
                    && DISCOVER_REQ_SEQ.load(Ordering::Relaxed) == seq
                {
                    notices().notify_info(i18n::t(locale(), "NoticeStaleCache"));
                }
                DiscoverSlot::Ready(outcome.data)
            }
            Ok(Err(e)) => DiscoverSlot::Error(e),
            Err(e) => DiscoverSlot::Error(e.to_string()),
        };

        {
            let mut cache = CONTENT_CACHE.lock();
            let entry = cache.discover_slots.entry(ct).or_default();
            set_slot_in(entry, kind, slot_val.clone());
        }

        if global::<ContentTypeState>().get_untracked().0 != ct
            || DISCOVER_REQ_SEQ.load(Ordering::Relaxed) != seq
        {
            return;
        }

        let mut still_loading = false;
        let mut any_ready = false;
        global::<DiscoverSlotsState>().update(|s| {
            set_slot_in(&mut s.0, kind, slot_val);
            still_loading = s.0.is_loading_for(ct);
            any_ready = s.0.has_any_ready_for(ct);
        });
        global::<DiscoverLoadingState>().set(DiscoverLoadingState(still_loading));

        if force_refresh
            && !still_loading
            && any_ready
            && !stale_notified.load(Ordering::SeqCst)
            && !done_notified.swap(true, Ordering::SeqCst)
        {
            notices().notify_ok(i18n::t(locale(), "NoticeDiscoverRefreshed"));
        }
    });
}

fn load_discover_inner(force_refresh: bool) {
    let ct = global::<ContentTypeState>().get_untracked().0;
    let cfg = global::<SettingsState>().get_untracked().0;
    let seq = DISCOVER_REQ_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    let stale_notified = Arc::new(AtomicBool::new(false));
    let done_notified = Arc::new(AtomicBool::new(!force_refresh));
    global::<DiscoverErrorState>().set(DiscoverErrorState(None));

    let kinds: &[DiscoverSlotKind] = match ct {
        ContentType::Manga => &[
            DiscoverSlotKind::MangaBanners,
            DiscoverSlotKind::MangaRecs,
            DiscoverSlotKind::MangaNewest,
            DiscoverSlotKind::MangaPopular,
        ],
        ContentType::Novel => &[
            DiscoverSlotKind::NovelPopular,
            DiscoverSlotKind::NovelLatest,
        ],
    };

    for &kind in kinds {
        spawn_discover_slot(
            ct,
            cfg.clone(),
            seq,
            kind,
            force_refresh,
            Arc::clone(&stale_notified),
            Arc::clone(&done_notified),
        );
    }
}

// ── Category ─────────────────────────────────────────────────────────────────

pub fn filter_options() -> FilterOptions {
    global::<FilterOptsState>().get().0
}
pub fn filter_opts_loading() -> bool {
    global::<FilterOptsLoadingState>().get().0
}
pub fn filter_opts_error() -> Option<String> {
    global::<FilterOptsErrorState>().get().0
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
pub fn cat_error() -> Option<String> {
    global::<CatErrorState>().get().0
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
    load_category_options(false);
    load_category_works(false);
}

pub fn retry_category_options() {
    load_category_options(true);
}

pub fn retry_category_works() {
    load_category_works(false);
}

pub fn load_category_options(force_refresh: bool) {
    let ct = global::<ContentTypeState>().get_untracked().0;
    let cfg = global::<SettingsState>().get_untracked().0;
    let seq = CAT_OPTS_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    batch(|| {
        global::<FilterOptsLoadingState>().set(FilterOptsLoadingState(true));
        global::<FilterOptsErrorState>().set(FilterOptsErrorState(None));
    });
    spawn_root(async move {
        let opts =
            blocking(move || source::get_filter_options_cached(&cfg, ct, force_refresh)).await;
        if let Ok(Ok(ref outcome)) = opts {
            let mut cache = CONTENT_CACHE.lock();
            let entry = cache
                .category
                .entry(ct)
                .or_insert_with(|| CategoryCacheEntry {
                    ordering: "-popular".to_owned(),
                    ..Default::default()
                });
            entry.filter_options = outcome.data.clone();
        }
        if global::<ContentTypeState>().get_untracked().0 != ct
            || CAT_OPTS_SEQ.load(Ordering::Relaxed) != seq
        {
            return;
        }
        match opts {
            Ok(Ok(outcome)) => batch(|| {
                global::<FilterOptsState>().set(FilterOptsState(outcome.data));
                global::<FilterOptsErrorState>().set(FilterOptsErrorState(None));
                global::<FilterOptsLoadingState>().set(FilterOptsLoadingState(false));
            }),
            Ok(Err(e)) => batch(|| {
                global::<FilterOptsErrorState>().set(FilterOptsErrorState(Some(e)));
                global::<FilterOptsLoadingState>().set(FilterOptsLoadingState(false));
            }),
            Err(e) => batch(|| {
                global::<FilterOptsErrorState>().set(FilterOptsErrorState(Some(e.to_string())));
                global::<FilterOptsLoadingState>().set(FilterOptsLoadingState(false));
            }),
        }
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
    batch(|| {
        if !append {
            global::<CatWorksState>().set(CatWorksState(PagedWorks::default()));
        }
        global::<CatErrorState>().set(CatErrorState(None));
        global::<CatLoadingState>().set(CatLoadingState(true));
    });
    spawn_root(async move {
        let theme_c = theme.clone();
        let region_c = region.clone();
        let ord_c = ord.clone();
        let res = blocking(move || {
            source::filter_works_cached(&cfg, ct, &theme_c, &region_c, &ord_c, offset, 24, false)
        })
        .await;
        if global::<ContentTypeState>().get_untracked().0 != ct
            || CAT_REQ_SEQ.load(Ordering::Relaxed) != seq
        {
            return;
        }
        match res {
            Ok(Ok(outcome)) => {
                if outcome.from_stale_cache {
                    notices().notify_info(i18n::t(locale(), "NoticeStaleCache"));
                }
                let mut page = outcome.data;
                if append {
                    let mut cur = global::<CatWorksState>().get_untracked().0;
                    cur.items.extend(page.items);
                    cur.total = page.total;
                    page = cur;
                }
                {
                    let mut cache = CONTENT_CACHE.lock();
                    let entry = cache
                        .category
                        .entry(ct)
                        .or_insert_with(|| CategoryCacheEntry {
                            ordering: "-popular".to_owned(),
                            ..Default::default()
                        });
                    entry.theme = theme;
                    entry.region = region;
                    entry.ordering = ord;
                    entry.works = page.clone();
                }
                batch(|| {
                    global::<CatWorksState>().set(CatWorksState(page));
                    global::<CatErrorState>().set(CatErrorState(None));
                    global::<CatLoadingState>().set(CatLoadingState(false));
                });
            }
            Ok(Err(e)) => {
                if append {
                    notices().notify_bad(e);
                    global::<CatLoadingState>().set(CatLoadingState(false));
                } else {
                    batch(|| {
                        global::<CatErrorState>().set(CatErrorState(Some(e)));
                        global::<CatLoadingState>().set(CatLoadingState(false));
                    });
                }
            }
            Err(e) => {
                let msg = e.to_string();
                if append {
                    notices().notify_bad(msg);
                    global::<CatLoadingState>().set(CatLoadingState(false));
                } else {
                    batch(|| {
                        global::<CatErrorState>().set(CatErrorState(Some(msg)));
                        global::<CatLoadingState>().set(CatLoadingState(false));
                    });
                }
            }
        }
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
pub fn rank_error() -> Option<String> {
    global::<RankErrorState>().get().0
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
    batch(|| {
        if !append {
            global::<RankWorksState>().set(RankWorksState(PagedWorks::default()));
        }
        global::<RankErrorState>().set(RankErrorState(None));
        global::<RankLoadingState>().set(RankLoadingState(true));
    });
    spawn_root(async move {
        let res =
            blocking(move || source::get_ranks_cached(&cfg, ct, d, a, offset, 24, false)).await;
        if global::<ContentTypeState>().get_untracked().0 != ct
            || RANK_REQ_SEQ.load(Ordering::Relaxed) != seq
        {
            return;
        }
        match res {
            Ok(Ok(outcome)) => {
                if outcome.from_stale_cache {
                    notices().notify_info(i18n::t(locale(), "NoticeStaleCache"));
                }
                let mut page = outcome.data;
                if append {
                    let mut cur = global::<RankWorksState>().get_untracked().0;
                    cur.items.extend(page.items);
                    cur.total = page.total;
                    page = cur;
                }
                CONTENT_CACHE.lock().rank.insert(ct, page.clone());
                batch(|| {
                    global::<RankWorksState>().set(RankWorksState(page));
                    global::<RankErrorState>().set(RankErrorState(None));
                    global::<RankLoadingState>().set(RankLoadingState(false));
                });
            }
            Ok(Err(e)) => {
                if append {
                    notices().notify_bad(e);
                    global::<RankLoadingState>().set(RankLoadingState(false));
                } else {
                    batch(|| {
                        global::<RankErrorState>().set(RankErrorState(Some(e)));
                        global::<RankLoadingState>().set(RankLoadingState(false));
                    });
                }
            }
            Err(e) => {
                let msg = e.to_string();
                if append {
                    notices().notify_bad(msg);
                    global::<RankLoadingState>().set(RankLoadingState(false));
                } else {
                    batch(|| {
                        global::<RankErrorState>().set(RankErrorState(Some(msg)));
                        global::<RankLoadingState>().set(RankLoadingState(false));
                    });
                }
            }
        }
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
pub fn search_error() -> Option<String> {
    global::<SearchErrorState>().get().0
}
pub fn search_history() -> Vec<crate::db::models::SearchHistoryEntry> {
    global::<SearchHistoryState>().get().0
}

fn record_search_query_history(keyword: &str) {
    let trimmed = keyword.trim();
    if trimmed.is_empty() {
        return;
    }
    let ts = chrono::Utc::now().to_rfc3339();
    if let Some(db_arc) = current_db()
        && let Ok(items) =
            crate::db::operations::record_search_history(&db_arc.lock(), trimmed, &ts)
    {
        global::<SearchHistoryState>().set(SearchHistoryState(items));
        return;
    }
    global::<SearchHistoryState>().update(|s| {
        s.0.retain(|e| e.query != trimmed);
        s.0.insert(
            0,
            crate::db::models::SearchHistoryEntry {
                query: trimmed.to_owned(),
                searched_at: ts,
            },
        );
        s.0.truncate(20);
    });
}

pub fn remove_search_history(query: &str) {
    let trimmed = query.trim();
    if let Some(db_arc) = current_db()
        && let Ok(items) =
            crate::db::operations::remove_search_history_item(&db_arc.lock(), trimmed)
    {
        global::<SearchHistoryState>().set(SearchHistoryState(items));
        return;
    }
    global::<SearchHistoryState>().update(|s| s.0.retain(|e| e.query != trimmed));
}

pub fn clear_search_history() {
    if let Some(db_arc) = current_db() {
        let _ = crate::db::operations::clear_search_history(&db_arc.lock());
    }
    global::<SearchHistoryState>().set(SearchHistoryState(Vec::new()));
}

pub fn submit_search() {
    let q = global::<SearchQueryState>().get_untracked().0;
    if q.trim().is_empty() {
        return;
    }
    record_search_query_history(&q);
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
    batch(|| {
        if !append {
            global::<SearchWorksState>().set(SearchWorksState(PagedWorks::default()));
        }
        global::<SearchErrorState>().set(SearchErrorState(None));
        global::<SearchLoadingState>().set(SearchLoadingState(true));
    });
    spawn_root(async move {
        let kw_bg = keyword.clone();
        let res =
            blocking(move || source::search_works_cached(&cfg, ct, &kw_bg, offset, 24, false))
                .await;
        if global::<ContentTypeState>().get_untracked().0 != ct
            || SEARCH_REQ_SEQ.load(Ordering::Relaxed) != seq
        {
            return;
        }
        match res {
            Ok(Ok(outcome)) => {
                if outcome.from_stale_cache {
                    notices().notify_info(i18n::t(locale(), "NoticeStaleCache"));
                }
                let mut page = outcome.data;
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
                batch(|| {
                    global::<SearchWorksState>().set(SearchWorksState(page));
                    global::<SearchErrorState>().set(SearchErrorState(None));
                    global::<SearchLoadingState>().set(SearchLoadingState(false));
                });
            }
            Ok(Err(e)) => {
                if append {
                    notices().notify_bad(e);
                    global::<SearchLoadingState>().set(SearchLoadingState(false));
                } else {
                    batch(|| {
                        global::<SearchErrorState>().set(SearchErrorState(Some(e)));
                        global::<SearchLoadingState>().set(SearchLoadingState(false));
                    });
                }
            }
            Err(e) => {
                let msg = e.to_string();
                if append {
                    notices().notify_bad(msg);
                    global::<SearchLoadingState>().set(SearchLoadingState(false));
                } else {
                    batch(|| {
                        global::<SearchErrorState>().set(SearchErrorState(Some(msg)));
                        global::<SearchLoadingState>().set(SearchLoadingState(false));
                    });
                }
            }
        }
    });
}
