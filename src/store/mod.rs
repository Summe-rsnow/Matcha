//! Centralized reactive store for Matcha (all `Signal`s strictly private).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};

use bento::shell::{open_directory, NoticeCenter, ThemeMode};
use bento::updater::{check_latest_release, UpdateStatus};
use bento::{set_bento_locale, AppMeta, BentoLocale};
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;
use parking_lot::Mutex;
use redb::Database;

use crate::db::models::{
    AppSettings, AudienceType, BookshelfItem, CachedWorkMeta, ChapterItem, ContentType,
    DownloadStatus, DownloadTask, FilterOptions, FitMode, HistoryItem, HomeFeed, NodeSpeedResult,
    PageLayout, PagedWorks, ProxyMode, RankDateType, ReadingMode, WorkDetail,
};
use crate::db::{self, operations};
use crate::downloader;
use crate::i18n::{self, Locale};
use crate::image_loader;
use crate::novel::{NovelBlock, NovelColumns, NovelPageMode, NovelThemePreset};
use crate::source;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Route {
    #[default]
    Discover,
    Category,
    Rank,
    Bookshelf,
    Downloads,
    History,
    Search,
    Detail {
        content_type: ContentType,
        path_word: String,
    },
    MangaReader {
        path_word: String,
        chapter_id: String,
    },
    NovelReader {
        path_word: String,
        volume_id: String,
    },
    Settings,
}

#[derive(Clone, Default)]
struct DbHandle(Option<Arc<Mutex<Database>>>);
impl PartialEq for DbHandle {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShelfFilter {
    #[default]
    All,
    Manga,
    Novel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DownloadFilter {
    #[default]
    All,
    Active,
    Completed,
    Failed,
}

#[derive(Default, Clone, PartialEq)]
struct RootOwnerState(Option<Owner>);
#[derive(Default, Clone, PartialEq)]
struct RouteState(Route);
#[derive(Default, Clone, PartialEq)]
struct PrevRouteState(Route);
#[derive(Default, Clone, PartialEq)]
struct PrevContentTypeState(ContentType);
#[derive(Default, Clone, PartialEq)]
struct ContentTypeState(ContentType);
#[derive(Clone, PartialEq)]
struct MobileBottomBarVisibleState(bool);
impl Default for MobileBottomBarVisibleState {
    fn default() -> Self {
        Self(true)
    }
}
#[derive(Default, Clone, PartialEq)]
struct ShelfFilterState(ShelfFilter);
#[derive(Default, Clone, PartialEq)]
struct DownloadFilterState(DownloadFilter);
#[derive(Default, Clone, PartialEq)]
struct DiscoverBannerIdxState(usize);
#[derive(Default, Clone, PartialEq)]
struct CatThemesExpandedState(bool);
#[derive(Default, Clone, PartialEq)]
struct SettingsState(AppSettings);
#[derive(Default, Clone, PartialEq)]
struct LocaleState(Locale);
#[derive(Default, Clone, PartialEq)]
struct AboutOpenState(bool);
#[derive(Default, Clone, PartialEq)]
struct UpdateState(UpdateStatus);

// Discover
#[derive(Default, Clone, PartialEq)]
struct DiscoverFeedState(Option<HomeFeed>);
#[derive(Default, Clone, PartialEq)]
struct DiscoverLoadingState(bool);
#[derive(Default, Clone, PartialEq)]
struct DiscoverErrorState(Option<String>);

// Category
#[derive(Default, Clone, PartialEq)]
struct FilterOptsState(FilterOptions);
#[derive(Default, Clone, PartialEq)]
struct CatThemeState(String);
#[derive(Default, Clone, PartialEq)]
struct CatRegionState(String);
#[derive(Clone, PartialEq)]
struct CatOrderingState(String);
impl Default for CatOrderingState {
    fn default() -> Self {
        Self("-popular".to_owned())
    }
}
#[derive(Default, Clone, PartialEq)]
struct CatWorksState(PagedWorks);
#[derive(Default, Clone, PartialEq)]
struct CatLoadingState(bool);

// Rank
#[derive(Default, Clone, PartialEq)]
struct RankDateState(RankDateType);
#[derive(Default, Clone, PartialEq)]
struct RankAudienceState(AudienceType);
#[derive(Default, Clone, PartialEq)]
struct RankWorksState(PagedWorks);
#[derive(Default, Clone, PartialEq)]
struct RankLoadingState(bool);

// Search
#[derive(Default, Clone, PartialEq)]
struct SearchQueryState(String);
#[derive(Default, Clone, PartialEq)]
struct SearchWorksState(PagedWorks);
#[derive(Default, Clone, PartialEq)]
struct SearchLoadingState(bool);

// Bookshelf, Downloads & History
#[derive(Default, Clone, PartialEq)]
struct BookshelfState(Vec<BookshelfItem>);
#[derive(Default, Clone, PartialEq)]
struct BookshelfCheckingState(bool);
#[derive(Default, Clone, PartialEq)]
struct DownloadsState(Vec<DownloadTask>);
#[derive(Default, Clone, PartialEq)]
struct HistoryState(Vec<HistoryItem>);

// Detail
#[derive(Default, Clone, PartialEq)]
struct DetailState(Option<WorkDetail>);
#[derive(Default, Clone, PartialEq)]
struct DetailGroupState(String);
#[derive(Default, Clone, PartialEq)]
struct DetailChaptersState(Vec<ChapterItem>);
#[derive(Default, Clone, PartialEq)]
struct DetailLoadingState(bool);
#[derive(Default, Clone, PartialEq)]
struct DetailErrorState(Option<String>);

// Readers
#[derive(Default, Clone, PartialEq)]
struct ReaderWorkTitleState(String);
#[derive(Default, Clone, PartialEq)]
struct ReaderWorkCoverState(String);
#[derive(Default, Clone, PartialEq)]
struct ReaderPathWordState(String);
#[derive(Default, Clone, PartialEq)]
struct ReaderReturnRouteState(Option<Route>);
#[derive(Default, Clone, PartialEq)]
struct ReaderChapterIdState(String);
#[derive(Default, Clone, PartialEq)]
struct ReaderChaptersState(Vec<ChapterItem>);
#[derive(Default, Clone, PartialEq)]
struct ReaderChapterIdxState(usize);
#[derive(Default, Clone, PartialEq)]
struct ReaderLoadingState(bool);
#[derive(Default, Clone, PartialEq)]
struct ReaderErrorState(Option<String>);
#[derive(Default, Clone, PartialEq)]
struct ReaderHudState(bool);
#[derive(Default, Clone, PartialEq)]
struct ReaderCpOpenState(bool);
#[derive(Default, Clone, PartialEq)]
struct ReaderQsOpenState(bool);
#[derive(Default, Clone, PartialEq)]
struct MangaPagesState(Vec<String>);
#[derive(Default, Clone, PartialEq)]
struct MangaPageIdxState(usize);
#[derive(Clone, PartialEq)]
struct MangaZoomState(f32);
impl Default for MangaZoomState {
    fn default() -> Self {
        Self(1.0)
    }
}
#[derive(Default, Clone, PartialEq)]
struct NovelBlocksState(Vec<NovelBlock>);
#[derive(Default, Clone, PartialEq)]
struct NovelOffsetState(usize);

// Network speed test
#[derive(Default, Clone, PartialEq)]
struct SpeedTestResultsState(Vec<NodeSpeedResult>);
#[derive(Default, Clone, PartialEq)]
struct SpeedTestRunningState(bool);

// Cache management stats
#[derive(Default, Clone, PartialEq)]
struct CacheStatsState(crate::cache::CacheStats);
#[derive(Default, Clone, PartialEq)]
struct CacheRebuildBusyState(bool);
#[derive(Default, Clone, PartialEq)]
struct DownloadPausedState(bool);

// Remote Image cache signal
#[derive(Default, Clone, PartialEq)]
struct ImageCacheState(HashMap<String, ImageSrc>);

const SINGLE_PAGE_PREFETCH_AHEAD: usize = 4;
const DOUBLE_PAGE_PREFETCH_AHEAD: usize = 8;

#[derive(Default, Clone)]
struct CategoryCacheEntry {
    filter_options: FilterOptions,
    theme: String,
    region: String,
    ordering: String,
    works: PagedWorks,
}

#[derive(Default, Clone)]
struct SearchCacheEntry {
    query: String,
    works: PagedWorks,
}

#[derive(Default)]
struct ContentCache {
    discover: HashMap<ContentType, HomeFeed>,
    category: HashMap<ContentType, CategoryCacheEntry>,
    rank: HashMap<ContentType, PagedWorks>,
    search: HashMap<ContentType, SearchCacheEntry>,
}

static CONTENT_CACHE: LazyLock<Mutex<ContentCache>> =
    LazyLock::new(|| Mutex::new(ContentCache::default()));
static DISCOVER_REQ_SEQ: AtomicU64 = AtomicU64::new(0);
static CAT_REQ_SEQ: AtomicU64 = AtomicU64::new(0);
static RANK_REQ_SEQ: AtomicU64 = AtomicU64::new(0);
static SEARCH_REQ_SEQ: AtomicU64 = AtomicU64::new(0);

static IN_FLIGHT_IMAGES: LazyLock<Mutex<HashSet<String>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));
static CHAPTER_PAGES_CACHE: LazyLock<Mutex<HashMap<(String, String), Vec<String>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static IN_FLIGHT_CHAPTER_PAGES: LazyLock<Mutex<HashSet<(String, String)>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));
static ACTIVE_DOWNLOAD_WORKERS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);
static DOWNLOAD_SESSION_COMPLETED: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);
static DOWNLOAD_SESSION_FAILED: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);
const STOP_NONE: u8 = 0;
const STOP_PAUSE: u8 = 1;
const STOP_CANCEL: u8 = 2;
const STOP_DELETE: u8 = 3;

#[derive(Clone)]
struct DownloadTaskControl {
    cancel: Arc<AtomicBool>,
    reason: Arc<std::sync::atomic::AtomicU8>,
}

impl DownloadTaskControl {
    fn new() -> Self {
        Self {
            cancel: Arc::new(AtomicBool::new(false)),
            reason: Arc::new(std::sync::atomic::AtomicU8::new(STOP_NONE)),
        }
    }

    fn signal_stop(&self, stop_reason: u8) {
        // Higher-severity reasons (Delete > Cancel > Pause) take precedence.
        let _ = self.reason.fetch_max(stop_reason, Ordering::AcqRel);
        self.cancel.store(true, Ordering::Release);
    }

    fn stop_reason(&self) -> u8 {
        self.reason.load(Ordering::Acquire)
    }

    fn is_deleted(&self) -> bool {
        self.stop_reason() == STOP_DELETE
    }
}

static DOWNLOAD_PAUSED: AtomicBool = AtomicBool::new(false);
static DOWNLOAD_CANCEL_FLAGS: LazyLock<Mutex<HashMap<String, DownloadTaskControl>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static UI_IMAGE_CACHE_ORDER: LazyLock<Mutex<std::collections::VecDeque<String>>> =
    LazyLock::new(|| Mutex::new(std::collections::VecDeque::new()));
const MAX_UI_IMAGE_CACHE_ENTRIES: usize = 200;

fn insert_ui_image_cache(url: String, src: ImageSrc) {
    let mut evicted: Vec<String> = Vec::new();
    {
        let mut order = UI_IMAGE_CACHE_ORDER.lock();
        if !order.iter().any(|k| k == &url) {
            order.push_back(url.clone());
        }
        while order.len() > MAX_UI_IMAGE_CACHE_ENTRIES {
            if let Some(old) = order.pop_front()
                && old != url
            {
                evicted.push(old);
            }
        }
    }
    global::<ImageCacheState>().update(|m| {
        for old in evicted {
            m.0.remove(&old);
        }
        m.0.insert(url, src);
    });
}
static SCROLL_OFFSETS: LazyLock<Mutex<HashMap<String, f32>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn mobile_bottom_bar_visible() -> bool {
    global::<MobileBottomBarVisibleState>().get().0
}

pub fn set_mobile_bottom_bar_visible(visible: bool) {
    let sig = global::<MobileBottomBarVisibleState>();
    if sig.get_untracked().0 != visible {
        sig.set(MobileBottomBarVisibleState(visible));
    }
}

pub fn scroll_offset(key: &str) -> f32 {
    SCROLL_OFFSETS.lock().get(key).copied().unwrap_or(0.0)
}

pub fn set_scroll_offset(key: &str, y: f32) {
    let clamped = y.max(0.0);
    let prev = {
        let mut map = SCROLL_OFFSETS.lock();
        map.insert(key.to_owned(), clamped)
    };
    if !key.starts_with("detail:") {
        if clamped <= 14.0 {
            set_mobile_bottom_bar_visible(true);
        } else if let Some(prev_y) = prev {
            if clamped > prev_y + 10.0 {
                set_mobile_bottom_bar_visible(false);
            } else if clamped + 10.0 < prev_y {
                set_mobile_bottom_bar_visible(true);
            }
        }
    }
}

