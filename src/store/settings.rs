//! App settings, appearance, cache management, and node speed testing.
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
use super::state::*;

pub fn content_type() -> ContentType {
    global::<ContentTypeState>().get().0
}
pub fn settings() -> AppSettings {
    global::<SettingsState>().get().0
}
pub fn locale() -> Locale {
    global::<LocaleState>().get().0
}
pub fn theme_mode() -> ThemeMode {
    global::<SettingsState>().get().0.theme
}
pub fn about_open() -> bool {
    global::<AboutOpenState>().get().0
}
pub fn set_about_open(open: bool) {
    global::<AboutOpenState>().set(AboutOpenState(open));
}
pub fn update_status() -> UpdateStatus {
    global::<UpdateState>().get().0
}
pub fn check_for_updates(meta: AppMeta) {
    if matches!(global::<UpdateState>().get_untracked().0, UpdateStatus::Checking) {
        return;
    }
    global::<UpdateState>().set(UpdateState(UpdateStatus::Checking));
    spawn_root(async move {
        let res = check_latest_release(meta, None).await;
        global::<UpdateState>().set(UpdateState(UpdateStatus::from(res)));
    });
}

pub fn set_theme_mode(mode: ThemeMode) {
    update_settings(|s| s.theme = mode);
    mode.apply();
}

pub fn close_behavior() -> crate::db::models::CloseBehavior {
    global::<SettingsState>().get().0.close_behavior
}

pub fn close_behavior_untracked() -> crate::db::models::CloseBehavior {
    global::<SettingsState>().get_untracked().0.close_behavior
}

pub fn set_close_behavior(behavior: crate::db::models::CloseBehavior) {
    update_settings(|s| s.close_behavior = behavior);
}

pub fn set_locale(loc: Locale) {
    global::<LocaleState>().set(LocaleState(loc));
    set_bento_locale(BentoLocale::from_code(loc.as_code()));
    update_settings(|s| s.language = loc.as_code().to_owned());
}

