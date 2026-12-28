//! Private reactive state containers, enums, atomics, and database initialization for Matcha.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock};

use crate::SyncMutex as Mutex;
use bento::shell::NoticeCenter;
use bento::ui::ActionSheetItem;
use bento::{BentoLocale, set_bento_locale};
use mochi::ChapterRequestGate;
use nsh_core::prelude::*;
use redb::Database;

use crate::db::models::{
    AppSettings, AudienceType, BookshelfItem, ChapterItem, ContentType, DownloadStatus,
    DownloadTask, FilterOptions, HistoryItem, HomeFeed, NodeSpeedResult, PagedWorks, RankDateType,
    ReadingMode, SearchHistoryEntry, WorkDetail, WorkSummary,
};
use crate::db::{self, operations};
use crate::i18n::Locale;
use crate::novel::NovelBlock;

/// Top-level application routes. Both Desktop and Android open directly on [`Route::Bookshelf`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Route {
    Discover,
    Category,
    Rank,
    #[default]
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

impl Route {
    /// Whether this route belongs to the Explore tab family (`Discover` / `Category` / `Rank`).
    pub fn is_explore(&self) -> bool {
        matches!(self, Self::Discover | Self::Category | Self::Rank)
    }

    /// Whether this route is a fullscreen immersive reader.
    pub fn is_reader(&self) -> bool {
        matches!(self, Self::MangaReader { .. } | Self::NovelReader { .. })
    }
}

#[derive(Clone, Default)]
pub(super) struct DbHandle(pub(super) Option<Arc<Mutex<Database>>>);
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

/// Logical subsections of the Settings screen (segmented tabs on both Desktop and Mobile).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsSection {
    #[default]
    Network,
    Storage,
    Appearance,
    About,
}

/// Payload rendered by the global mobile bottom action sheet (`bento::ui::action_sheet`).
#[derive(Clone)]
pub struct MobileActionSheetPayload {
    pub id: u64,
    pub title: SharedString,
    pub subtitle: Option<SharedString>,
    pub items: std::rc::Rc<dyn Fn() -> Vec<ActionSheetItem>>,
}