pub fn shelf_filter() -> ShelfFilter {
    global::<ShelfFilterState>().get().0
}
pub fn set_shelf_filter(f: ShelfFilter) {
    global::<ShelfFilterState>().set(ShelfFilterState(f));
}
pub fn download_filter() -> DownloadFilter {
    global::<DownloadFilterState>().get().0
}
pub fn set_download_filter(f: DownloadFilter) {
    global::<DownloadFilterState>().set(DownloadFilterState(f));
}
pub fn discover_banner_idx() -> usize {
    global::<DiscoverBannerIdxState>().get().0
}
pub fn set_discover_banner_idx(idx: usize) {
    global::<DiscoverBannerIdxState>().set(DiscoverBannerIdxState(idx));
}
pub fn cat_themes_expanded() -> bool {
    global::<CatThemesExpandedState>().get().0
}
pub fn set_cat_themes_expanded(expanded: bool) {
    global::<CatThemesExpandedState>().set(CatThemesExpandedState(expanded));
}

fn root_owner() -> Owner {
    global::<RootOwnerState>()
        .get_untracked()
        .0
        .expect("Matcha store not initialized")
}

fn spawn_root<T: 'static>(fut: impl std::future::Future<Output = T> + 'static) {
    let _ = root_owner().run(|| spawn(fut));
}

static PROCESS_DEFAULT_DB: LazyLock<Mutex<Option<Arc<Mutex<Database>>>>> =
    LazyLock::new(|| Mutex::new(None));

fn current_db() -> Option<Arc<Mutex<Database>>> {
    global::<DbHandle>().get_untracked().0
}

pub fn notices() -> NoticeCenter {
    NoticeCenter::global()
}

pub fn init_with_db_path(db_path: Option<PathBuf>, auto_fetch: bool) {
    global::<RootOwnerState>().set(RootOwnerState(Some(Owner::current())));
    // Guard against Android Activity recreate / hot-restart re-opening an already locked redb file.
    if db_path.is_none() && current_db().is_some() {
        return;
    }
    let cache_root = crate::paths::cache_root_for_db(db_path.as_deref());
    let opened: Result<Arc<Mutex<Database>>, String> = match db_path {
        Some(p) => db::open_at(&p).map(|d| Arc::new(Mutex::new(d))),
        None => {
            // Reuse the process-global DB handle if Android recreated the Activity/Engine
            // while keeping the process alive (prevents redb "Database already open" lock error).
            let mut slot = PROCESS_DEFAULT_DB.lock();
            if let Some(existing) = slot.as_ref() {
                Ok(Arc::clone(existing))
            } else {
                db::open_default().map(|d| {
                    let arc = Arc::new(Mutex::new(d));
                    *slot = Some(Arc::clone(&arc));
                    arc
                })
            }
        }
    };
    match opened {
        Ok(arc) => {
            let (loaded_settings, loc, shelf, shelf_covers, hist, dls) = {
                let database = arc.lock();
                let loaded_settings = operations::get_settings(&database).unwrap_or_default();
                let loc = Locale::from_code(&loaded_settings.language);
                let shelf = operations::get_bookshelf(&database).unwrap_or_default();
                let shelf_covers: Vec<String> = shelf.iter().map(|s| s.cover.clone()).collect();
                let hist = operations::get_history(&database).unwrap_or_default();
                let mut dls = operations::get_downloads(&database).unwrap_or_default();
                for t in &mut dls {
                    if matches!(t.status, DownloadStatus::Downloading | DownloadStatus::Queued) {
                        t.status = DownloadStatus::Cancelled;
                        t.error = Some("Interrupted".to_owned());
                        let _ = operations::upsert_download(&database, t);
                    }
                }
                (loaded_settings, loc, shelf, shelf_covers, hist, dls)
            };
            let init_cache = crate::cache::init_global(cache_root).ok();
            let init_stats = init_cache.as_ref().map(|c| c.stats()).unwrap_or_default();
            batch(|| {
                global::<DbHandle>().set(DbHandle(Some(arc)));
                global::<SettingsState>().set(SettingsState(loaded_settings.clone()));
                global::<LocaleState>().set(LocaleState(loc));
                set_bento_locale(BentoLocale::from_code(loc.as_code()));
                global::<BookshelfState>().set(BookshelfState(shelf));
                global::<DownloadsState>().set(DownloadsState(dls));
                global::<HistoryState>().set(HistoryState(hist));
                global::<ReaderHudState>().set(ReaderHudState(true));
                global::<CacheStatsState>().set(CacheStatsState(init_stats));
            });
            loaded_settings.theme.apply();
            let _ = bento::theme_accent::apply_accent_theme(
                crate::MATCHA_THEME_JSON,
                &loaded_settings.accent_color,
            );
            if let Some(cache_arc) = init_cache {
                spawn_root(async move {
                    let res = blocking(move || {
                        let report = cache_arc.run_startup_maintenance(&shelf_covers);
                        log::info!(
                            "Cache startup maintenance: migrated_pinned={}, expired_api={}, orphans={}, dead_links={}",
                            report.migrated_pinned,
                            report.purged_expired_api,
                            report.removed_orphan_files,
                            report.removed_dead_entries
                        );
                        cache_arc.stats()
                    })
                    .await;
                    if let Ok(stats) = res {
                        global::<CacheStatsState>().set(CacheStatsState(stats));
                    }
                });
            }
            if auto_fetch {
                load_discover();
            }
        }
        Err(err) => {
            log::error!("Matcha db init failed: {err}");
            notices().notify_bad(err);
        }
    }
}

pub fn load() {
    init_with_db_path(None, true);
}

fn update_settings(f: impl FnOnce(&mut AppSettings)) {
    let mut next = global::<SettingsState>().get_untracked().0;
    f(&mut next);
    global::<SettingsState>().set(SettingsState(next.clone()));
    if let Some(db_arc) = current_db() {
        let _ = operations::save_settings(&db_arc.lock(), &next);
    }
}

// ── Core Getters & Navigation ────────────────────────────────────────────────

pub fn route() -> Route {
    global::<RouteState>().get().0
}