pub fn set_content_type(ct: ContentType) {
    let prev_ct = global::<ContentTypeState>().get_untracked().0;
    if prev_ct == ct {
        return;
    }

    // Snapshot current content type's view state before switching
    {
        let mut cache = CONTENT_CACHE.lock();
        if let Some(feed) = global::<DiscoverFeedState>().get_untracked().0 {
            cache.discover.insert(prev_ct, feed);
        }
        let prev_slots = global::<DiscoverSlotsState>().get_untracked().0;
        if prev_slots.has_started_for(prev_ct) {
            cache.discover_slots.insert(prev_ct, prev_slots);
        }
        let prev_opts = global::<FilterOptsState>().get_untracked().0;
        let prev_cat_works = global::<CatWorksState>().get_untracked().0;
        if !prev_opts.themes.is_empty() || !prev_cat_works.items.is_empty() {
            cache.category.insert(
                prev_ct,
                CategoryCacheEntry {
                    filter_options: prev_opts,
                    theme: global::<CatThemeState>().get_untracked().0,
                    region: global::<CatRegionState>().get_untracked().0,
                    ordering: global::<CatOrderingState>().get_untracked().0,
                    works: prev_cat_works,
                },
            );
        }
        let prev_rank = global::<RankWorksState>().get_untracked().0;
        if !prev_rank.items.is_empty() {
            cache.rank.insert(prev_ct, prev_rank);
        }
        let prev_search_q = global::<SearchQueryState>().get_untracked().0;
        let prev_search_works = global::<SearchWorksState>().get_untracked().0;
        if !prev_search_works.items.is_empty() {
            cache.search.insert(
                prev_ct,
                SearchCacheEntry {
                    query: prev_search_q,
                    works: prev_search_works,
                },
            );
        }
    }

    // Invalidate any in-flight requests from the previous content type
    DISCOVER_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
    CAT_OPTS_SEQ.fetch_add(1, Ordering::Relaxed);
    CAT_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
    RANK_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
    SEARCH_REQ_SEQ.fetch_add(1, Ordering::Relaxed);

    // Restore target content type's cached state immediately (or clear so loading shows right away)
    let cur_query = global::<SearchQueryState>().get_untracked().0;
    let (cached_discover, cached_slots, cached_cat, cached_rank, cached_search) = {
        let cache = CONTENT_CACHE.lock();
        let d = cache.discover.get(&ct).cloned();
        let ds = cache.discover_slots.get(&ct).cloned();
        let c = cache.category.get(&ct).cloned();
        let r = cache.rank.get(&ct).cloned();
        let s = cache
            .search
            .get(&ct)
            .filter(|entry| entry.query == cur_query)
            .map(|entry| entry.works.clone());
        (d, ds, c, r, s)
    };

    let has_discover = cached_slots
        .as_ref()
        .is_some_and(|s| s.has_any_ready_for(ct));
    let has_cat_opts = cached_cat
        .as_ref()
        .is_some_and(|c| !c.filter_options.themes.is_empty());
    let has_cat_works = cached_cat
        .as_ref()
        .is_some_and(|c| !c.works.items.is_empty());
    let has_rank = cached_rank.as_ref().is_some_and(|r| !r.items.is_empty());
    let has_search = cached_search.as_ref().is_some_and(|s| !s.items.is_empty());

    let cat_entry = cached_cat.unwrap_or_else(|| CategoryCacheEntry {
        ordering: "-popular".to_owned(),
        ..Default::default()
    });

    batch(|| {
        global::<ContentTypeState>().set(ContentTypeState(ct));
        global::<DiscoverFeedState>().set(DiscoverFeedState(cached_discover));
        global::<DiscoverSlotsState>().set(DiscoverSlotsState(cached_slots.unwrap_or_default()));
        global::<DiscoverErrorState>().set(DiscoverErrorState(None));
        global::<DiscoverLoadingState>().set(DiscoverLoadingState(false));

        global::<FilterOptsState>().set(FilterOptsState(cat_entry.filter_options));
        global::<FilterOptsLoadingState>().set(FilterOptsLoadingState(false));
        global::<FilterOptsErrorState>().set(FilterOptsErrorState(None));
        global::<CatThemeState>().set(CatThemeState(cat_entry.theme));
        global::<CatRegionState>().set(CatRegionState(cat_entry.region));
        global::<CatOrderingState>().set(CatOrderingState(cat_entry.ordering));
        global::<CatWorksState>().set(CatWorksState(cat_entry.works));
        global::<CatLoadingState>().set(CatLoadingState(false));
        global::<CatErrorState>().set(CatErrorState(None));

        global::<RankWorksState>().set(RankWorksState(cached_rank.unwrap_or_default()));
        global::<RankLoadingState>().set(RankLoadingState(false));
        global::<RankErrorState>().set(RankErrorState(None));

        global::<SearchWorksState>().set(SearchWorksState(cached_search.unwrap_or_default()));
        global::<SearchLoadingState>().set(SearchLoadingState(false));
        global::<SearchErrorState>().set(SearchErrorState(None));
    });

    match global::<RouteState>().get_untracked().0 {
        Route::Discover => {
            if !has_discover {
                load_discover();
            }
        }
        Route::Category => {
            if !has_cat_opts && !has_cat_works {
                load_category_options_and_works();
            } else if !has_cat_opts {
                load_category_options(false);
            } else if !has_cat_works {
                load_category_works(false);
            }
        }
        Route::Rank => {
            if !has_rank {
                load_ranks(false);
            }
        }
        Route::Search => {
            if !cur_query.trim().is_empty() && !has_search {
                run_search(cur_query, false);
            }
        }
        _ => {}
    }
}


// ── Reader & Network Settings Setters ────────────────────────────────────────

pub fn set_reading_mode(m: ReadingMode) {
    update_settings(|s| s.reading_mode = m);
    global::<ReaderReadingModeState>().set(ReaderReadingModeState(m));
}

/// Active reading mode for the currently open manga reader session.
pub fn reader_reading_mode() -> ReadingMode {
    global::<ReaderReadingModeState>().get().0
}

/// Changes the reading mode inside the active manga reader session.
/// Never overwrites per-manga detail-page reading mode overrides; updates global
/// default reading mode only when the active manga does not have an explicit override.
pub fn set_reader_reading_mode(m: ReadingMode) {
    global::<ReaderReadingModeState>().set(ReaderReadingModeState(m));
    let pw = global::<ReaderPathWordState>().get_untracked().0;
    let has_per_manga_override = !pw.is_empty() && manga_reading_mode_pref_untracked(&pw).is_some();
    if !has_per_manga_override {
        update_settings(|s| s.reading_mode = m);
    }
}