impl PartialEq for MobileActionSheetPayload {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

#[derive(Default, Clone, PartialEq)]
pub(super) struct RootOwnerState(pub(super) Option<Owner>);
#[derive(Default, Clone, PartialEq)]
pub(super) struct RouteState(pub(super) Route);
#[derive(Default, Clone, PartialEq)]
pub(super) struct PrevRouteState(pub(super) Route);
#[derive(Default, Clone, PartialEq)]
pub(super) struct PrevContentTypeState(pub(super) ContentType);
#[derive(Default, Clone, PartialEq)]
pub(super) struct RouteStackState(pub(super) Vec<(Route, ContentType)>);
#[derive(Default, Clone, PartialEq)]
pub(super) struct ContentTypeState(pub(super) ContentType);
#[derive(Clone, PartialEq)]
pub(super) struct MobileBottomBarVisibleState(pub(super) bool);
#[derive(Default, Clone, PartialEq)]
pub(super) struct DownloadsManageModeState(pub(super) bool);
impl Default for MobileBottomBarVisibleState {
    fn default() -> Self {
        Self(true)
    }
}
/// Payload rendered by the global confirmation dialog (`bento::ui::confirm_dialog`).
#[derive(Clone)]
pub struct ConfirmDialogPayload {
    pub id: u64,
    pub title: SharedString,
    pub description: SharedString,
    pub confirm_label: SharedString,
    pub confirm_kind: bento::ui::ButtonKind,
    pub danger_icon: bool,
    pub on_confirm: std::rc::Rc<dyn Fn()>,
}

impl PartialEq for ConfirmDialogPayload {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

#[derive(Default, Clone, PartialEq)]
pub(super) struct MobileActionSheetState(pub(super) Option<MobileActionSheetPayload>);
#[derive(Default, Clone, PartialEq)]
pub(super) struct ConfirmDialogState(pub(super) Option<ConfirmDialogPayload>);
#[derive(Default, Clone, PartialEq)]
pub(super) struct DetailMoreSheetOpenState(pub(super) bool);
#[derive(Default, Clone, PartialEq)]
pub(super) struct CategoryFilterSheetOpenState(pub(super) bool);
#[derive(Default, Clone, PartialEq)]
pub(super) struct ShelfFilterState(pub(super) ShelfFilter);
#[derive(Default, Clone, PartialEq)]
pub(super) struct DownloadFilterState(pub(super) DownloadFilter);
#[derive(Default, Clone, PartialEq)]
pub(super) struct SettingsSectionState(pub(super) SettingsSection);
#[derive(Default, Clone, PartialEq)]
pub(super) struct DiscoverBannerIdxState(pub(super) usize);
#[derive(Default, Clone, PartialEq)]
pub(super) struct CatThemesExpandedState(pub(super) bool);
#[derive(Default, Clone, PartialEq)]
pub(super) struct SettingsState(pub(super) AppSettings);
#[derive(Default, Clone, PartialEq)]
pub(super) struct LocaleState(pub(super) Locale);
#[derive(Default, Clone, PartialEq)]
pub(super) struct AboutOpenState(pub(super) bool);

/// Individual Discover block load state for progressive concurrent rendering.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum DiscoverSlot {
    #[default]
    Idle,
    Loading,
    Ready(Vec<WorkSummary>),
    Error(String),
}

/// Identifies a specific Discover block for independent retry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscoverSlotKind {
    MangaBanners,
    MangaRecs,
    MangaNewest,
    MangaPopular,
    NovelPopular,
    NovelLatest,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DiscoverSlots {
    pub banners: DiscoverSlot,
    pub recs: DiscoverSlot,
    pub newest: DiscoverSlot,
    pub popular: DiscoverSlot,
    pub novel_popular: DiscoverSlot,
    pub novel_latest: DiscoverSlot,
}

impl DiscoverSlots {
    pub fn is_loading_for(&self, ct: ContentType) -> bool {
        match ct {
            ContentType::Manga => {
                matches!(self.banners, DiscoverSlot::Loading)
                    || matches!(self.recs, DiscoverSlot::Loading)
                    || matches!(self.newest, DiscoverSlot::Loading)
                    || matches!(self.popular, DiscoverSlot::Loading)
            }
            ContentType::Novel => {
                matches!(self.novel_popular, DiscoverSlot::Loading)
                    || matches!(self.novel_latest, DiscoverSlot::Loading)
            }
        }
    }

    pub fn has_started_for(&self, ct: ContentType) -> bool {
        match ct {
            ContentType::Manga => {
                !matches!(self.banners, DiscoverSlot::Idle)
                    || !matches!(self.recs, DiscoverSlot::Idle)
                    || !matches!(self.newest, DiscoverSlot::Idle)
                    || !matches!(self.popular, DiscoverSlot::Idle)
            }
            ContentType::Novel => {
                !matches!(self.novel_popular, DiscoverSlot::Idle)
                    || !matches!(self.novel_latest, DiscoverSlot::Idle)
            }
        }
    }