/// Returns the underlying top-level tab route (stays on the originating tab while viewing Detail).
pub fn active_tab_route() -> Route {
    let cur = global::<RouteState>().get().0;
    match cur {
        Route::Detail { .. } | Route::MangaReader { .. } | Route::NovelReader { .. } => {
            global::<PrevRouteState>().get().0
        }
        other => other,
    }
}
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
    CAT_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
    RANK_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
    SEARCH_REQ_SEQ.fetch_add(1, Ordering::Relaxed);

    // Restore target content type's cached state immediately (or clear so loading shows right away)
    let cur_query = global::<SearchQueryState>().get_untracked().0;
    let (cached_discover, cached_cat, cached_rank, cached_search) = {
        let cache = CONTENT_CACHE.lock();
        let d = cache.discover.get(&ct).cloned();
        let c = cache.category.get(&ct).cloned();
        let r = cache.rank.get(&ct).cloned();
        let s = cache
            .search
            .get(&ct)
            .filter(|entry| entry.query == cur_query)
            .map(|entry| entry.works.clone());
        (d, c, r, s)
    };

    let has_discover = cached_discover.is_some();
    let has_cat = cached_cat
        .as_ref()
        .is_some_and(|c| !c.filter_options.themes.is_empty());
    let has_rank = cached_rank.as_ref().is_some_and(|r| !r.items.is_empty());
    let has_search = cached_search.as_ref().is_some_and(|s| !s.items.is_empty());

    let cat_entry = cached_cat.unwrap_or_else(|| CategoryCacheEntry {
        ordering: "-popular".to_owned(),
        ..Default::default()
    });

    batch(|| {
        global::<ContentTypeState>().set(ContentTypeState(ct));
        global::<DiscoverFeedState>().set(DiscoverFeedState(cached_discover));
        global::<DiscoverErrorState>().set(DiscoverErrorState(None));
        global::<DiscoverLoadingState>().set(DiscoverLoadingState(false));

        global::<FilterOptsState>().set(FilterOptsState(cat_entry.filter_options));
        global::<CatThemeState>().set(CatThemeState(cat_entry.theme));
        global::<CatRegionState>().set(CatRegionState(cat_entry.region));
        global::<CatOrderingState>().set(CatOrderingState(cat_entry.ordering));
        global::<CatWorksState>().set(CatWorksState(cat_entry.works));
        global::<CatLoadingState>().set(CatLoadingState(false));

        global::<RankWorksState>().set(RankWorksState(cached_rank.unwrap_or_default()));
        global::<RankLoadingState>().set(RankLoadingState(false));

        global::<SearchWorksState>().set(SearchWorksState(cached_search.unwrap_or_default()));
        global::<SearchLoadingState>().set(SearchLoadingState(false));
    });

    match global::<RouteState>().get_untracked().0 {
        Route::Discover => {
            if !has_discover {
                load_discover();
            }
        }
        Route::Category => {
            if !has_cat {
                load_category_options_and_works();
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

pub fn navigate(next: Route) {
    set_mobile_bottom_bar_visible(true);
    let cur = global::<RouteState>().get_untracked().0;
    if matches!(
        cur,
        Route::Discover
            | Route::Category
            | Route::Rank
            | Route::Bookshelf
            | Route::Downloads
            | Route::History
            | Route::Search
    ) && matches!(next, Route::Detail { .. })
    {
        let cur_ct = global::<ContentTypeState>().get_untracked().0;
        batch(|| {
            global::<PrevRouteState>().set(PrevRouteState(cur));
            global::<PrevContentTypeState>().set(PrevContentTypeState(cur_ct));
        });
    }
    global::<RouteState>().set(RouteState(next.clone()));
    match next {
        Route::Discover => {
            if global::<DiscoverFeedState>().get_untracked().0.is_none() {
                load_discover();
            }
        }
        Route::Category => {
            if global::<FilterOptsState>().get_untracked().0.themes.is_empty() {
                load_category_options_and_works();
            }
        }
        Route::Rank => {
            if global::<RankWorksState>().get_untracked().0.items.is_empty() {
                load_ranks(false);
            }
        }
        _ => {}
    }
}

pub fn go_back_from_detail() {
    let prev = global::<PrevRouteState>().get_untracked().0;
    let prev_ct = global::<PrevContentTypeState>().get_untracked().0;
    if global::<ContentTypeState>().get_untracked().0 != prev_ct {
        set_content_type(prev_ct);
    }
    navigate(prev);
}

pub fn go_back_from_reader() {
    let return_route = global::<ReaderReturnRouteState>().get_untracked().0;
    let target = if let Some(prev) = return_route {
        prev
    } else if let Some(d) = global::<DetailState>().get_untracked().0 {
        Route::Detail {
            content_type: d.content_type,
            path_word: d.path_word,
        }
    } else {
        Route::Discover
    };
    batch(|| {
        global::<ReaderReturnRouteState>().set(ReaderReturnRouteState(None));
        global::<ReaderChapterIdState>().set(ReaderChapterIdState(String::new()));
        global::<ReaderLoadingState>().set(ReaderLoadingState(false));
        global::<ReaderErrorState>().set(ReaderErrorState(None));
        global::<ReaderCpOpenState>().set(ReaderCpOpenState(false));
        global::<ReaderQsOpenState>().set(ReaderQsOpenState(false));
        global::<ReaderHudState>().set(ReaderHudState(true));
        global::<RouteState>().set(RouteState(target));
    });
}

// ── Remote Images ────────────────────────────────────────────────────────────

pub fn image_src_for(url: &str) -> Option<ImageSrc> {
    global::<ImageCacheState>().with(|m| m.0.get(url).cloned())
}

pub fn request_image(url: &str) {
    request_image_with_kind(url, image_loader::CacheImageKind::Cover);
}

pub fn request_content_image(url: &str) {
    request_image_with_kind(url, image_loader::CacheImageKind::Content);
}

fn request_image_with_kind(url: &str, kind: image_loader::CacheImageKind) {
    if url.trim().is_empty() {
        return;
    }
    if global::<ImageCacheState>().with_untracked(|m| m.0.contains_key(url)) {
        return;
    }
    {
        let mut inflight = IN_FLIGHT_IMAGES.lock();
        if !inflight.insert(url.to_owned()) {
            return;
        }
    }
    let u = url.to_owned();
    let cfg = global::<SettingsState>().get_untracked().0;
    spawn_root(async move {
        let u_bg = u.clone();
        let res = blocking(move || image_loader::fetch_image_src_with_kind(&cfg, &u_bg, kind)).await;
        IN_FLIGHT_IMAGES.lock().remove(&u);
        if let Ok(Ok(src)) = res {
            insert_ui_image_cache(u, src);
        }
    });
}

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

// ── Bookshelf & Update Checker ───────────────────────────────────────────────

pub fn bookshelf() -> Vec<BookshelfItem> {
    global::<BookshelfState>().get().0
}
pub fn bookshelf_checking() -> bool {
    global::<BookshelfCheckingState>().get().0
}
pub fn bookshelf_update_count() -> usize {
    global::<BookshelfState>().with(|b| b.0.iter().filter(|x| x.has_update).count())
}
pub fn is_in_bookshelf(ct: ContentType, path_word: &str) -> bool {
    global::<BookshelfState>()
        .with(|b| b.0.iter().any(|x| x.content_type == ct && x.path_word == path_word))
}

fn reload_shelf_and_history() {
    if let Some(db_arc) = current_db() {
        let g = db_arc.lock();
        let shelf = operations::get_bookshelf(&g).unwrap_or_default();
        let hist = operations::get_history(&g).unwrap_or_default();
        batch(|| {
            global::<BookshelfState>().set(BookshelfState(shelf));
            global::<HistoryState>().set(HistoryState(hist));
        });
    }
}

fn pin_cover_image(url: String, force_refresh: bool) {
    if url.trim().is_empty() {
        return;
    }
    let cfg = global::<SettingsState>().get_untracked().0;
    spawn_root(async move {
        let u_bg = url.clone();
        let res =
            blocking(move || image_loader::cache_cover_to_disk(&cfg, &u_bg, force_refresh)).await;
        if let Ok(Ok(src)) = res {
            global::<ImageCacheState>().update(|m| {
                m.0.insert(url, src);
            });
        }
    });
}

pub fn toggle_bookshelf_for_detail() {
    let Some(detail) = global::<DetailState>().get_untracked().0 else {
        return;
    };
    let Some(db_arc) = current_db() else {
        return;
    };
    let loc = locale();
    if is_in_bookshelf(detail.content_type, &detail.path_word) {
        {
            let g = db_arc.lock();
            let _ = operations::remove_bookshelf(&g, detail.content_type, &detail.path_word);
            let _ = operations::remove_shelf_meta(&g, detail.content_type, &detail.path_word);
        }
        image_loader::remove_cached_cover(&detail.cover);
        reload_shelf_and_history();
        notices().notify_info(i18n::t(loc, "NoticeRemovedShelf"));
    } else {
        let cover_url = detail.cover.clone();
        let default_group = {
            let cur = global::<DetailGroupState>().get_untracked().0;
            if cur.is_empty() {
                detail
                    .groups
                    .first()
                    .map(|g| g.path_word.clone())
                    .unwrap_or_else(|| "default".to_owned())
            } else {
                cur
            }
        };
        let chapters = global::<DetailChaptersState>().get_untracked().0;
        let now = chrono::Utc::now().to_rfc3339();
        let item = BookshelfItem {
            content_type: detail.content_type,
            path_word: detail.path_word.clone(),
            title: detail.title.clone(),
            cover: cover_url.clone(),
            authors: detail.authors.iter().map(|a| a.name.clone()).collect(),
            status_display: detail.status_display.clone(),
            last_known_chapter_id: detail.last_chapter_id.clone(),
            last_known_chapter_name: detail.last_chapter_name.clone(),
            has_update: false,
            added_at: now.clone(),
        };
        let meta = CachedWorkMeta {
            detail,
            default_group,
            chapters,
            cached_at: now,
        };
        {
            let g = db_arc.lock();
            let _ = operations::upsert_bookshelf(&g, &item);
            let _ = operations::upsert_shelf_meta(&g, &meta);
        }
        pin_cover_image(cover_url, false);
        reload_shelf_and_history();
        notices().notify_ok(i18n::t(loc, "NoticeAddedShelf"));
    }
}

pub fn toggle_bookshelf_for_summary(work: crate::db::models::WorkSummary) {
    let Some(db_arc) = current_db() else {
        return;
    };
    let loc = locale();
    let ct = work.content_type;
    let pw = work.path_word.clone();
    if is_in_bookshelf(ct, &pw) {
        remove_from_bookshelf(ct, pw);
        notices().notify_info(i18n::t(loc, "NoticeRemovedShelf"));
        return;
    }
    let cover_url = work.cover.clone();
    let item = BookshelfItem {
        content_type: ct,
        path_word: pw.clone(),
        title: work.title,
        cover: cover_url.clone(),
        authors: work.authors,
        status_display: work.status_display,
        last_known_chapter_id: work.last_chapter_id,
        last_known_chapter_name: work.last_chapter_name,
        has_update: false,
        added_at: chrono::Utc::now().to_rfc3339(),
    };
    let _ = operations::upsert_bookshelf(&db_arc.lock(), &item);
    pin_cover_image(cover_url, false);
    reload_shelf_and_history();
    notices().notify_ok(i18n::t(loc, "NoticeAddedShelf"));

    // Background-cache full detail + chapter list so opening from bookshelf is instant
    let cfg = global::<SettingsState>().get_untracked().0;
    spawn_root(async move {
        let pw_bg = pw.clone();
        let res = blocking(move || {
            let detail = source::get_work_detail(&cfg, ct, &pw_bg)?;
            let default_group = detail
                .groups
                .first()
                .map(|g| g.path_word.clone())
                .unwrap_or_else(|| "default".to_owned());
            let chapters =
                source::get_chapters(&cfg, ct, &pw_bg, &default_group).unwrap_or_default();
            Ok::<_, String>((detail, default_group, chapters))
        })
        .await;
        if let Ok(Ok((detail, default_group, chapters))) = res {
            let meta = CachedWorkMeta {
                detail,
                default_group,
                chapters,
                cached_at: chrono::Utc::now().to_rfc3339(),
            };
            let _ = operations::upsert_shelf_meta(&db_arc.lock(), &meta);
        }
    });
}

pub fn remove_from_bookshelf(ct: ContentType, path_word: String) {
    let old_cover = global::<BookshelfState>().with_untracked(|b| {
        b.0.iter()
            .find(|x| x.content_type == ct && x.path_word == path_word)
            .map(|x| x.cover.clone())
    });
    if let Some(db_arc) = current_db() {
        {
            let g = db_arc.lock();
            let _ = operations::remove_bookshelf(&g, ct, &path_word);
            let _ = operations::remove_shelf_meta(&g, ct, &path_word);
        }
        if let Some(cover) = old_cover {
            image_loader::remove_cached_cover(&cover);
        }
        reload_shelf_and_history();
    }
}

pub fn check_bookshelf_updates() {
    if global::<BookshelfCheckingState>().get_untracked().0 {
        return;
    }
    let items = global::<BookshelfState>().get_untracked().0;
    if items.is_empty() {
        return;
    }
    let cfg = global::<SettingsState>().get_untracked().0;
    let Some(db_arc) = current_db() else {
        return;
    };
    global::<BookshelfCheckingState>().set(BookshelfCheckingState(true));
    spawn_root(async move {
        let (updated_count, refreshed_covers) = blocking(move || {
            let mut found = 0usize;
            let mut covers: Vec<(String, ImageSrc)> = Vec::new();
            for mut item in items {
                if let Ok(detail_out) =
                    source::get_work_detail_cached(&cfg, item.content_type, &item.path_word, true)
                {
                    let detail = detail_out.data;
                    let latest_id = detail.last_chapter_id.clone();
                    if latest_id.is_some() && latest_id != item.last_known_chapter_id {
                        item.has_update = true;
                        found += 1;
                    }
                    let old_cover = item.cover.clone();
                    let cover_changed = !detail.cover.is_empty() && detail.cover != old_cover;

                    item.title = detail.title.clone();
                    item.cover = detail.cover.clone();
                    item.authors = detail.authors.iter().map(|a| a.name.clone()).collect();
                    item.status_display = detail.status_display.clone();
                    if latest_id.is_some() {
                        item.last_known_chapter_id = latest_id;
                        item.last_known_chapter_name = detail.last_chapter_name.clone();
                    }

                    let default_group = detail
                        .groups
                        .first()
                        .map(|g| g.path_word.clone())
                        .unwrap_or_else(|| "default".to_owned());
                    let chapters = source::get_chapters_cached(
                        &cfg,
                        item.content_type,
                        &item.path_word,
                        &default_group,
                        true,
                    )
                    .map(|o| o.data)
                    .unwrap_or_default();

                    if cover_changed && !old_cover.is_empty() {
                        image_loader::remove_cached_cover(&old_cover);
                    }
                    if let Ok(src) =
                        image_loader::cache_cover_to_disk(&cfg, &item.cover, cover_changed)
                    {
                        covers.push((item.cover.clone(), src));
                    }

                    let meta = CachedWorkMeta {
                        detail,
                        default_group,
                        chapters,
                        cached_at: chrono::Utc::now().to_rfc3339(),
                    };
                    let g = db_arc.lock();
                    let _ = operations::upsert_bookshelf(&g, &item);
                    let _ = operations::upsert_shelf_meta(&g, &meta);
                }
            }
            (found, covers)
        })
        .await
        .unwrap_or((0, Vec::new()));

        if !refreshed_covers.is_empty() {
            global::<ImageCacheState>().update(|m| {
                for (url, src) in refreshed_covers {
                    m.0.insert(url, src);
                }
            });
        }
        reload_shelf_and_history();
        global::<BookshelfCheckingState>().set(BookshelfCheckingState(false));
        let msg = if locale() == Locale::ZhCn {
            if updated_count > 0 {
                format!("追更完成：发现 {updated_count} 部作品有新章节")
            } else {
                "追更完成：暂无新章节".to_owned()
            }
        } else if updated_count > 0 {
            format!("Found updates for {updated_count} work(s)")
        } else {
            "All shelved works are up to date".to_owned()
        };
        notices().notify_ok(msg);
    });
}

// ── Downloads & Offline Reader Support ───────────────────────────────────────

pub fn downloads() -> Vec<DownloadTask> {
    global::<DownloadsState>().get().0
}

pub fn active_download_count() -> usize {
    global::<DownloadsState>().with(|d| {
        d.0.iter()
            .filter(|t| matches!(t.status, DownloadStatus::Queued | DownloadStatus::Downloading))
            .count()
    })
}

pub fn is_chapter_downloaded(ct: ContentType, path_word: &str, chapter_id: &str) -> bool {
    let key = DownloadTask::task_key(ct, path_word, chapter_id);
    global::<DownloadsState>().with(|d| {
        d.0.iter()
            .any(|t| t.id == key && t.status == DownloadStatus::Completed)
    })
}

pub fn download_dir_display() -> String {
    let cfg = global::<SettingsState>().get().0;
    downloader::resolve_download_dir(&cfg)
        .to_string_lossy()
        .into_owned()
}

pub fn set_download_dir(dir: String) {
    let trimmed = dir.trim().to_owned();
    update_settings(|s| s.download_dir = trimmed);
    notices().notify_ok(i18n::t(locale(), "NoticeDownloadDirSaved"));
}

pub fn open_download_root() {
    let cfg = global::<SettingsState>().get_untracked().0;
    let dir = downloader::resolve_download_dir(&cfg);
    let _ = std::fs::create_dir_all(&dir);
    let _ = open_directory(&dir);
}

pub fn open_download_task_dir(task_id: String) {
    let dir_opt = global::<DownloadsState>().with_untracked(|d| {
        d.0.iter()
            .find(|t| t.id == task_id)
            .map(|t| t.local_dir.clone())
    });
    if let Some(dir) = dir_opt {
        let p = Path::new(&dir);
        if p.exists() {
            let _ = open_directory(p);
            return;
        }
    }
    open_download_root();
}

fn reload_downloads() {
    if let Some(db_arc) = current_db() {
        let list = operations::get_downloads(&db_arc.lock()).unwrap_or_default();
        global::<DownloadsState>().set(DownloadsState(list));
    }
}

fn save_download_task(task: &DownloadTask) {
    if let Some(db_arc) = current_db() {
        let _ = operations::upsert_download(&db_arc.lock(), task);
    }
    reload_downloads();
}

pub fn enqueue_download_chapters(
    ct: ContentType,
    path_word: String,
    work_title: String,
    work_cover: String,
    chapters: Vec<ChapterItem>,
) {
    if chapters.is_empty() {
        return;
    }
    let Some(db_arc) = current_db() else {
        return;
    };
    let mut added = 0usize;
    let now = chrono::Utc::now().to_rfc3339();
    {
        let g = db_arc.lock();
        for ch in chapters {
            let key = DownloadTask::task_key(ct, &path_word, &ch.id);
            if let Ok(Some(existing)) = operations::get_download(&g, ct, &path_word, &ch.id) {
                if matches!(
                    existing.status,
                    DownloadStatus::Queued | DownloadStatus::Downloading | DownloadStatus::Completed
                ) {
                    continue;
                }
            }
            let task = DownloadTask {
                id: key,
                content_type: ct,
                path_word: path_word.clone(),
                work_title: work_title.clone(),
                work_cover: work_cover.clone(),
                chapter_id: ch.id,
                chapter_name: ch.name,
                status: DownloadStatus::Queued,
                progress: 0,
                total: 0,
                local_dir: String::new(),
                local_files: Vec::new(),
                novel_blocks_path: None,
                total_bytes: 0,
                error: None,
                created_at: now.clone(),
                updated_at: now.clone(),
            };
            if operations::upsert_download(&g, &task).is_ok() {
                added += 1;
            }
        }
    }
    reload_downloads();
    if added > 0 {
        let msg = if locale() == Locale::ZhCn {
            format!("已添加 {added} 个章节到下载队列")
        } else {
            format!("Queued {added} chapter(s) for download")
        };
        notices().notify_ok(msg);
        kick_download_worker();
    } else {
        notices().notify_info(i18n::t(locale(), "NoticeAlreadyDownloaded"));
    }
}

pub fn downloads_paused() -> bool {
    global::<DownloadPausedState>().get().0
}

pub fn pause_all_downloads() {
    DOWNLOAD_PAUSED.store(true, Ordering::SeqCst);
    global::<DownloadPausedState>().set(DownloadPausedState(true));
    let controls: Vec<DownloadTaskControl> =
        DOWNLOAD_CANCEL_FLAGS.lock().values().cloned().collect();
    for ctrl in controls {
        ctrl.signal_stop(STOP_PAUSE);
    }
}

pub fn resume_all_downloads() {
    DOWNLOAD_PAUSED.store(false, Ordering::SeqCst);
    global::<DownloadPausedState>().set(DownloadPausedState(false));
    kick_download_worker();
}

pub fn retry_downloads_batch(task_ids: Vec<String>) {
    if task_ids.is_empty() {
        return;
    }
    let Some(db_arc) = current_db() else {
        return;
    };
    let id_set: HashSet<String> = task_ids.into_iter().collect();
    let now = chrono::Utc::now().to_rfc3339();
    let tasks = global::<DownloadsState>().get_untracked().0;
    let mut changed = false;
    {
        let g = db_arc.lock();
        for mut t in tasks {
            if id_set.contains(&t.id)
                && matches!(t.status, DownloadStatus::Failed | DownloadStatus::Cancelled)
            {
                t.status = DownloadStatus::Queued;
                t.progress = 0;
                t.total = 0;
                t.error = None;
                t.updated_at = now.clone();
                if operations::upsert_download(&g, &t).is_ok() {
                    changed = true;
                }
            }
        }
    }
    if changed {
        DOWNLOAD_PAUSED.store(false, Ordering::SeqCst);
        global::<DownloadPausedState>().set(DownloadPausedState(false));
        reload_downloads();
        kick_download_worker();
    }
}

pub fn cancel_downloads_batch(task_ids: Vec<String>) {
    if task_ids.is_empty() {
        return;
    }
    let Some(db_arc) = current_db() else {
        return;
    };
    let id_set: HashSet<String> = task_ids.into_iter().collect();
    {
        let flags = DOWNLOAD_CANCEL_FLAGS.lock();
        for id in &id_set {
            if let Some(ctrl) = flags.get(id) {
                ctrl.signal_stop(STOP_CANCEL);
            }
        }
    }
    let now = chrono::Utc::now().to_rfc3339();
    let tasks = global::<DownloadsState>().get_untracked().0;
    {
        let g = db_arc.lock();
        for mut t in tasks {
            if id_set.contains(&t.id)
                && matches!(t.status, DownloadStatus::Queued | DownloadStatus::Downloading)
            {
                t.status = DownloadStatus::Cancelled;
                t.updated_at = now.clone();
                let _ = operations::upsert_download(&g, &t);
            }
        }
    }
    reload_downloads();
}

pub fn delete_downloads_batch(task_ids: Vec<String>, delete_files: bool) {
    if task_ids.is_empty() {
        return;
    }
    let Some(db_arc) = current_db() else {
        return;
    };
    let id_set: HashSet<String> = task_ids.into_iter().collect();
    {
        let flags = DOWNLOAD_CANCEL_FLAGS.lock();
        for id in &id_set {
            if let Some(ctrl) = flags.get(id) {
                ctrl.signal_stop(STOP_DELETE);
            }
        }
    }
    let tasks = global::<DownloadsState>().get_untracked().0;
    let mut to_delete_files: Vec<DownloadTask> = Vec::new();
    {
        let g = db_arc.lock();
        for t in tasks {
            if id_set.contains(&t.id) {
                let _ = operations::remove_download(&g, &t.id);
                if delete_files {
                    to_delete_files.push(t);
                }
            }
        }
    }
    reload_downloads();
    if !to_delete_files.is_empty() {
        spawn_root(async move {
            let _ = blocking(move || {
                for t in to_delete_files {
                    downloader::delete_task_files(&t);
                }
            })
            .await;
        });
    }
}

pub fn retry_all_failed_downloads() {
    let ids: Vec<String> = global::<DownloadsState>().with_untracked(|d| {
        d.0.iter()
            .filter(|t| matches!(t.status, DownloadStatus::Failed | DownloadStatus::Cancelled))
            .map(|t| t.id.clone())
            .collect()
    });
    retry_downloads_batch(ids);
}

pub fn cancel_download(task_id: String) {
    if let Some(ctrl) = DOWNLOAD_CANCEL_FLAGS.lock().get(&task_id) {
        ctrl.signal_stop(STOP_CANCEL);
    }
    if let Some(mut task) = global::<DownloadsState>()
        .with_untracked(|d| d.0.iter().find(|t| t.id == task_id).cloned())
    {
        if matches!(task.status, DownloadStatus::Queued | DownloadStatus::Downloading) {
            task.status = DownloadStatus::Cancelled;
            task.updated_at = chrono::Utc::now().to_rfc3339();
            save_download_task(&task);
        }
    }
}

pub fn retry_download(task_id: String) {
    if let Some(mut task) = global::<DownloadsState>()
        .with_untracked(|d| d.0.iter().find(|t| t.id == task_id).cloned())
    {
        task.status = DownloadStatus::Queued;
        task.progress = 0;
        task.total = 0;
        task.error = None;
        task.updated_at = chrono::Utc::now().to_rfc3339();
        save_download_task(&task);
        kick_download_worker();
    }
}

pub fn delete_download(task_id: String, delete_files: bool) {
    delete_downloads_batch(vec![task_id], delete_files);
}

pub fn clear_finished_downloads() {
    let Some(db_arc) = current_db() else {
        return;
    };
    let tasks = global::<DownloadsState>().get_untracked().0;
    {
        let g = db_arc.lock();
        for t in tasks {
            if matches!(
                t.status,
                DownloadStatus::Completed | DownloadStatus::Failed | DownloadStatus::Cancelled
            ) {
                let _ = operations::remove_download(&g, &t.id);
            }
        }
    }
    reload_downloads();
}

pub fn open_downloaded_task(task: DownloadTask) {
    let mut chapters: Vec<ChapterItem> = global::<DownloadsState>().with_untracked(|d| {
        d.0.iter()
            .filter(|t| {
                t.content_type == task.content_type
                    && t.path_word == task.path_word
                    && t.status == DownloadStatus::Completed
            })
            .enumerate()
            .map(|(idx, t)| ChapterItem {
                id: t.chapter_id.clone(),
                name: t.chapter_name.clone(),
                index: idx as i64,
                size: t.total as i64,
                group_path_word: "local".to_owned(),
                prev_id: None,
                next_id: None,
                updated_at: t.updated_at.clone(),
            })
            .collect()
    });
    if chapters.is_empty() {
        chapters.push(ChapterItem {
            id: task.chapter_id.clone(),
            name: task.chapter_name.clone(),
            ..Default::default()
        });
    }
    match task.content_type {
        ContentType::Manga => open_manga_reader(
            task.path_word,
            task.work_title,
            task.work_cover,
            chapters,
            task.chapter_id,
            0,
        ),
        ContentType::Novel => open_novel_reader(
            task.path_word,
            task.work_title,
            task.work_cover,
            chapters,
            task.chapter_id,
            0,
        ),
    }
}

fn notify_download_progress(work_title: &str, chapter_name: &str, progress: usize, total: usize) {
    let cfg = global::<SettingsState>().get_untracked().0;
    let active = active_download_count();
    bento::notifications::set_app_badge(active as u32);
    if !cfg.download_notifications {
        return;
    }
    let is_zh = locale() == Locale::ZhCn;
    let title = if is_zh {
        format!("正在下载 ({active} 个任务)")
    } else {
        format!("Downloading ({active} active)")
    };
    let body = if total > 0 {
        format!("{work_title} · {chapter_name} ({progress}/{total})")
    } else {
        format!("{work_title} · {chapter_name}")
    };
    bento::notifications::notify_progress("matcha-download", title, body, false);
}

fn notify_download_batch_finished() {
    bento::notifications::set_app_badge(0);
    let completed = DOWNLOAD_SESSION_COMPLETED.swap(0, Ordering::SeqCst);
    let failed = DOWNLOAD_SESSION_FAILED.swap(0, Ordering::SeqCst);
    if completed == 0 && failed == 0 {
        bento::notifications::dismiss_notification("matcha-download");
        return;
    }
    let cfg = global::<SettingsState>().get_untracked().0;
    if !cfg.download_notifications {
        return;
    }
    let is_zh = locale() == Locale::ZhCn;
    let (title, body) = if failed == 0 {
        if is_zh {
            ("下载完成".to_owned(), format!("已完成 {completed} 个下载任务"))
        } else {
            ("Downloads Complete".to_owned(), format!("Completed {completed} download(s)"))
        }
    } else if is_zh {
        (
            "下载结束（含失败任务）".to_owned(),
            format!("完成 {completed} 个，失败 {failed} 个"),
        )
    } else {
        (
            "Downloads Finished with Errors".to_owned(),
            format!("{completed} completed, {failed} failed"),
        )
    };
    bento::notifications::notify("matcha-download", title, body, false);
}

fn kick_download_worker() {
    if DOWNLOAD_PAUSED.load(Ordering::SeqCst) {
        return;
    }
    let max_workers = global::<SettingsState>()
        .get_untracked()
        .0
        .download_chapter_concurrency
        .clamp(1, 6) as usize;

    loop {
        if DOWNLOAD_PAUSED.load(Ordering::SeqCst) {
            break;
        }
        let running = ACTIVE_DOWNLOAD_WORKERS.load(Ordering::SeqCst);
        if running >= max_workers {
            break;
        }
        let next_task = global::<DownloadsState>().with_untracked(|d| {
            d.0.iter()
                .find(|t| t.status == DownloadStatus::Queued)
                .cloned()
        });
        let Some(mut task) = next_task else {
            break;
        };

        ACTIVE_DOWNLOAD_WORKERS.fetch_add(1, Ordering::SeqCst);
        let ctrl = DownloadTaskControl::new();
        let cancel = Arc::clone(&ctrl.cancel);
        DOWNLOAD_CANCEL_FLAGS
            .lock()
            .insert(task.id.clone(), ctrl.clone());

        task.status = DownloadStatus::Downloading;
        task.error = None;
        task.updated_at = chrono::Utc::now().to_rfc3339();
        save_download_task(&task);
        notify_download_progress(&task.work_title, &task.chapter_name, task.progress, task.total);

        spawn_root(async move {
            let cfg = global::<SettingsState>().get_untracked().0;
            let result = match task.content_type {
                ContentType::Manga => run_manga_download_task(&cfg, &mut task, &ctrl).await,
                ContentType::Novel => run_novel_download_task(&cfg, &mut task, &ctrl).await,
            };

            DOWNLOAD_CANCEL_FLAGS.lock().remove(&task.id);

            let stop_reason = ctrl.stop_reason();
            if stop_reason == STOP_DELETE {
                // Task was deleted while in-flight; do not resurrect it in DB.
                let task_cleanup = task.clone();
                let _ = blocking(move || downloader::delete_task_files(&task_cleanup)).await;
            } else {
                match result {
                    Ok(()) => {
                        task.status = DownloadStatus::Completed;
                        task.error = None;
                        let files_for_size = task.local_files.clone();
                        let blocks_for_size = task.novel_blocks_path.clone();
                        let total_bytes = blocking(move || {
                            let mut sum = 0u64;
                            for f in &files_for_size {
                                if let Ok(m) = std::fs::metadata(f) {
                                    sum = sum.saturating_add(m.len());
                                }
                            }
                            if let Some(bp) = blocks_for_size
                                && let Ok(m) = std::fs::metadata(bp)
                            {
                                sum = sum.saturating_add(m.len());
                            }
                            sum
                        })
                        .await
                        .unwrap_or(0);
                        task.total_bytes = total_bytes;
                        DOWNLOAD_SESSION_COMPLETED.fetch_add(1, Ordering::SeqCst);
                    }
                    Err(e) if cancel.load(Ordering::Acquire) || e == "Cancelled" => {
                        if stop_reason == STOP_PAUSE {
                            task.status = DownloadStatus::Queued;
                            task.error = None;
                        } else {
                            task.status = DownloadStatus::Cancelled;
                            task.error = None;
                        }
                    }
                    Err(e) => {
                        task.status = DownloadStatus::Failed;
                        task.error = Some(e);
                        DOWNLOAD_SESSION_FAILED.fetch_add(1, Ordering::SeqCst);
                    }
                }
                task.updated_at = chrono::Utc::now().to_rfc3339();
                save_download_task(&task);
            }

            let prev = ACTIVE_DOWNLOAD_WORKERS.fetch_sub(1, Ordering::SeqCst);
            let remaining_active = prev.saturating_sub(1);
            let has_queued = !DOWNLOAD_PAUSED.load(Ordering::SeqCst)
                && global::<DownloadsState>()
                    .with_untracked(|d| d.0.iter().any(|t| t.status == DownloadStatus::Queued));
            if has_queued {
                kick_download_worker();
            } else if remaining_active == 0 {
                notify_download_batch_finished();
            }
        });
    }
}

async fn run_manga_download_task(
    cfg: &AppSettings,
    task: &mut DownloadTask,
    ctrl: &DownloadTaskControl,
) -> Result<(), String> {
    let cancel = &ctrl.cancel;
    let cfg_dir = cfg.clone();
    let title = task.work_title.clone();
    let cover = task.work_cover.clone();
    let ch_name = task.chapter_name.clone();
    let chapter_dir = blocking(move || {
        downloader::prepare_manga_chapter_dir(&cfg_dir, &title, &cover, &ch_name)
    })
    .await
    .map_err(|e| e.to_string())??;

    // Fetch chapter page list with up to 3 retries for mobile network hiccups
    let mut page_urls_res = Err("Not started".to_owned());
    for attempt in 0..3 {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled".to_owned());
        }
        let cfg_pages = cfg.clone();
        let pw = task.path_word.clone();
        let cid = task.chapter_id.clone();
        match blocking(move || source::get_manga_chapter_pages(&cfg_pages, &pw, &cid)).await {
            Ok(Ok(urls)) => {
                page_urls_res = Ok(urls);
                break;
            }
            Ok(Err(e)) => page_urls_res = Err(e),
            Err(e) => page_urls_res = Err(e.to_string()),
        }
        if attempt < 2 {
            timer(std::time::Duration::from_millis(800 * (attempt as u64 + 1))).await;
        }
    }
    let page_urls = page_urls_res?;

    if page_urls.is_empty() {
        return Err("Chapter contains no images".to_owned());
    }

    task.local_dir = chapter_dir.to_string_lossy().into_owned();
    task.total = page_urls.len();
    task.progress = 0;
    if !ctrl.is_deleted() {
        save_download_task(task);
    }

    let img_conc = cfg.download_image_concurrency.clamp(1, 6) as usize;
    let indexed: Vec<(usize, String)> = page_urls
        .into_iter()
        .enumerate()
        .map(|(i, u)| (i + 1, u))
        .collect();
    let mut local_files = Vec::with_capacity(indexed.len());

    for chunk in indexed.chunks(img_conc) {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled".to_owned());
        }
        let cfg_b = cfg.clone();
        let dir_b = chapter_dir.clone();
        let chunk_vec = chunk.to_vec();
        let cancel_b = Arc::clone(cancel);
        let batch_files = blocking(move || {
            downloader::download_manga_page_batch(&cfg_b, &dir_b, &chunk_vec, &cancel_b)
        })
        .await
        .map_err(|e| e.to_string())??;
        local_files.extend(batch_files);
        task.progress = local_files.len();
        task.updated_at = chrono::Utc::now().to_rfc3339();
        if !ctrl.is_deleted() {
            save_download_task(task);
        }
        notify_download_progress(&task.work_title, &task.chapter_name, task.progress, task.total);
    }

    task.local_files = local_files;
    Ok(())
}

async fn run_novel_download_task(
    cfg: &AppSettings,
    task: &mut DownloadTask,
    ctrl: &DownloadTaskControl,
) -> Result<(), String> {
    let cancel = &ctrl.cancel;
    let cfg_dir = cfg.clone();
    let title = task.work_title.clone();
    let cover = task.work_cover.clone();
    let work_dir = blocking(move || downloader::prepare_novel_work_dir(&cfg_dir, &title, &cover))
        .await
        .map_err(|e| e.to_string())??;

    let cfg_content = cfg.clone();
    let pw = task.path_word.clone();
    let vid = task.chapter_id.clone();
    let blocks = blocking(move || source::get_novel_volume_content(&cfg_content, &pw, &vid))
        .await
        .map_err(|e| e.to_string())??;

    let illus_total = blocks
        .iter()
        .filter(|b| matches!(b, NovelBlock::Illustration { .. }))
        .count();
    task.local_dir = work_dir.to_string_lossy().into_owned();
    task.total = illus_total + 1;
    task.progress = 0;
    if !ctrl.is_deleted() {
        save_download_task(task);
    }

    let mut local_blocks = Vec::with_capacity(blocks.len());
    let mut illus_idx = 0usize;
    for block in blocks {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled".to_owned());
        }
        match block {
            NovelBlock::Illustration { src, char_offset } => {
                illus_idx += 1;
                let cfg_i = cfg.clone();
                let dir_i = work_dir.clone();
                let vname = task.chapter_name.clone();
                let url_i = src.clone();
                let saved = blocking(move || {
                    downloader::download_novel_illustration(&cfg_i, &dir_i, &vname, illus_idx, &url_i)
                })
                .await
                .ok()
                .and_then(|r| r.ok())
                .unwrap_or(src);
                local_blocks.push(NovelBlock::Illustration {
                    src: saved,
                    char_offset,
                });
                task.progress = illus_idx;
                task.updated_at = chrono::Utc::now().to_rfc3339();
                if !ctrl.is_deleted() {
                    save_download_task(task);
                }
            }
            other => local_blocks.push(other),
        }
    }

    let dir_s = work_dir.clone();
    let vname_s = task.chapter_name.clone();
    let (txt_path, blocks_path) =
        blocking(move || downloader::save_novel_volume_files(&dir_s, &vname_s, &local_blocks))
            .await
            .map_err(|e| e.to_string())??;

    task.local_files = vec![txt_path];
    task.novel_blocks_path = Some(blocks_path);
    task.progress = task.total;
    Ok(())
}