/// Reads the saved per-manga reading mode override (subscribes reactively).
pub fn manga_reading_mode_pref(path_word: &str) -> Option<ReadingMode> {
    global::<MangaReadingModesState>().with(|m| m.0.get(path_word).copied())
}

/// Reads the saved per-manga reading mode override without reactive subscription.
pub(super) fn manga_reading_mode_pref_untracked(path_word: &str) -> Option<ReadingMode> {
    global::<MangaReadingModesState>().with_untracked(|m| m.0.get(path_word).copied())
}

/// Persists a per-manga reading mode override (`None` = follow global default).
/// Only applies when opening this manga; in-reader changes will not alter this setting.
pub fn set_manga_reading_mode_pref(path_word: String, mode: Option<ReadingMode>) {
    if path_word.trim().is_empty() {
        return;
    }
    global::<MangaReadingModesState>().update(|map| match mode {
        Some(m) => {
            map.0.insert(path_word.clone(), m);
        }
        None => {
            map.0.remove(&path_word);
        }
    });
    if let Some(db_arc) = current_db() {
        let _ = operations::set_manga_reading_mode(&db_arc.lock(), &path_word, mode);
    }
}
pub fn set_page_layout(l: PageLayout) {
    update_settings(|s| s.layout = l);
    if matches!(
        global::<RouteState>().get_untracked().0,
        Route::MangaReader { .. }
    ) {
        prefetch_manga_around(global::<MangaPageIdxState>().get_untracked().0);
    }
}
pub fn set_fit_mode(f: FitMode) {
    update_settings(|s| s.fit_mode = f);
}
pub fn set_rtl(v: bool) {
    update_settings(|s| s.rtl = v);
}
pub fn work_view_mode() -> crate::db::models::WorkViewMode {
    global::<SettingsState>().get().0.work_view_mode
}

pub fn set_work_view_mode(mode: crate::db::models::WorkViewMode) {
    update_settings(|s| s.work_view_mode = mode);
}

pub fn toggle_work_view_mode() {
    let next = match global::<SettingsState>().get_untracked().0.work_view_mode {
        crate::db::models::WorkViewMode::Grid => crate::db::models::WorkViewMode::List,
        crate::db::models::WorkViewMode::List => crate::db::models::WorkViewMode::Grid,
    };
    set_work_view_mode(next);
}

pub fn set_convert_t2s(v: bool) {
    let prev = global::<SettingsState>().get_untracked().0.convert_t2s;
    update_settings(|s| s.convert_t2s = v);
    if prev != v {
        let mut mem = CONTENT_CACHE.lock();
        mem.discover.clear();
        mem.discover_slots.clear();
        mem.category.clear();
        mem.rank.clear();
        mem.search.clear();
    }
}
pub fn set_novel_page_mode(m: NovelPageMode) {
    update_settings(|s| s.novel_page_mode = m);
}
pub fn set_novel_theme(p: NovelThemePreset) {
    update_settings(|s| s.novel_theme = p);
}
pub fn set_novel_columns(c: NovelColumns) {
    update_settings(|s| s.novel_columns = c);
}
pub fn set_download_notifications(v: bool) {
    update_settings(|s| s.download_notifications = v);
    if !v {
        bento::notifications::dismiss_notification("matcha-download");
    }
}
pub fn set_download_chapter_concurrency(n: u8) {
    let clamped = n.clamp(1, 6);
    update_settings(|s| s.download_chapter_concurrency = clamped);
    kick_download_worker();
}
pub fn set_download_image_concurrency(n: u8) {
    let clamped = n.clamp(1, 6);
    update_settings(|s| s.download_image_concurrency = clamped);
}
pub fn set_accent_color(accent: String) {
    let trimmed = accent.trim().to_owned();
    if trimmed.is_empty() {
        return;
    }
    let resolved = if bento::theme_accent::resolve_accent_hex(&trimmed).is_some()
        || trimmed.eq_ignore_ascii_case("default")
    {
        trimmed
    } else {
        return;
    };
    update_settings(|s| s.accent_color = resolved.clone());
    let _ = bento::theme_accent::apply_accent_theme(crate::MATCHA_THEME_JSON, &resolved);
}
pub fn set_reader_show_status_bar(v: bool) {
    update_settings(|s| s.reader_show_status_bar = v);
}
pub fn set_manga_scroll_gap(v: bool) {
    update_settings(|s| s.manga_scroll_gap = v);
}
pub fn set_novel_font_size(sz: u32) {
    update_settings(|s| s.novel_font_size = sz.clamp(10, 40));
}
pub fn set_novel_line_height_pct(pct: u32) {
    update_settings(|s| s.novel_line_height_pct = pct.clamp(110, 300));
}
pub fn set_novel_padding(pad: u32) {
    update_settings(|s| s.novel_padding = pad.clamp(4, 140));
}
pub fn set_novel_vertical_padding(pad: u32) {
    update_settings(|s| s.novel_vertical_padding = pad.clamp(4, 80));
}
pub fn set_novel_paragraph_spacing(gap: u32) {
    update_settings(|s| s.novel_paragraph_spacing = gap.clamp(0, 36));
}
pub fn set_novel_convert_sc(v: bool) {
    update_settings(|s| s.novel_convert_sc = v);
}