    pub fn has_any_ready_for(&self, ct: ContentType) -> bool {
        match ct {
            ContentType::Manga => {
                matches!(self.banners, DiscoverSlot::Ready(ref v) if !v.is_empty())
                    || matches!(self.recs, DiscoverSlot::Ready(ref v) if !v.is_empty())
                    || matches!(self.newest, DiscoverSlot::Ready(ref v) if !v.is_empty())
                    || matches!(self.popular, DiscoverSlot::Ready(ref v) if !v.is_empty())
            }
            ContentType::Novel => {
                matches!(self.novel_popular, DiscoverSlot::Ready(ref v) if !v.is_empty())
                    || matches!(self.novel_latest, DiscoverSlot::Ready(ref v) if !v.is_empty())
            }
        }
    }
}

// Discover
#[derive(Default, Clone, PartialEq)]
pub(super) struct DiscoverFeedState(pub(super) Option<HomeFeed>);
#[derive(Default, Clone, PartialEq)]
pub(super) struct DiscoverSlotsState(pub(super) DiscoverSlots);
#[derive(Default, Clone, PartialEq)]
pub(super) struct DiscoverLoadingState(pub(super) bool);
#[derive(Default, Clone, PartialEq)]
pub(super) struct DiscoverErrorState(pub(super) Option<String>);

// Category
#[derive(Default, Clone, PartialEq)]
pub(super) struct FilterOptsState(pub(super) FilterOptions);
#[derive(Default, Clone, PartialEq)]
pub(super) struct FilterOptsLoadingState(pub(super) bool);
#[derive(Default, Clone, PartialEq)]
pub(super) struct FilterOptsErrorState(pub(super) Option<String>);
#[derive(Default, Clone, PartialEq)]
pub(super) struct CatThemeState(pub(super) String);
#[derive(Default, Clone, PartialEq)]
pub(super) struct CatRegionState(pub(super) String);
#[derive(Clone, PartialEq)]
pub(super) struct CatOrderingState(pub(super) String);
impl Default for CatOrderingState {
    fn default() -> Self {
        Self("-popular".to_owned())
    }
}
#[derive(Default, Clone, PartialEq)]
pub(super) struct CatWorksState(pub(super) PagedWorks);
#[derive(Default, Clone, PartialEq)]
pub(super) struct CatLoadingState(pub(super) bool);
#[derive(Default, Clone, PartialEq)]
pub(super) struct CatErrorState(pub(super) Option<String>);

// Rank
#[derive(Default, Clone, PartialEq)]
pub(super) struct RankDateState(pub(super) RankDateType);
#[derive(Default, Clone, PartialEq)]
pub(super) struct RankAudienceState(pub(super) AudienceType);
#[derive(Default, Clone, PartialEq)]
pub(super) struct RankWorksState(pub(super) PagedWorks);
#[derive(Default, Clone, PartialEq)]
pub(super) struct RankLoadingState(pub(super) bool);
#[derive(Default, Clone, PartialEq)]
pub(super) struct RankErrorState(pub(super) Option<String>);

// Search
#[derive(Default, Clone, PartialEq)]
pub(super) struct SearchQueryState(pub(super) String);
#[derive(Default, Clone, PartialEq)]
pub(super) struct SearchWorksState(pub(super) PagedWorks);
#[derive(Default, Clone, PartialEq)]
pub(super) struct SearchLoadingState(pub(super) bool);
#[derive(Default, Clone, PartialEq)]
pub(super) struct SearchErrorState(pub(super) Option<String>);
#[derive(Default, Clone, PartialEq)]
pub(super) struct SearchHistoryState(pub(super) Vec<SearchHistoryEntry>);

// Bookshelf, Downloads & History
#[derive(Default, Clone, PartialEq)]
pub(super) struct BookshelfState(pub(super) Vec<BookshelfItem>);
#[derive(Default, Clone, PartialEq)]
pub(super) struct BookshelfCheckingState(pub(super) bool);
#[derive(Default, Clone, PartialEq)]
pub(super) struct DownloadsState(pub(super) Vec<DownloadTask>);
#[derive(Default, Clone, PartialEq)]
pub(super) struct ExportingState(pub(super) bool);
#[derive(Default, Clone, PartialEq)]
pub(super) struct HistoryState(pub(super) Vec<HistoryItem>);
#[derive(Default, Clone, PartialEq)]
pub(super) struct MangaReadingModesState(pub(super) HashMap<String, ReadingMode>);

// Detail
#[derive(Default, Clone, PartialEq)]
pub(super) struct DetailState(pub(super) Option<WorkDetail>);
#[derive(Default, Clone, PartialEq)]
pub(super) struct DetailPreviewOnlyState(pub(super) bool);
#[derive(Default, Clone, PartialEq)]
pub(super) struct DetailGroupState(pub(super) String);
#[derive(Default, Clone, PartialEq)]
pub(super) struct DetailChaptersState(pub(super) Vec<ChapterItem>);
#[derive(Default, Clone, PartialEq)]
pub(super) struct DetailChaptersLoadingState(pub(super) bool);
#[derive(Default, Clone, PartialEq)]
pub(super) struct DetailChaptersErrorState(pub(super) Option<String>);
#[derive(Default, Clone, PartialEq)]
pub(super) struct DetailLoadingState(pub(super) bool);
#[derive(Default, Clone, PartialEq)]
pub(super) struct DetailErrorState(pub(super) Option<String>);

// Readers
#[derive(Default, Clone, PartialEq)]
pub(super) struct ReaderReadingModeState(pub(super) ReadingMode);
#[derive(Default, Clone, PartialEq)]
pub(super) struct ScrollTopTickState(pub(super) (String, u64));
#[derive(Default, Clone, PartialEq)]
pub(super) struct ReaderWorkTitleState(pub(super) String);
#[derive(Default, Clone, PartialEq)]
pub(super) struct ReaderWorkCoverState(pub(super) String);
#[derive(Default, Clone, PartialEq)]
pub(super) struct ReaderPathWordState(pub(super) String);
#[derive(Default, Clone, PartialEq)]
pub(super) struct ReaderReturnRouteState(pub(super) Option<Route>);
#[derive(Default, Clone, PartialEq)]
pub(super) struct ReaderChapterIdState(pub(super) String);
#[derive(Default, Clone, PartialEq)]
pub(super) struct ReaderChaptersState(pub(super) Vec<ChapterItem>);
#[derive(Default, Clone, PartialEq)]
pub(super) struct ReaderChapterIdxState(pub(super) usize);
#[derive(Default, Clone, PartialEq)]
pub(super) struct ReaderLoadingState(pub(super) bool);
#[derive(Default, Clone, PartialEq)]
pub(super) struct ReaderErrorState(pub(super) Option<String>);
#[derive(Default, Clone, PartialEq)]
pub(super) struct ReaderHudState(pub(super) bool);
#[derive(Default, Clone, PartialEq)]
pub(super) struct ReaderCpOpenState(pub(super) bool);
#[derive(Default, Clone, PartialEq)]
pub(super) struct ReaderQsOpenState(pub(super) bool);
#[derive(Default, Clone, PartialEq)]
pub(super) struct MangaPagesState(pub(super) Vec<String>);
#[derive(Default, Clone, PartialEq)]
pub(super) struct MangaPageIdxState(pub(super) usize);
#[derive(Clone, PartialEq)]
pub(super) struct MangaZoomState(pub(super) f32);
impl Default for MangaZoomState {
    fn default() -> Self {
        Self(1.0)
    }
}
#[derive(Default, Clone, PartialEq)]
pub(super) struct NovelBlocksState(pub(super) Vec<NovelBlock>);
#[derive(Default, Clone, PartialEq)]
pub(super) struct NovelOffsetState(pub(super) usize);

// Network speed test
#[derive(Default, Clone, PartialEq)]
pub(super) struct SpeedTestResultsState(pub(super) Vec<NodeSpeedResult>);
#[derive(Default, Clone, PartialEq)]
pub(super) struct SpeedTestRunningState(pub(super) bool);

// Cache management stats
#[derive(Default, Clone, PartialEq)]
pub(super) struct CacheStatsState(pub(super) crate::cache::CacheStats);
#[derive(Default, Clone, PartialEq)]
pub(super) struct CacheRefreshBusyState(pub(super) bool);
#[derive(Default, Clone, PartialEq)]
pub(super) struct DownloadPausedState(pub(super) bool);

pub(super) const SINGLE_PAGE_PREFETCH_AHEAD: usize = 4;
pub(super) const DOUBLE_PAGE_PREFETCH_AHEAD: usize = 8;
pub(super) const SINGLE_PAGE_PREFETCH_BEHIND: usize = 2;
pub(super) const DOUBLE_PAGE_PREFETCH_BEHIND: usize = 4;

#[derive(Default, Clone)]
pub(super) struct CategoryCacheEntry {
    pub(super) filter_options: FilterOptions,
    pub(super) theme: String,
    pub(super) region: String,
    pub(super) ordering: String,
    pub(super) works: PagedWorks,
}

#[derive(Default, Clone)]
pub(super) struct SearchCacheEntry {
    pub(super) query: String,
    pub(super) works: PagedWorks,
}

#[derive(Default)]
pub(super) struct ContentCache {
    pub(super) discover: HashMap<ContentType, HomeFeed>,
    pub(super) discover_slots: HashMap<ContentType, DiscoverSlots>,
    pub(super) category: HashMap<ContentType, CategoryCacheEntry>,
    pub(super) rank: HashMap<ContentType, PagedWorks>,
    pub(super) search: HashMap<ContentType, SearchCacheEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DetailTransitionKind {
    #[default]
    Instant,
    Navigation,
    SharedElement,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DetailTransitionFallback {
    #[default]
    None,
    ReducedMotion,
    SourceOffscreen,
    DuplicateId,
    ImageFailed,
    NonGridTrigger,
    Interrupted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetailTrigger {
    CoverCard {
        scope: &'static str,
        index: usize,
        duplicate_count: usize,
    },
    NonGrid,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DetailTransitionTelemetry {
    pub kind: DetailTransitionKind,
    pub fallback: DetailTransitionFallback,
    pub back_kind: DetailTransitionKind,
    pub back_fallback: DetailTransitionFallback,
    pub shared_key: Option<String>,
    pub scope: String,
    pub content_type: ContentType,
    pub path_word: String,
    pub in_flight: bool,
    pub suppress_return_shared: bool,
    pub generation: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GridViewportMetrics {
    pub scroll_y: f32,
    pub viewport_h: f32,
    pub cols: usize,
    pub card_h: f32,
    pub gap: f32,
    pub header_offset: f32,
}

#[derive(Default, Clone, PartialEq)]
pub(super) struct DetailTransitionState(pub(super) DetailTransitionTelemetry);
#[derive(Default, Clone, PartialEq)]
pub(super) struct FailedImagesVersionState(pub(super) u64);
#[derive(Default, Clone, PartialEq)]
pub(super) struct SearchFocusSeqState(pub(super) u64);

pub(super) static FAILED_IMAGES: LazyLock<Mutex<HashSet<String>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));
pub(super) static LAST_DETAIL_TELEMETRY: LazyLock<Mutex<DetailTransitionTelemetry>> =
    LazyLock::new(|| Mutex::new(DetailTransitionTelemetry::default()));
pub(super) static VIEWPORT_METRICS: LazyLock<Mutex<HashMap<String, GridViewportMetrics>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
type CardLayoutEntry = (String, ContentType, String);

pub(super) static CARD_LAYOUT_Y: LazyLock<Mutex<HashMap<CardLayoutEntry, (f32, f32)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
pub(super) static SCOPE_VIEWABLE_RANGE: LazyLock<Mutex<HashMap<String, (usize, usize, f32)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
pub(super) static CHAPTER_GATE: LazyLock<ChapterRequestGate> =
    LazyLock::new(ChapterRequestGate::new);
pub(super) static READER_PREFETCH_PAUSED: AtomicBool = AtomicBool::new(false);
pub(super) static READER_VISIBLE_PATHS: LazyLock<Mutex<HashSet<String>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));
pub(super) static HOOK_CHAPTER_CHANGES: AtomicU64 = AtomicU64::new(0);
pub(super) static HOOK_STALE_CANCELS: AtomicU64 = AtomicU64::new(0);
pub(super) static HOOK_PRIORITIZE_CALLS: AtomicU64 = AtomicU64::new(0);
pub(super) static HOOK_PREFETCH_PAUSE_EVENTS: AtomicU64 = AtomicU64::new(0);
pub(super) static HOOK_BACKGROUND_TRIMS: AtomicU64 = AtomicU64::new(0);
pub(super) static HOOK_LAST_PRIORITIZED: LazyLock<Mutex<Vec<usize>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

pub(super) static CONTENT_CACHE: LazyLock<Mutex<ContentCache>> =
    LazyLock::new(|| Mutex::new(ContentCache::default()));
pub(super) static DISCOVER_REQ_SEQ: AtomicU64 = AtomicU64::new(0);
pub(super) static CAT_OPTS_SEQ: AtomicU64 = AtomicU64::new(0);
pub(super) static CAT_REQ_SEQ: AtomicU64 = AtomicU64::new(0);
pub(super) static RANK_REQ_SEQ: AtomicU64 = AtomicU64::new(0);
pub(super) static SEARCH_REQ_SEQ: AtomicU64 = AtomicU64::new(0);
pub(super) static DETAIL_REQ_SEQ: AtomicU64 = AtomicU64::new(0);
pub(super) static DETAIL_GROUP_SEQ: AtomicU64 = AtomicU64::new(0);
pub(super) static READER_REQ_SEQ: AtomicU64 = AtomicU64::new(0);
pub(super) static SCROLL_TOP_SEQ: AtomicU64 = AtomicU64::new(0);

pub(super) static CHAPTER_PAGES_CACHE: LazyLock<Mutex<HashMap<(String, String), Vec<String>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
pub(super) static IN_FLIGHT_CHAPTER_PAGES: LazyLock<Mutex<HashSet<(String, String)>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));
pub(super) static ACTIVE_DOWNLOAD_WORKERS: AtomicUsize = AtomicUsize::new(0);
pub(super) static DOWNLOAD_SESSION_COMPLETED: AtomicUsize = AtomicUsize::new(0);
pub(super) static DOWNLOAD_SESSION_FAILED: AtomicUsize = AtomicUsize::new(0);
pub(super) const STOP_NONE: u8 = 0;
pub(super) const STOP_PAUSE: u8 = 1;
pub(super) const STOP_CANCEL: u8 = 2;
pub(super) const STOP_DELETE: u8 = 3;