// ── History ──────────────────────────────────────────────────────────────────

pub fn history() -> Vec<HistoryItem> {
    global::<HistoryState>().get().0
}

pub fn history_for(ct: ContentType, path_word: &str) -> Option<HistoryItem> {
    global::<HistoryState>()
        .with(|h| h.0.iter().find(|x| x.content_type == ct && x.path_word == path_word).cloned())
}

pub fn clear_all_history() {
    if let Some(db_arc) = current_db() {
        let _ = operations::clear_history(&db_arc.lock());
        reload_shelf_and_history();
        notices().notify_info(i18n::t(locale(), "NoticeHistoryCleared"));
    }
}

fn record_history(
    ct: ContentType,
    path_word: &str,
    title: &str,
    cover: &str,
    chapter_id: &str,
    chapter_name: &str,
    position: usize,
) {
    let Some(db_arc) = current_db() else {
        return;
    };
    let item = HistoryItem {
        content_type: ct,
        path_word: path_word.to_owned(),
        title: title.to_owned(),
        cover: cover.to_owned(),
        chapter_id: chapter_id.to_owned(),
        chapter_name: chapter_name.to_owned(),
        position,
        updated_at: chrono::Utc::now().to_rfc3339(),
    };
    let g = db_arc.lock();
    let _ = operations::upsert_history(&g, &item);
    // Clear update red dot if user opened this work
    if let Ok(mut shelf) = operations::get_bookshelf(&g) {
        if let Some(s) = shelf.iter_mut().find(|x| x.content_type == ct && x.path_word == path_word && x.has_update) {
            s.has_update = false;
            let _ = operations::upsert_bookshelf(&g, s);
        }
    }
    drop(g);
    reload_shelf_and_history();
}