/// Saves the manga page at `page_idx` to disk (Desktop: SaveDialog; Mobile: Pictures/Matcha or download dir).

// ── Cache Management ─────────────────────────────────────────────────────────

pub fn cache_stats() -> crate::cache::CacheStats {
    global::<CacheStatsState>().get().0
}

pub fn cache_refresh_busy() -> bool {
    global::<CacheRefreshBusyState>().get().0
}

/// Silently reconciles disk cache state (detecting external cache wipes such as Android
/// system "Clear Cache") and refreshes reactive `CacheStatsState`.
pub fn refresh_cache_stats() {
    refresh_cache_stats_inner(false);
}

/// Explicitly refreshes & reconciles cache stats from disk with button busy state and toast feedback.
pub fn refresh_cache_stats_manual() {
    if global::<CacheRefreshBusyState>().get_untracked().0 {
        return;
    }
    refresh_cache_stats_inner(true);
}

fn refresh_cache_stats_inner(show_notice: bool) {
    if crate::cache::global().is_none() {
        return;
    }
    if show_notice {
        global::<CacheRefreshBusyState>().set(CacheRefreshBusyState(true));
    }
    spawn_root(async move {
        let res = blocking(crate::cache::reconcile_global).await;
        if show_notice {
            global::<CacheRefreshBusyState>().set(CacheRefreshBusyState(false));
        }
        if let Ok(Some((stats, externally_wiped))) = res {
            if externally_wiped {
                {
                    let mut mem = CONTENT_CACHE.lock();
                    mem.discover.clear();
                    mem.discover_slots.clear();
                    mem.category.clear();
                    mem.rank.clear();
                    mem.search.clear();
                    CHAPTER_PAGES_CACHE.lock().clear();
                }
                image_loader::clear_memory_cache();
                super::images::clear_ui_image_cache();
            }
            global::<CacheStatsState>().set(CacheStatsState(stats));
            if show_notice {
                notices().notify_ok(i18n::t(locale(), "NoticeCacheRefreshed"));
            }
        }
    });
}

pub fn set_cache_limits(api_limit: u64, cover_limit_mb: u64, content_limit_mb: u64) {
    let Some(c) = crate::cache::global() else {
        return;
    };
    spawn_root(async move {
        if let Ok(stats) = blocking(move || {
            c.set_limits(api_limit, cover_limit_mb, content_limit_mb);
            c.stats()
        })
        .await
        {
            global::<CacheStatsState>().set(CacheStatsState(stats));
        }
    });
}

pub fn clear_api_cache() {
    let Some(c) = crate::cache::global() else {
        return;
    };
    {
        let mut mem = CONTENT_CACHE.lock();
        mem.discover.clear();
        mem.discover_slots.clear();
        mem.category.clear();
        mem.rank.clear();
        mem.search.clear();
        CHAPTER_PAGES_CACHE.lock().clear();
    }
    spawn_root(async move {
        if let Ok(stats) = blocking(move || {
            c.clear_api();
            c.stats()
        })
        .await
        {
            global::<CacheStatsState>().set(CacheStatsState(stats));
            notices().notify_ok(i18n::t(locale(), "NoticeCacheCleared"));
        }
    });
}