#[derive(Clone)]
pub(super) struct DownloadTaskControl {
    pub(super) cancel: Arc<AtomicBool>,
    pub(super) reason: Arc<AtomicU8>,
}

impl DownloadTaskControl {
    pub(super) fn new() -> Self {
        Self {
            cancel: Arc::new(AtomicBool::new(false)),
            reason: Arc::new(AtomicU8::new(STOP_NONE)),
        }
    }

    pub(super) fn signal_stop(&self, stop_reason: u8) {
        let _ = self.reason.fetch_max(stop_reason, Ordering::AcqRel);
        self.cancel.store(true, Ordering::Release);
    }

    pub(super) fn stop_reason(&self) -> u8 {
        self.reason.load(Ordering::Acquire)
    }

    pub(super) fn is_deleted(&self) -> bool {
        self.stop_reason() == STOP_DELETE
    }
}

pub(super) static DOWNLOAD_PAUSED: AtomicBool = AtomicBool::new(false);
pub(super) static DOWNLOAD_AUTO_PAUSED_BY_BG: AtomicBool = AtomicBool::new(false);
pub(super) static DOWNLOAD_BG_RESUME_GRACE_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
pub(super) static DOWNLOAD_BG_RESUME_SEQ: AtomicU64 = AtomicU64::new(0);
pub(super) const DOWNLOAD_BG_RESUME_GRACE_MS: u64 = 15_000;
pub(super) static DOWNLOAD_CANCEL_FLAGS: LazyLock<Mutex<HashMap<String, DownloadTaskControl>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub(super) fn unix_now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub(super) fn in_bg_resume_grace_window() -> bool {
    crate::downloader::is_app_in_background()
        || unix_now_ms() < DOWNLOAD_BG_RESUME_GRACE_UNTIL_MS.load(Ordering::Acquire)
}