// ── Detail ───────────────────────────────────────────────────────────────────

pub fn detail() -> Option<WorkDetail> {
    global::<DetailState>().get().0
}
pub fn detail_group() -> String {
    global::<DetailGroupState>().get().0
}
pub fn detail_chapters() -> Vec<ChapterItem> {
    global::<DetailChaptersState>().get().0
}
pub fn detail_loading() -> bool {
    global::<DetailLoadingState>().get().0
}
pub fn detail_error() -> Option<String> {
    global::<DetailErrorState>().get().0
}

/// Opens the reader directly for a work (jumping straight to its last-read chapter/position,
/// or first chapter if unread), bypassing the Detail screen.
/// Uses cached work metadata or local downloads immediately when available; otherwise fetches
/// the chapter list in the background and enters the reader automatically.
pub fn quick_continue_reading(
    ct: ContentType,
    path_word: String,
    title: String,
    cover: String,
) {
    let hist = history_for(ct, &path_word);
    let open_with_chapters = |chapters: Vec<ChapterItem>,
                              detail_opt: Option<(WorkDetail, String)>| {
        if chapters.is_empty() {
            open_detail(ct, path_word.clone());
            return;
        }
        if let Some((detail, default_group)) = detail_opt {
            batch(|| {
                global::<DetailState>().set(DetailState(Some(detail)));
                global::<DetailGroupState>().set(DetailGroupState(default_group));
                global::<DetailChaptersState>().set(DetailChaptersState(chapters.clone()));
            });
        }
        let target_id = hist
            .as_ref()
            .and_then(|h| {
                chapters
                    .iter()
                    .any(|c| c.id == h.chapter_id)
                    .then(|| h.chapter_id.clone())
            })
            .or_else(|| chapters.first().map(|c| c.id.clone()));
        let pos = hist
            .as_ref()
            .filter(|h| target_id.as_deref() == Some(h.chapter_id.as_str()))
            .map(|h| h.position)
            .unwrap_or(0);
        if let Some(cid) = target_id {
            match ct {
                ContentType::Manga => {
                    open_manga_reader(path_word.clone(), title.clone(), cover.clone(), chapters, cid, pos)
                }
                ContentType::Novel => {
                    open_novel_reader(path_word.clone(), title.clone(), cover.clone(), chapters, cid, pos)
                }
            }
        }
    };

    // 1. Try cached work metadata in DB (drop lock BEFORE opening reader to avoid re-entrant deadlock)
    let cached_opt = current_db()
        .and_then(|db_arc| operations::get_shelf_meta(&db_arc.lock(), ct, &path_word).ok())
        .flatten();
    if let Some(cached) = cached_opt {
        if !cached.chapters.is_empty() {
            open_with_chapters(cached.chapters, Some((cached.detail, cached.default_group)));
            return;
        }
    }

    // 2. Try completed offline downloads for this work
    let dl_chapters: Vec<ChapterItem> = global::<DownloadsState>().with_untracked(|d| {
        d.0.iter()
            .filter(|t| {
                t.content_type == ct
                    && t.path_word == path_word
                    && t.status == DownloadStatus::Completed
            })
            .enumerate()
            .map(|(idx, t)| ChapterItem {
                id: t.chapter_id.clone(),
                name: t.chapter_name.clone(),
                index: idx as i64,
                size: t.total as i64,
                group_path_word: "local".to_owned(),
                prev_id: None,
                next_id: None,
                updated_at: t.updated_at.clone(),
            })
            .collect()
    });
    if !dl_chapters.is_empty() {
        open_with_chapters(dl_chapters, None);
        return;
    }

    // 3. Fetch chapters online in background and enter reader directly
    let cfg = global::<SettingsState>().get_untracked().0;
    let is_zh = locale() == Locale::ZhCn;
    notices().notify_info(if is_zh {
        "正在加载章节..."
    } else {
        "Loading chapters..."
    });
    spawn_root(async move {
        let cfg_bg = cfg.clone();
        let pw_bg = path_word.clone();
        let res = blocking(move || -> Result<(WorkDetail, String, Vec<ChapterItem>), String> {
            let detail = source::get_work_detail_cached(&cfg_bg, ct, &pw_bg, false)?.data;
            let default_group = detail
                .groups
                .first()
                .map(|g| g.path_word.clone())
                .unwrap_or_else(|| "default".to_owned());
            let chapters =
                source::get_chapters_cached(&cfg_bg, ct, &pw_bg, &default_group, false)?.data;
            Ok((detail, default_group, chapters))
        })
        .await;

        match res {
            Ok(Ok((detail, default_group, chapters))) if !chapters.is_empty() => {
                if let Some(db_arc) = current_db() {
                    let meta = CachedWorkMeta {
                        detail: detail.clone(),
                        default_group: default_group.clone(),
                        chapters: chapters.clone(),
                        cached_at: chrono::Utc::now().to_rfc3339(),
                    };
                    let _ = operations::upsert_shelf_meta(&db_arc.lock(), &meta);
                }
                let hist2 = history_for(ct, &path_word);
                let target_id = hist2
                    .as_ref()
                    .and_then(|h| {
                        chapters
                            .iter()
                            .any(|c| c.id == h.chapter_id)
                            .then(|| h.chapter_id.clone())
                    })
                    .or_else(|| chapters.first().map(|c| c.id.clone()));
                let pos = hist2
                    .as_ref()
                    .filter(|h| target_id.as_deref() == Some(h.chapter_id.as_str()))
                    .map(|h| h.position)
                    .unwrap_or(0);
                batch(|| {
                    global::<DetailState>().set(DetailState(Some(detail)));
                    global::<DetailGroupState>().set(DetailGroupState(default_group));
                    global::<DetailChaptersState>().set(DetailChaptersState(chapters.clone()));
                });
                if let Some(cid) = target_id {
                    match ct {
                        ContentType::Manga => {
                            open_manga_reader(path_word, title, cover, chapters, cid, pos)
                        }
                        ContentType::Novel => {
                            open_novel_reader(path_word, title, cover, chapters, cid, pos)
                        }
                    }
                }
            }
            Ok(Err(e)) => notices().notify_bad(e),
            Err(e) => notices().notify_bad(e.to_string()),
            _ => open_detail(ct, path_word),
        }
    });
}