pub fn clear_cover_cache() {
    let Some(c) = crate::cache::global() else {
        return;
    };
    image_loader::clear_memory_cache();
    super::images::clear_ui_image_cache();
    spawn_root(async move {
        if let Ok(stats) = blocking(move || {
            c.clear_covers();
            c.stats()
        })
        .await
        {
            global::<CacheStatsState>().set(CacheStatsState(stats));
            notices().notify_ok(i18n::t(locale(), "NoticeCacheCleared"));
        }
    });
}

pub fn clear_content_cache() {
    let Some(c) = crate::cache::global() else {
        return;
    };
    image_loader::clear_memory_cache();
    super::images::clear_ui_image_cache();
    spawn_root(async move {
        if let Ok(stats) = blocking(move || {
            c.clear_content();
            c.stats()
        })
        .await
        {
            global::<CacheStatsState>().set(CacheStatsState(stats));
            notices().notify_ok(i18n::t(locale(), "NoticeCacheCleared"));
        }
    });
}

pub fn clear_all_caches() {
    let Some(c) = crate::cache::global() else {
        return;
    };
    {
        let mut mem = CONTENT_CACHE.lock();
        mem.discover.clear();
        mem.discover_slots.clear();
        mem.category.clear();
        mem.rank.clear();
        mem.search.clear();
        CHAPTER_PAGES_CACHE.lock().clear();
    }
    image_loader::clear_memory_cache();
    super::images::clear_ui_image_cache();
    spawn_root(async move {
        if let Ok(stats) = blocking(move || {
            c.clear_all();
            c.stats()
        })
        .await
        {
            global::<CacheStatsState>().set(CacheStatsState(stats));
            notices().notify_ok(i18n::t(locale(), "NoticeCacheAllCleared"));
        }
    });
}

pub fn open_cache_root() {
    let dir = crate::cache::global()
        .map(|c| c.cache_root().to_path_buf())
        .unwrap_or_else(crate::paths::default_cache_root_dir);
    let _ = std::fs::create_dir_all(&dir);
    let _ = bento::shell::open_directory(&dir);
}

pub fn speed_test_results() -> Vec<NodeSpeedResult> {
    global::<SpeedTestResultsState>().get().0
}
pub fn speed_test_running() -> bool {
    global::<SpeedTestRunningState>().get().0
}

pub fn run_speed_test() {
    if global::<SpeedTestRunningState>().get_untracked().0 {
        return;
    }
    let cfg = global::<SettingsState>().get_untracked().0;
    global::<SpeedTestRunningState>().set(SpeedTestRunningState(true));
    spawn_root(async move {
        let res = blocking(move || source::test_all_nodes(&cfg)).await;
        if let Ok(list) = res {
            // Auto-select the fastest healthy API host so ordinary users never need manual config
            let best_api = list
                .iter()
                .filter(|r| r.latency_ms.is_some() && source::PRESET_API_HOSTS.contains(&r.host.as_str()))
                .min_by_key(|r| r.latency_ms.unwrap_or(u64::MAX))
                .or_else(|| {
                    list.iter()
                        .filter(|r| r.latency_ms.is_some())
                        .min_by_key(|r| r.latency_ms.unwrap_or(u64::MAX))
                })
                .cloned();

            global::<SpeedTestResultsState>().set(SpeedTestResultsState(list));

            let is_zh = locale() == Locale::ZhCn;
            if let Some(best) = best_api {
                let ms = best.latency_ms.unwrap_or(0);
                let best_host = best.host.clone();
                if source::PRESET_API_HOSTS.contains(&best_host.as_str()) {
                    update_settings(|s| s.api_host = best_host.clone());
                }
                notices().notify_ok(if is_zh {
                    format!("已自动优选最快线路：{best_host} ({ms} ms)")
                } else {
                    format!("Switched to fastest node: {best_host} ({ms} ms)")
                });
            } else {
                notices().notify_bad(if is_zh {
                    "暂无可用节点，请尝试切换国内/海外线路或开启代理"
                } else {
                    "No reachable nodes; try switching region or enabling a proxy"
                });
            }
        }
        global::<SpeedTestRunningState>().set(SpeedTestRunningState(false));
    });
}