pub(super) fn root_owner() -> Option<Owner> {
    global::<RootOwnerState>().get_untracked().0
}

pub(super) fn spawn_root<T: 'static>(fut: impl std::future::Future<Output = T> + 'static) {
    if let Some(owner) = root_owner() {
        std::mem::drop(owner.run(|| spawn(fut)));
    } else {
        log::warn!("spawn_root called before Matcha store root owner initialized");
    }
}

pub(super) fn set_timeout_root(delay: std::time::Duration, f: impl FnOnce() + 'static) {
    if let Some(owner) = root_owner() {
        std::mem::drop(owner.run(|| set_timeout(delay, f)));
    } else {
        log::warn!("set_timeout_root called before Matcha store root owner initialized");
    }
}

static PROCESS_DEFAULT_DB: LazyLock<Mutex<Option<Arc<Mutex<Database>>>>> =
    LazyLock::new(|| Mutex::new(None));

pub(super) fn current_db() -> Option<Arc<Mutex<Database>>> {
    global::<DbHandle>().get_untracked().0
}

pub fn notices() -> NoticeCenter {
    NoticeCenter::global()
}

pub fn init_with_db_path(db_path: Option<PathBuf>, auto_fetch: bool) {
    global::<RootOwnerState>().set(RootOwnerState(Some(Owner::current())));
    super::images::reset_image_signals_for_new_owner();
    // Guard against Android Activity recreate / hot-restart re-opening an already locked redb file.
    if db_path.is_none() && current_db().is_some() {
        return;
    }
    let cache_root = crate::paths::cache_root_for_db(db_path.as_deref());
    let opened: Result<Arc<Mutex<Database>>, String> = match db_path {
        Some(p) => db::open_at(&p).map(|d| Arc::new(Mutex::new(d))),
        None => {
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
            let (loaded_settings, loc, shelf, shelf_covers, hist, search_hist, dls, manga_modes) = {
                let database = arc.lock();
                let loaded_settings = operations::get_settings(&database).unwrap_or_default();
                let loc = Locale::from_code(&loaded_settings.language);
                let shelf = operations::get_bookshelf(&database).unwrap_or_default();
                let shelf_covers: Vec<String> = shelf.iter().map(|s| s.cover.clone()).collect();
                let hist = operations::get_history(&database).unwrap_or_default();
                let search_hist = operations::get_search_history(&database).unwrap_or_default();
                let mut dls = operations::get_downloads(&database).unwrap_or_default();
                for t in &mut dls {
                    if matches!(
                        t.status,
                        DownloadStatus::Downloading | DownloadStatus::Queued
                    ) {
                        t.status = DownloadStatus::Cancelled;
                        t.error = Some("Interrupted".to_owned());
                        let _ = operations::upsert_download(&database, t);
                    }
                }
                let manga_modes =
                    operations::get_manga_reading_modes(&database).unwrap_or_default();
                (
                    loaded_settings,
                    loc,
                    shelf,
                    shelf_covers,
                    hist,
                    search_hist,
                    dls,
                    manga_modes,
                )
            };
            let init_cache = match crate::cache::init_global(cache_root.clone()) {
                Ok(c) => Some(c),
                Err(e) => {
                    log::warn!(
                        "Cache init failed at {}: {e}; falling back to data_dir/cache",
                        cache_root.display()
                    );
                    let fallback = crate::paths::data_dir().join("cache");
                    if fallback != cache_root {
                        crate::cache::init_global(fallback).ok()
                    } else {
                        None
                    }
                }
            };
            let init_stats = init_cache.as_ref().map(|c| c.stats()).unwrap_or_default();
            FAILED_IMAGES.lock().clear();
            VIEWPORT_METRICS.lock().clear();
            CARD_LAYOUT_Y.lock().clear();
            SCOPE_VIEWABLE_RANGE.lock().clear();
            READER_VISIBLE_PATHS.lock().clear();
            READER_PREFETCH_PAUSED.store(false, Ordering::Release);
            crate::downloader::set_app_in_background(false);
            DOWNLOAD_AUTO_PAUSED_BY_BG.store(false, Ordering::Release);
            DOWNLOAD_BG_RESUME_GRACE_UNTIL_MS.store(0, Ordering::Release);
            *LAST_DETAIL_TELEMETRY.lock() = DetailTransitionTelemetry::default();
            super::keymap::load_persisted_keymap(Some(&arc.lock()));
            batch(|| {
                global::<DbHandle>().set(DbHandle(Some(arc)));
                global::<RouteState>().set(RouteState(Route::Bookshelf));
                global::<RouteStackState>().set(RouteStackState(Vec::new()));
                global::<DetailTransitionState>().set(DetailTransitionState::default());
                global::<SearchFocusSeqState>().set(SearchFocusSeqState(0));
                global::<SettingsState>().set(SettingsState(loaded_settings.clone()));
                global::<ReaderReadingModeState>()
                    .set(ReaderReadingModeState(loaded_settings.reading_mode));
                global::<MangaReadingModesState>().set(MangaReadingModesState(manga_modes));
                global::<LocaleState>().set(LocaleState(loc));
                set_bento_locale(BentoLocale::from_code(loc.as_code()));
                global::<BookshelfState>().set(BookshelfState(shelf));
                global::<DownloadsState>().set(DownloadsState(dls));
                global::<HistoryState>().set(HistoryState(hist));
                global::<SearchHistoryState>().set(SearchHistoryState(search_hist));
                global::<ReaderHudState>().set(ReaderHudState(true));
                global::<CacheStatsState>().set(CacheStatsState(init_stats));
            });
            loaded_settings.theme.apply();
            bento::motion::set_motion_preference(loaded_settings.motion_preference);
            bento::motion::set_haptics_enabled(loaded_settings.haptics_enabled);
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
                super::explore::load_discover();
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

pub(super) fn update_settings(f: impl FnOnce(&mut AppSettings)) {
    let mut next = global::<SettingsState>().get_untracked().0;
    f(&mut next);
    global::<SettingsState>().set(SettingsState(next.clone()));
    if let Some(db_arc) = current_db() {
        let _ = operations::save_settings(&db_arc.lock(), &next);
    }
}