pub fn open_detail(ct: ContentType, path_word: String) {
    let cached_meta = current_db()
        .and_then(|db_arc| operations::get_shelf_meta(&db_arc.lock(), ct, &path_word).ok())
        .flatten();
    let has_cached = cached_meta.is_some();

    if let Some(meta) = cached_meta {
        let cover = meta.detail.cover.clone();
        batch(|| {
            global::<DetailState>().set(DetailState(Some(meta.detail)));
            global::<DetailGroupState>().set(DetailGroupState(meta.default_group));
            global::<DetailChaptersState>().set(DetailChaptersState(meta.chapters));
            global::<DetailErrorState>().set(DetailErrorState(None));
            global::<DetailLoadingState>().set(DetailLoadingState(false));
        });
        request_image(&cover);
    } else {
        batch(|| {
            global::<DetailState>().set(DetailState(None));
            global::<DetailChaptersState>().set(DetailChaptersState(Vec::new()));
            global::<DetailErrorState>().set(DetailErrorState(None));
            global::<DetailLoadingState>().set(DetailLoadingState(true));
        });
    }

    navigate(Route::Detail {
        content_type: ct,
        path_word: path_word.clone(),
    });

    fetch_detail_async(ct, path_word, has_cached, false);
}

pub fn refresh_detail() {
    let route = global::<RouteState>().get_untracked().0;
    if let Route::Detail {
        content_type: ct,
        path_word,
    } = route
    {
        global::<DetailLoadingState>().set(DetailLoadingState(true));
        fetch_detail_async(ct, path_word, true, true);
    }
}

fn fetch_detail_async(ct: ContentType, path_word: String, has_cached: bool, force_refresh: bool) {
    let cfg = global::<SettingsState>().get_untracked().0;
    let db_opt = current_db();
    spawn_root(async move {
        let pw = path_word.clone();
        let cfg2 = cfg.clone();
        let res = blocking(move || {
            let detail_out = source::get_work_detail_cached(&cfg2, ct, &pw, force_refresh)?;
            let detail = detail_out.data;
            let default_group = detail
                .groups
                .first()
                .map(|g| g.path_word.clone())
                .unwrap_or_else(|| "default".to_owned());
            let ch_out = source::get_chapters_cached(&cfg2, ct, &pw, &default_group, force_refresh);
            let from_stale =
                detail_out.from_stale_cache || ch_out.as_ref().is_ok_and(|o| o.from_stale_cache);
            let chapters = ch_out.map(|o| o.data).unwrap_or_default();
            Ok::<_, String>((detail, default_group, chapters, from_stale))
        })
        .await;

        let still_viewing = matches!(
            global::<RouteState>().get_untracked().0,
            Route::Detail {
                content_type: rct,
                path_word: ref rpw,
            } if rct == ct && rpw == &path_word
        );

        match res {
            Ok(Ok((detail, grp, chs, from_stale))) => {
                if from_stale && still_viewing {
                    notices().notify_info(i18n::t(locale(), "NoticeStaleCache"));
                }
                // Keep bookshelf metadata & cover cache fresh if this work is shelved
                if is_in_bookshelf(ct, &path_word) {
                    if let Some(db_arc) = db_opt {
                        let meta = CachedWorkMeta {
                            detail: detail.clone(),
                            default_group: grp.clone(),
                            chapters: chs.clone(),
                            cached_at: chrono::Utc::now().to_rfc3339(),
                        };
                        let g = db_arc.lock();
                        let _ = operations::upsert_shelf_meta(&g, &meta);
                        if let Ok(mut shelf) = operations::get_bookshelf(&g) {
                            if let Some(s) = shelf
                                .iter_mut()
                                .find(|x| x.content_type == ct && x.path_word == path_word)
                            {
                                let cover_changed = !detail.cover.is_empty() && detail.cover != s.cover;
                                if cover_changed && !s.cover.is_empty() {
                                    image_loader::remove_cached_cover(&s.cover);
                                }
                                s.title = detail.title.clone();
                                s.cover = detail.cover.clone();
                                s.authors =
                                    detail.authors.iter().map(|a| a.name.clone()).collect();
                                s.status_display = detail.status_display.clone();
                                if detail.last_chapter_id.is_some() {
                                    s.last_known_chapter_id = detail.last_chapter_id.clone();
                                    s.last_known_chapter_name = detail.last_chapter_name.clone();
                                }
                                let _ = operations::upsert_bookshelf(&g, s);
                                pin_cover_image(detail.cover.clone(), cover_changed);
                            }
                        }
                        drop(g);
                        reload_shelf_and_history();
                    }
                }
                if still_viewing {
                    batch(|| {
                        global::<DetailState>().set(DetailState(Some(detail)));
                        global::<DetailGroupState>().set(DetailGroupState(grp));
                        global::<DetailChaptersState>().set(DetailChaptersState(chs));
                        global::<DetailErrorState>().set(DetailErrorState(None));
                        global::<DetailLoadingState>().set(DetailLoadingState(false));
                    });
                }
            }
            Ok(Err(e)) => {
                if still_viewing {
                    if !has_cached {
                        batch(|| {
                            global::<DetailErrorState>().set(DetailErrorState(Some(e)));
                            global::<DetailLoadingState>().set(DetailLoadingState(false));
                        });
                    } else {
                        global::<DetailLoadingState>().set(DetailLoadingState(false));
                        notices().notify_bad(e);
                    }
                }
            }
            Err(e) => {
                if still_viewing {
                    if !has_cached {
                        batch(|| {
                            global::<DetailErrorState>()
                                .set(DetailErrorState(Some(e.to_string())));
                            global::<DetailLoadingState>().set(DetailLoadingState(false));
                        });
                    } else {
                        global::<DetailLoadingState>().set(DetailLoadingState(false));
                        notices().notify_bad(e.to_string());
                    }
                }
            }
        }
    });
}

pub fn switch_detail_group(group: String) {
    let Some(detail) = global::<DetailState>().get_untracked().0 else {
        return;
    };
    global::<DetailGroupState>().set(DetailGroupState(group.clone()));
    global::<DetailLoadingState>().set(DetailLoadingState(true));
    let cfg = global::<SettingsState>().get_untracked().0;
    let ct = detail.content_type;
    let pw = detail.path_word;
    spawn_root(async move {
        let res = blocking(move || source::get_chapters(&cfg, ct, &pw, &group)).await;
        if let Ok(Ok(chs)) = res {
            global::<DetailChaptersState>().set(DetailChaptersState(chs));
        }
        global::<DetailLoadingState>().set(DetailLoadingState(false));
    });
}

// ── Readers (Manga & Novel) ──────────────────────────────────────────────────

pub fn reader_chapters() -> Vec<ChapterItem> {
    global::<ReaderChaptersState>().get().0
}
pub fn reader_chapter_index() -> usize {
    global::<ReaderChapterIdxState>().get().0
}
pub fn reader_loading() -> bool {
    global::<ReaderLoadingState>().get().0
}
pub fn reader_error() -> Option<String> {
    global::<ReaderErrorState>().get().0
}
pub fn reader_hud_visible() -> bool {
    global::<ReaderHudState>().get().0
}
pub fn toggle_reader_hud() {
    let cur = global::<ReaderHudState>().get_untracked().0;
    global::<ReaderHudState>().set(ReaderHudState(!cur));
}
pub fn reader_cp_open() -> bool {
    global::<ReaderCpOpenState>().get().0
}
pub fn set_reader_cp_open(open: bool) {
    global::<ReaderCpOpenState>().set(ReaderCpOpenState(open));
}
pub fn reader_qs_open() -> bool {
    global::<ReaderQsOpenState>().get().0
}
pub fn set_reader_qs_open(open: bool) {
    global::<ReaderQsOpenState>().set(ReaderQsOpenState(open));
}
pub fn close_reader_popovers() -> bool {
    let mut closed = false;
    if reader_cp_open() {
        set_reader_cp_open(false);
        closed = true;
    }
    if reader_qs_open() {
        set_reader_qs_open(false);
        closed = true;
    }
    closed
}

pub fn manga_pages() -> Vec<String> {
    global::<MangaPagesState>().get().0
}
pub fn manga_page_index() -> usize {
    global::<MangaPageIdxState>().get().0
}
pub fn set_manga_page_index(idx: usize) {
    global::<MangaPageIdxState>().set(MangaPageIdxState(idx));
    prefetch_manga_around(idx);
    let pw = global::<ReaderPathWordState>().get_untracked().0;
    let cid = global::<ReaderChapterIdState>().get_untracked().0;
    let title = global::<ReaderWorkTitleState>().get_untracked().0;
    let cover = global::<ReaderWorkCoverState>().get_untracked().0;
    let ch_name = global::<ReaderChaptersState>()
        .with_untracked(|c| c.0.iter().find(|x| x.id == cid).map(|x| x.name.clone()).unwrap_or_default());
    record_history(ContentType::Manga, &pw, &title, &cover, &cid, &ch_name, idx);
}

/// Prefetches upcoming manga pages from the current chapter (4 ahead in single-page mode,
/// 8 ahead in double-page mode) and automatically prefetches the next chapter's page list
/// and opening pages when approaching the end of the current chapter.
pub fn prefetch_manga_around(page_idx: usize) {
    let pages = global::<MangaPagesState>().get_untracked().0;
    if pages.is_empty() {
        return;
    }
    let is_double = global::<SettingsState>().get_untracked().0.layout == PageLayout::Double;
    let current_span = if is_double { 2 } else { 1 };
    let lookahead = if is_double {
        DOUBLE_PAGE_PREFETCH_AHEAD
    } else {
        SINGLE_PAGE_PREFETCH_AHEAD
    };
    let target_end = page_idx.saturating_add(current_span + lookahead);

    for url in pages.iter().skip(page_idx).take(target_end.saturating_sub(page_idx)) {
        request_content_image(url);
    }

    if target_end > pages.len() {
        let overflow = target_end - pages.len();
        let next_prefetch_count = overflow.max(if is_double { 4 } else { 2 });
        let ch_idx = global::<ReaderChapterIdxState>().get_untracked().0;
        let next_ch_id = global::<ReaderChaptersState>()
            .with_untracked(|c| c.0.get(ch_idx + 1).map(|ch| ch.id.clone()));
        if let Some(next_id) = next_ch_id {
            let pw = global::<ReaderPathWordState>().get_untracked().0;
            prefetch_next_chapter_pages(pw, next_id, next_prefetch_count);
        }
    }
}

fn prefetch_next_chapter_pages(path_word: String, chapter_id: String, count: usize) {
    let key = (path_word.clone(), chapter_id.clone());
    if let Some(cached_pages) = CHAPTER_PAGES_CACHE.lock().get(&key).cloned() {
        for url in cached_pages.iter().take(count) {
            request_content_image(url);
        }
        return;
    }
    {
        let mut inflight = IN_FLIGHT_CHAPTER_PAGES.lock();
        if !inflight.insert(key.clone()) {
            return;
        }
    }
    let cfg = global::<SettingsState>().get_untracked().0;
    spawn_root(async move {
        let pw_bg = path_word.clone();
        let cid_bg = chapter_id.clone();
        let res = blocking(move || source::get_manga_chapter_pages(&cfg, &pw_bg, &cid_bg)).await;
        IN_FLIGHT_CHAPTER_PAGES.lock().remove(&key);
        if let Ok(Ok(pages)) = res {
            for url in pages.iter().take(count) {
                request_content_image(url);
            }
            CHAPTER_PAGES_CACHE.lock().insert(key, pages);
        }
    });
}
pub fn manga_zoom() -> f32 {
    global::<MangaZoomState>().get().0
}
pub fn set_manga_zoom(z: f32) {
    global::<MangaZoomState>().set(MangaZoomState(z.clamp(0.5, 3.0)));
}

pub fn novel_blocks() -> Vec<NovelBlock> {
    global::<NovelBlocksState>().get().0
}
pub fn novel_char_offset() -> usize {
    global::<NovelOffsetState>().get().0
}
pub fn set_novel_char_offset(offset: usize) {
    global::<NovelOffsetState>().set(NovelOffsetState(offset));
    let pw = global::<ReaderPathWordState>().get_untracked().0;
    let vid = global::<ReaderChapterIdState>().get_untracked().0;
    let title = global::<ReaderWorkTitleState>().get_untracked().0;
    let cover = global::<ReaderWorkCoverState>().get_untracked().0;
    let ch_name = global::<ReaderChaptersState>()
        .with_untracked(|c| c.0.iter().find(|x| x.id == vid).map(|x| x.name.clone()).unwrap_or_default());
    record_history(ContentType::Novel, &pw, &title, &cover, &vid, &ch_name, offset);
}

static PENDING_MANGA_START_AT_END: AtomicBool = AtomicBool::new(false);

pub fn open_manga_reader(
    path_word: String,
    title: String,
    cover: String,
    chapters: Vec<ChapterItem>,
    chapter_id: String,
    initial_page: usize,
) {
    let idx = chapters.iter().position(|c| c.id == chapter_id).unwrap_or(0);
    let ch_name = chapters.get(idx).map(|c| c.name.clone()).unwrap_or_default();
    let cur_route = global::<RouteState>().get_untracked().0;
    let already_in_reader = matches!(
        cur_route,
        Route::MangaReader { .. } | Route::NovelReader { .. }
    );
    if !already_in_reader {
        global::<ReaderReturnRouteState>().set(ReaderReturnRouteState(Some(cur_route)));
    }
    let start_at_end = initial_page == usize::MAX;

    // Resolve offline or cached chapter pages synchronously BEFORE mutating state so
    // switching back and forth between cached chapters happens in ONE atomic batch
    // without flickering loading=true / pages=[] or ever setting MangaPageIdxState(usize::MAX).
    let preloaded_pages: Option<Vec<String>> = {
        let mut found = None;
        if let Some(db_arc) = current_db() {
            if let Ok(Some(dl)) = operations::get_download(
                &db_arc.lock(),
                ContentType::Manga,
                &path_word,
                &chapter_id,
            ) {
                if dl.status == DownloadStatus::Completed
                    && !dl.local_files.is_empty()
                    && Path::new(&dl.local_files[0]).exists()
                {
                    found = Some(dl.local_files);
                }
            }
        }
        if found.is_none() {
            let key = (path_word.clone(), chapter_id.clone());
            found = CHAPTER_PAGES_CACHE.lock().get(&key).cloned();
        }
        found
    };

    if let Some(pages) = preloaded_pages {
        PENDING_MANGA_START_AT_END.store(false, Ordering::SeqCst);
        let resolved_page = resolve_loaded_manga_page(initial_page, pages.len());
        batch(|| {
            global::<ReaderPathWordState>().set(ReaderPathWordState(path_word.clone()));
            global::<ReaderWorkTitleState>().set(ReaderWorkTitleState(title.clone()));
            global::<ReaderWorkCoverState>().set(ReaderWorkCoverState(cover.clone()));
            global::<ReaderChaptersState>().set(ReaderChaptersState(chapters));
            global::<ReaderChapterIdxState>().set(ReaderChapterIdxState(idx));
            global::<ReaderChapterIdState>().set(ReaderChapterIdState(chapter_id.clone()));
            global::<MangaPagesState>().set(MangaPagesState(pages));
            global::<MangaPageIdxState>().set(MangaPageIdxState(resolved_page));
            global::<MangaZoomState>().set(MangaZoomState(1.0));
            global::<ReaderLoadingState>().set(ReaderLoadingState(false));
            global::<ReaderErrorState>().set(ReaderErrorState(None));
            if !already_in_reader {
                global::<ReaderHudState>().set(ReaderHudState(true));
            }
            global::<ReaderCpOpenState>().set(ReaderCpOpenState(false));
            global::<ReaderQsOpenState>().set(ReaderQsOpenState(false));
            global::<RouteState>().set(RouteState(Route::MangaReader {
                path_word: path_word.clone(),
                chapter_id: chapter_id.clone(),
            }));
        });
        prefetch_manga_around(resolved_page);
        record_history(
            ContentType::Manga,
            &path_word,
            &title,
            &cover,
            &chapter_id,
            &ch_name,
            resolved_page,
        );
        return;
    }

    PENDING_MANGA_START_AT_END.store(start_at_end, Ordering::SeqCst);
    let safe_initial = if start_at_end { 0 } else { initial_page };
    batch(|| {
        global::<ReaderPathWordState>().set(ReaderPathWordState(path_word.clone()));
        global::<ReaderWorkTitleState>().set(ReaderWorkTitleState(title.clone()));
        global::<ReaderWorkCoverState>().set(ReaderWorkCoverState(cover.clone()));
        global::<ReaderChaptersState>().set(ReaderChaptersState(chapters));
        global::<ReaderChapterIdxState>().set(ReaderChapterIdxState(idx));
        global::<ReaderChapterIdState>().set(ReaderChapterIdState(chapter_id.clone()));
        global::<MangaPagesState>().set(MangaPagesState(Vec::new()));
        global::<MangaPageIdxState>().set(MangaPageIdxState(safe_initial));
        global::<MangaZoomState>().set(MangaZoomState(1.0));
        global::<ReaderLoadingState>().set(ReaderLoadingState(true));
        global::<ReaderErrorState>().set(ReaderErrorState(None));
        if !already_in_reader {
            global::<ReaderHudState>().set(ReaderHudState(true));
        }
        global::<ReaderCpOpenState>().set(ReaderCpOpenState(false));
        global::<ReaderQsOpenState>().set(ReaderQsOpenState(false));
        global::<RouteState>().set(RouteState(Route::MangaReader {
            path_word: path_word.clone(),
            chapter_id: chapter_id.clone(),
        }));
    });
    record_history(
        ContentType::Manga,
        &path_word,
        &title,
        &cover,
        &chapter_id,
        &ch_name,
        safe_initial,
    );
    load_manga_pages_async(path_word, chapter_id);
}

pub fn switch_manga_chapter(chapter_id: String) {
    let pw = global::<ReaderPathWordState>().get_untracked().0;
    let title = global::<ReaderWorkTitleState>().get_untracked().0;
    let cover = global::<ReaderWorkCoverState>().get_untracked().0;
    let chs = global::<ReaderChaptersState>().get_untracked().0;
    open_manga_reader(pw, title, cover, chs, chapter_id, 0);
}

pub fn manga_prev_chapter() {
    let idx = global::<ReaderChapterIdxState>().get_untracked().0;
    if idx == 0 {
        return;
    }
    if let Some(ch) = global::<ReaderChaptersState>().with_untracked(|c| c.0.get(idx - 1).cloned()) {
        switch_manga_chapter(ch.id);
    }
}

/// Switches to the previous chapter and opens directly at its **last page**
/// (used when turning backwards from page 1).
pub fn manga_prev_chapter_at_end() {
    let idx = global::<ReaderChapterIdxState>().get_untracked().0;
    if idx == 0 {
        return;
    }
    if let Some(ch) = global::<ReaderChaptersState>().with_untracked(|c| c.0.get(idx - 1).cloned()) {
        let pw = global::<ReaderPathWordState>().get_untracked().0;
        let title = global::<ReaderWorkTitleState>().get_untracked().0;
        let cover = global::<ReaderWorkCoverState>().get_untracked().0;
        let chs = global::<ReaderChaptersState>().get_untracked().0;
        open_manga_reader(pw, title, cover, chs, ch.id, usize::MAX);
    }
}

pub fn manga_next_chapter() {
    let idx = global::<ReaderChapterIdxState>().get_untracked().0;
    if let Some(ch) = global::<ReaderChaptersState>().with_untracked(|c| c.0.get(idx + 1).cloned()) {
        switch_manga_chapter(ch.id);
    }
}

fn resolve_loaded_manga_page(requested: usize, page_count: usize) -> usize {
    if page_count == 0 {
        0
    } else if requested == usize::MAX {
        let last = page_count - 1;
        let is_double = global::<SettingsState>().get_untracked().0.layout == PageLayout::Double
            && global::<SettingsState>().get_untracked().0.reading_mode == ReadingMode::PageFlip;
        if is_double && last > 0 {
            last - (last % 2)
        } else {
            last
        }
    } else {
        requested.min(page_count - 1)
    }
}

fn load_manga_pages_async(path_word: String, chapter_id: String) {
    // 1. Offline-first: use locally downloaded chapter files if present on disk
    if let Some(db_arc) = current_db() {
        if let Ok(Some(dl)) =
            operations::get_download(&db_arc.lock(), ContentType::Manga, &path_word, &chapter_id)
        {
            if dl.status == DownloadStatus::Completed
                && !dl.local_files.is_empty()
                && Path::new(&dl.local_files[0]).exists()
            {
                let cur_page = resolve_loaded_manga_page(
                    global::<MangaPageIdxState>().get_untracked().0,
                    dl.local_files.len(),
                );
                batch(|| {
                    global::<MangaPageIdxState>().set(MangaPageIdxState(cur_page));
                    global::<MangaPagesState>().set(MangaPagesState(dl.local_files));
                    global::<ReaderErrorState>().set(ReaderErrorState(None));
                    global::<ReaderLoadingState>().set(ReaderLoadingState(false));
                });
                prefetch_manga_around(cur_page);
                return;
            }
        }
    }

    // 2. Memory chapter pages cache (e.g. from cross-chapter prefetch)
    let key = (path_word.clone(), chapter_id.clone());
    if let Some(cached_pages) = CHAPTER_PAGES_CACHE.lock().get(&key).cloned() {
        let cur_page = resolve_loaded_manga_page(
            global::<MangaPageIdxState>().get_untracked().0,
            cached_pages.len(),
        );
        batch(|| {
            global::<MangaPageIdxState>().set(MangaPageIdxState(cur_page));
            global::<MangaPagesState>().set(MangaPagesState(cached_pages));
            global::<ReaderErrorState>().set(ReaderErrorState(None));
            global::<ReaderLoadingState>().set(ReaderLoadingState(false));
        });
        prefetch_manga_around(cur_page);
        return;
    }

    let cfg = global::<SettingsState>().get_untracked().0;
    let cid_check = chapter_id.clone();
    spawn_root(async move {
        let res = blocking(move || source::get_manga_chapter_pages(&cfg, &path_word, &chapter_id)).await;
        if let Ok(Ok(ref pages)) = res {
            CHAPTER_PAGES_CACHE.lock().insert(key, pages.clone());
        }
        if !matches!(global::<RouteState>().get_untracked().0, Route::MangaReader { .. })
            || global::<ReaderChapterIdState>().get_untracked().0 != cid_check
        {
            return;
        }
        match res {
            Ok(Ok(pages)) => {
                let requested = if PENDING_MANGA_START_AT_END.swap(false, Ordering::SeqCst) {
                    usize::MAX
                } else {
                    global::<MangaPageIdxState>().get_untracked().0
                };
                let cur_page = resolve_loaded_manga_page(requested, pages.len());
                batch(|| {
                    global::<MangaPageIdxState>().set(MangaPageIdxState(cur_page));
                    global::<MangaPagesState>().set(MangaPagesState(pages));
                    global::<ReaderErrorState>().set(ReaderErrorState(None));
                    global::<ReaderLoadingState>().set(ReaderLoadingState(false));
                });
                prefetch_manga_around(cur_page);
            }
            Ok(Err(e)) => batch(|| {
                global::<ReaderErrorState>().set(ReaderErrorState(Some(e)));
                global::<ReaderLoadingState>().set(ReaderLoadingState(false));
            }),
            Err(e) => batch(|| {
                global::<ReaderErrorState>().set(ReaderErrorState(Some(e.to_string())));
                global::<ReaderLoadingState>().set(ReaderLoadingState(false));
            }),
        }
    });
}

pub fn open_novel_reader(
    path_word: String,
    title: String,
    cover: String,
    volumes: Vec<ChapterItem>,
    volume_id: String,
    initial_offset: usize,
) {
    let idx = volumes.iter().position(|c| c.id == volume_id).unwrap_or(0);
    let vol_name = volumes.get(idx).map(|c| c.name.clone()).unwrap_or_default();
    let cur_route = global::<RouteState>().get_untracked().0;
    if !matches!(
        cur_route,
        Route::MangaReader { .. } | Route::NovelReader { .. }
    ) {
        global::<ReaderReturnRouteState>().set(ReaderReturnRouteState(Some(cur_route)));
    }
    batch(|| {
        global::<ReaderPathWordState>().set(ReaderPathWordState(path_word.clone()));
        global::<ReaderWorkTitleState>().set(ReaderWorkTitleState(title.clone()));
        global::<ReaderWorkCoverState>().set(ReaderWorkCoverState(cover.clone()));
        global::<ReaderChaptersState>().set(ReaderChaptersState(volumes));
        global::<ReaderChapterIdxState>().set(ReaderChapterIdxState(idx));
        global::<ReaderChapterIdState>().set(ReaderChapterIdState(volume_id.clone()));
        global::<NovelBlocksState>().set(NovelBlocksState(Vec::new()));
        global::<NovelOffsetState>().set(NovelOffsetState(initial_offset));
        global::<ReaderLoadingState>().set(ReaderLoadingState(true));
        global::<ReaderErrorState>().set(ReaderErrorState(None));
        global::<ReaderHudState>().set(ReaderHudState(true));
        global::<ReaderCpOpenState>().set(ReaderCpOpenState(false));
        global::<ReaderQsOpenState>().set(ReaderQsOpenState(false));
        global::<RouteState>().set(RouteState(Route::NovelReader {
            path_word: path_word.clone(),
            volume_id: volume_id.clone(),
        }));
    });
    record_history(ContentType::Novel, &path_word, &title, &cover, &volume_id, &vol_name, initial_offset);
    load_novel_volume_async(path_word, volume_id);
}

pub fn switch_novel_volume(volume_id: String) {
    let pw = global::<ReaderPathWordState>().get_untracked().0;
    let title = global::<ReaderWorkTitleState>().get_untracked().0;
    let cover = global::<ReaderWorkCoverState>().get_untracked().0;
    let vols = global::<ReaderChaptersState>().get_untracked().0;
    open_novel_reader(pw, title, cover, vols, volume_id, 0);
}

pub fn novel_prev_volume() {
    let idx = global::<ReaderChapterIdxState>().get_untracked().0;
    if idx == 0 {
        return;
    }
    if let Some(v) = global::<ReaderChaptersState>().with_untracked(|c| c.0.get(idx - 1).cloned()) {
        switch_novel_volume(v.id);
    }
}

/// Switches to the previous novel volume and opens at its last page.
pub fn novel_prev_volume_at_end() {
    let idx = global::<ReaderChapterIdxState>().get_untracked().0;
    if idx == 0 {
        return;
    }
    if let Some(v) = global::<ReaderChaptersState>().with_untracked(|c| c.0.get(idx - 1).cloned()) {
        let pw = global::<ReaderPathWordState>().get_untracked().0;
        let title = global::<ReaderWorkTitleState>().get_untracked().0;
        let cover = global::<ReaderWorkCoverState>().get_untracked().0;
        let vols = global::<ReaderChaptersState>().get_untracked().0;
        open_novel_reader(pw, title, cover, vols, v.id, usize::MAX);
    }
}

pub fn novel_next_volume() {
    let idx = global::<ReaderChapterIdxState>().get_untracked().0;
    if let Some(v) = global::<ReaderChaptersState>().with_untracked(|c| c.0.get(idx + 1).cloned()) {
        switch_novel_volume(v.id);
    }
}

fn load_novel_volume_async(path_word: String, volume_id: String) {
    // Offline-first: load locally downloaded novel blocks if present on disk
    if let Some(db_arc) = current_db() {
        if let Ok(Some(dl)) =
            operations::get_download(&db_arc.lock(), ContentType::Novel, &path_word, &volume_id)
        {
            if dl.status == DownloadStatus::Completed {
                if let Some(ref blocks_path) = dl.novel_blocks_path {
                    if let Ok(raw) = std::fs::read_to_string(blocks_path) {
                        if let Ok(blocks) = serde_json::from_str::<Vec<NovelBlock>>(&raw) {
                            for b in &blocks {
                                if let NovelBlock::Illustration { src, .. } = b {
                                    request_content_image(src);
                                }
                            }
                            batch(|| {
                                global::<NovelBlocksState>().set(NovelBlocksState(blocks));
                                global::<ReaderErrorState>().set(ReaderErrorState(None));
                                global::<ReaderLoadingState>().set(ReaderLoadingState(false));
                            });
                            return;
                        }
                    }
                }
            }
        }
    }

    let cfg = global::<SettingsState>().get_untracked().0;
    let vid_check = volume_id.clone();
    spawn_root(async move {
        let res = blocking(move || source::get_novel_volume_content(&cfg, &path_word, &volume_id)).await;
        if !matches!(global::<RouteState>().get_untracked().0, Route::NovelReader { .. })
            || global::<ReaderChapterIdState>().get_untracked().0 != vid_check
        {
            return;
        }
        match res {
            Ok(Ok(blocks)) => {
                for b in &blocks {
                    if let NovelBlock::Illustration { src, .. } = b {
                        request_content_image(src);
                    }
                }
                batch(|| {
                    global::<NovelBlocksState>().set(NovelBlocksState(blocks));
                    global::<ReaderErrorState>().set(ReaderErrorState(None));
                    global::<ReaderLoadingState>().set(ReaderLoadingState(false));
                });
            }
            Ok(Err(e)) => batch(|| {
                global::<ReaderErrorState>().set(ReaderErrorState(Some(e)));
                global::<ReaderLoadingState>().set(ReaderLoadingState(false));
            }),
            Err(e) => batch(|| {
                global::<ReaderErrorState>().set(ReaderErrorState(Some(e.to_string())));
                global::<ReaderLoadingState>().set(ReaderLoadingState(false));
            }),
        }
    });
}

// ── Reader & Network Settings Setters ────────────────────────────────────────

pub fn set_reading_mode(m: ReadingMode) {
    update_settings(|s| s.reading_mode = m);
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
pub fn save_manga_page_image(page_idx: usize) {
    let pages = global::<MangaPagesState>().get_untracked().0;
    let Some(url_or_path) = pages.get(page_idx).cloned() else {
        return;
    };
    let work_title = global::<ReaderWorkTitleState>().get_untracked().0;
    let ch_idx = global::<ReaderChapterIdxState>().get_untracked().0;
    let ch_name = global::<ReaderChaptersState>()
        .with_untracked(|c| c.0.get(ch_idx).map(|x| x.name.clone()).unwrap_or_default());
    let cfg = global::<SettingsState>().get_untracked().0;
    let is_zh = locale() == Locale::ZhCn;

    spawn_root(async move {
        let src_bg = url_or_path.clone();
        let cfg_bg = cfg.clone();
        let bytes_res = blocking(move || {
            let p = Path::new(&src_bg);
            if p.exists() && p.is_file() {
                std::fs::read(p).map_err(|e| e.to_string())
            } else {
                image_loader::fetch_cached_bytes(
                    &cfg_bg,
                    &src_bg,
                    image_loader::CacheImageKind::Content,
                )
            }
        })
        .await;

        let bytes = match bytes_res {
            Ok(Ok(b)) if !b.is_empty() => b,
            Ok(Err(e)) => {
                notices().notify_bad(if is_zh {
                    format!("保存失败：{e}")
                } else {
                    format!("Save failed: {e}")
                });
                return;
            }
            _ => {
                notices().notify_bad(if is_zh { "图片尚未加载完成" } else { "Image not loaded yet" });
                return;
            }
        };

        let ext = downloader::ext_from_bytes(&bytes);
        let safe_work = downloader::sanitize_name(&work_title);
        let safe_ch = downloader::sanitize_name(&ch_name);
        let filename = format!("{safe_work}_{safe_ch}_p{:03}.{ext}", page_idx + 1);

        if bento::shell::is_mobile_platform() {
            let mut candidates: Vec<PathBuf> = Vec::new();
            #[cfg(target_os = "android")]
            {
                candidates.push(PathBuf::from("/storage/emulated/0/Pictures/Matcha"));
                candidates.push(PathBuf::from("/sdcard/Pictures/Matcha"));
            }
            if let Some(pic) = dirs::picture_dir() {
                candidates.push(pic.join("Matcha"));
            }
            candidates.push(downloader::resolve_download_dir(&cfg).join("saved_images"));

            let mut saved_path: Option<PathBuf> = None;
            let mut last_err = String::new();
            for dir in candidates {
                if std::fs::create_dir_all(&dir).is_ok() {
                    let dest = dir.join(&filename);
                    match std::fs::write(&dest, &bytes) {
                        Ok(()) => {
                            saved_path = Some(dest);
                            break;
                        }
                        Err(e) => last_err = e.to_string(),
                    }
                }
            }
            match saved_path {
                Some(dest) => notices().notify_ok(if is_zh {
                    format!("已保存图片：{}", dest.display())
                } else {
                    format!("Saved image: {}", dest.display())
                }),
                None => notices().notify_bad(if is_zh {
                    format!("保存失败：{last_err}")
                } else {
                    format!("Save failed: {last_err}")
                }),
            }
        } else {
            let dialog = nsh_core::file_dialog::SaveDialog::new()
                .file_name(&filename)
                .filter(nsh_core::file_dialog::FileFilter::new(
                    "Image",
                    [ext, "jpg", "png", "webp"],
                ));
            match nsh_core::element::pick_save_path(dialog).await {
                Ok(Some(path)) => match std::fs::write(&path, &bytes) {
                    Ok(()) => notices().notify_ok(if is_zh {
                        format!("已保存到 {}", path.display())
                    } else {
                        format!("Saved to {}", path.display())
                    }),
                    Err(e) => notices().notify_bad(if is_zh {
                        format!("保存失败：{e}")
                    } else {
                        format!("Save failed: {e}")
                    }),
                },
                Ok(None) => {}
                Err(e) => notices().notify_bad(if is_zh {
                    format!("无法打开保存对话框：{e}")
                } else {
                    format!("Save dialog failed: {e}")
                }),
            }
        }
    });
}

pub fn save_network_settings(
    api_host: String,
    web_host: String,
    cdn_region: u8,
    proxy_mode: ProxyMode,
    proxy_host: String,
    proxy_port: u16,
) {
    let prev_cdn = global::<SettingsState>().get_untracked().0.cdn_region;
    update_settings(|s| {
        if !api_host.trim().is_empty() {
            s.api_host = api_host.trim().to_owned();
        }
        if !web_host.trim().is_empty() {
            s.web_host = web_host.trim().to_owned();
        }
        s.cdn_region = cdn_region;
        s.proxy_mode = proxy_mode;
        s.proxy_host = proxy_host.trim().to_owned();
        s.proxy_port = proxy_port;
    });
    if prev_cdn != cdn_region {
        CHAPTER_PAGES_CACHE.lock().clear();
    }
    source::reset_host_health();
    notices().notify_ok(i18n::t(locale(), "NoticeNetSaved"));
}

// ── Cache Management ─────────────────────────────────────────────────────────

pub fn cache_stats() -> crate::cache::CacheStats {
    global::<CacheStatsState>().get().0
}

pub fn cache_rebuild_busy() -> bool {
    global::<CacheRebuildBusyState>().get().0
}

pub fn refresh_cache_stats() {
    let Some(c) = crate::cache::global() else {
        return;
    };
    spawn_root(async move {
        if let Ok(stats) = blocking(move || c.stats()).await {
            global::<CacheStatsState>().set(CacheStatsState(stats));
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
    global::<ImageCacheState>().update(|m| m.0.clear());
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
    global::<ImageCacheState>().update(|m| m.0.clear());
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
        mem.category.clear();
        mem.rank.clear();
        mem.search.clear();
        CHAPTER_PAGES_CACHE.lock().clear();
    }
    image_loader::clear_memory_cache();
    global::<ImageCacheState>().update(|m| m.0.clear());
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

pub fn rebuild_pinned_covers() {
    if global::<CacheRebuildBusyState>().get_untracked().0 {
        return;
    }
    let cfg = global::<SettingsState>().get_untracked().0;
    let urls: Vec<String> = global::<BookshelfState>()
        .with_untracked(|s| s.0.iter().map(|it| it.cover.clone()).collect());
    global::<CacheRebuildBusyState>().set(CacheRebuildBusyState(true));
    spawn_root(async move {
        let res = blocking(move || {
            let count = image_loader::rebuild_pinned_covers(&cfg, &urls);
            let stats = crate::cache::global().map(|c| c.stats()).unwrap_or_default();
            (count, stats)
        })
        .await;
        global::<CacheRebuildBusyState>().set(CacheRebuildBusyState(false));
        if let Ok((count, stats)) = res {
            global::<CacheStatsState>().set(CacheStatsState(stats));
            let msg = if locale() == Locale::ZhCn {
                format!("已重建 {count} 张书架封面缓存")
            } else {
                format!("Rebuilt {count} pinned bookshelf cover(s)")
            };
            notices().notify_ok(msg);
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
