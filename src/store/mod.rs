//! Centralized reactive store for Matcha (all `Signal`s strictly private).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};

use bento::shell::{NoticeCenter, ThemeMode};
use bento::updater::{check_latest_release, UpdateStatus};
use bento::{set_bento_locale, AppMeta, BentoLocale};
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;
use parking_lot::Mutex;
use redb::Database;

use crate::db::models::{
    AppSettings, AudienceType, BookshelfItem, ChapterItem, ContentType, FilterOptions, FitMode,
    HistoryItem, HomeFeed, NodeSpeedResult, PageLayout, PagedWorks, ProxyMode, RankDateType,
    ReadingMode, WorkDetail,
};
use crate::db::{self, operations};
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

#[derive(Default, Clone, PartialEq)]
struct RootOwnerState(Option<Owner>);
#[derive(Default, Clone, PartialEq)]
struct RouteState(Route);
#[derive(Default, Clone, PartialEq)]
struct PrevRouteState(Route);
#[derive(Default, Clone, PartialEq)]
struct ContentTypeState(ContentType);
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

// Bookshelf & History
#[derive(Default, Clone, PartialEq)]
struct BookshelfState(Vec<BookshelfItem>);
#[derive(Default, Clone, PartialEq)]
struct BookshelfCheckingState(bool);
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

// Remote Image cache signal
#[derive(Default, Clone, PartialEq)]
struct ImageCacheState(HashMap<String, ImageSrc>);

static IN_FLIGHT_IMAGES: LazyLock<Mutex<HashSet<String>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));

fn root_owner() -> Owner {
    global::<RootOwnerState>()
        .get_untracked()
        .0
        .expect("Matcha store not initialized")
}

fn spawn_root<T: 'static>(fut: impl std::future::Future<Output = T> + 'static) {
    let _ = root_owner().run(|| spawn(fut));
}

fn current_db() -> Option<Arc<Mutex<Database>>> {
    global::<DbHandle>().get_untracked().0
}

pub fn notices() -> NoticeCenter {
    NoticeCenter::global()
}

pub fn init_with_db_path(db_path: Option<PathBuf>, auto_fetch: bool) {
    global::<RootOwnerState>().set(RootOwnerState(Some(Owner::current())));
    let opened = match db_path {
        Some(p) => db::open_at(&p),
        None => db::open_default(),
    };
    match opened {
        Ok(database) => {
            let loaded_settings = operations::get_settings(&database).unwrap_or_default();
            let loc = Locale::from_code(&loaded_settings.language);
            let shelf = operations::get_bookshelf(&database).unwrap_or_default();
            let hist = operations::get_history(&database).unwrap_or_default();
            let arc = Arc::new(Mutex::new(database));
            batch(|| {
                global::<DbHandle>().set(DbHandle(Some(arc)));
                global::<SettingsState>().set(SettingsState(loaded_settings.clone()));
                global::<LocaleState>().set(LocaleState(loc));
                set_bento_locale(BentoLocale::from_code(loc.as_code()));
                global::<BookshelfState>().set(BookshelfState(shelf));
                global::<HistoryState>().set(HistoryState(hist));
                global::<ReaderHudState>().set(ReaderHudState(true));
            });
            loaded_settings.theme.apply();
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

pub fn set_locale(loc: Locale) {
    global::<LocaleState>().set(LocaleState(loc));
    set_bento_locale(BentoLocale::from_code(loc.as_code()));
    update_settings(|s| s.language = loc.as_code().to_owned());
}

pub fn set_content_type(ct: ContentType) {
    if global::<ContentTypeState>().get_untracked().0 == ct {
        return;
    }
    global::<ContentTypeState>().set(ContentTypeState(ct));
    match global::<RouteState>().get_untracked().0 {
        Route::Discover => load_discover(),
        Route::Category => {
            batch(|| {
                global::<CatThemeState>().set(CatThemeState(String::new()));
                global::<CatRegionState>().set(CatRegionState(String::new()));
            });
            load_category_options_and_works();
        }
        Route::Rank => load_ranks(false),
        Route::Search => {
            let q = global::<SearchQueryState>().get_untracked().0;
            if !q.trim().is_empty() {
                run_search(q, false);
            }
        }
        _ => {}
    }
}

pub fn navigate(next: Route) {
    let cur = global::<RouteState>().get_untracked().0;
    if matches!(
        cur,
        Route::Discover | Route::Category | Route::Rank | Route::Bookshelf | Route::History | Route::Search
    ) && matches!(next, Route::Detail { .. })
    {
        global::<PrevRouteState>().set(PrevRouteState(cur));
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
    navigate(prev);
}

pub fn go_back_from_reader() {
    if let Some(d) = global::<DetailState>().get_untracked().0 {
        global::<RouteState>().set(RouteState(Route::Detail {
            content_type: d.content_type,
            path_word: d.path_word,
        }));
    } else {
        navigate(Route::Discover);
    }
}

// ── Remote Images ────────────────────────────────────────────────────────────

pub fn image_src_for(url: &str) -> Option<ImageSrc> {
    global::<ImageCacheState>().with(|m| m.0.get(url).cloned())
}

pub fn request_image(url: &str) {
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
        let res = blocking(move || image_loader::fetch_image_src(&cfg, &u_bg)).await;
        IN_FLIGHT_IMAGES.lock().remove(&u);
        if let Ok(Ok(src)) = res {
            global::<ImageCacheState>().update(|m| {
                m.0.insert(u, src);
            });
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
    let ct = global::<ContentTypeState>().get_untracked().0;
    let cfg = global::<SettingsState>().get_untracked().0;
    batch(|| {
        global::<DiscoverLoadingState>().set(DiscoverLoadingState(true));
        global::<DiscoverErrorState>().set(DiscoverErrorState(None));
    });
    spawn_root(async move {
        let res = blocking(move || source::get_home(&cfg, ct)).await;
        if global::<ContentTypeState>().get_untracked().0 != ct {
            return;
        }
        match res {
            Ok(Ok(feed)) => batch(|| {
                global::<DiscoverFeedState>().set(DiscoverFeedState(Some(feed)));
                global::<DiscoverErrorState>().set(DiscoverErrorState(None));
                global::<DiscoverLoadingState>().set(DiscoverLoadingState(false));
            }),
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
    global::<CatLoadingState>().set(CatLoadingState(true));
    spawn_root(async move {
        let cfg2 = cfg.clone();
        let opts = blocking(move || source::get_filter_options(&cfg2, ct)).await;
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
    let offset = if append {
        global::<CatWorksState>().get_untracked().0.items.len()
    } else {
        0
    };
    global::<CatLoadingState>().set(CatLoadingState(true));
    spawn_root(async move {
        let res = blocking(move || source::filter_works(&cfg, ct, &theme, &region, &ord, offset, 24)).await;
        if global::<ContentTypeState>().get_untracked().0 != ct {
            return;
        }
        if let Ok(Ok(mut page)) = res {
            if append {
                let mut cur = global::<CatWorksState>().get_untracked().0;
                cur.items.extend(page.items);
                cur.total = page.total;
                page = cur;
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
    let offset = if append {
        global::<RankWorksState>().get_untracked().0.items.len()
    } else {
        0
    };
    global::<RankLoadingState>().set(RankLoadingState(true));
    spawn_root(async move {
        let res = blocking(move || source::get_ranks(&cfg, ct, d, a, offset, 24)).await;
        if global::<ContentTypeState>().get_untracked().0 != ct {
            return;
        }
        if let Ok(Ok(mut page)) = res {
            if append {
                let mut cur = global::<RankWorksState>().get_untracked().0;
                cur.items.extend(page.items);
                cur.total = page.total;
                page = cur;
            }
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
    let offset = if append {
        global::<SearchWorksState>().get_untracked().0.items.len()
    } else {
        0
    };
    global::<SearchLoadingState>().set(SearchLoadingState(true));
    spawn_root(async move {
        let res = blocking(move || source::search_works(&cfg, ct, &keyword, offset, 24)).await;
        if let Ok(Ok(mut page)) = res {
            if append {
                let mut cur = global::<SearchWorksState>().get_untracked().0;
                cur.items.extend(page.items);
                cur.total = page.total;
                page = cur;
            }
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

pub fn toggle_bookshelf_for_detail() {
    let Some(detail) = global::<DetailState>().get_untracked().0 else {
        return;
    };
    let Some(db_arc) = current_db() else {
        return;
    };
    let loc = locale();
    if is_in_bookshelf(detail.content_type, &detail.path_word) {
        let _ = operations::remove_bookshelf(&db_arc.lock(), detail.content_type, &detail.path_word);
        reload_shelf_and_history();
        notices().notify_info(i18n::t(loc, "NoticeRemovedShelf"));
    } else {
        let item = BookshelfItem {
            content_type: detail.content_type,
            path_word: detail.path_word,
            title: detail.title,
            cover: detail.cover,
            authors: detail.authors.into_iter().map(|a| a.name).collect(),
            status_display: detail.status_display,
            last_known_chapter_id: detail.last_chapter_id,
            last_known_chapter_name: detail.last_chapter_name,
            has_update: false,
            added_at: chrono::Utc::now().to_rfc3339(),
        };
        let _ = operations::upsert_bookshelf(&db_arc.lock(), &item);
        reload_shelf_and_history();
        notices().notify_ok(i18n::t(loc, "NoticeAddedShelf"));
    }
}

pub fn remove_from_bookshelf(ct: ContentType, path_word: String) {
    if let Some(db_arc) = current_db() {
        let _ = operations::remove_bookshelf(&db_arc.lock(), ct, &path_word);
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
        let updated_count = blocking(move || {
            let mut found = 0usize;
            for mut item in items {
                if let Ok(detail) = source::get_work_detail(&cfg, item.content_type, &item.path_word) {
                    let latest_id = detail.last_chapter_id.clone();
                    if latest_id.is_some() && latest_id != item.last_known_chapter_id {
                        item.has_update = true;
                        item.last_known_chapter_id = latest_id;
                        item.last_known_chapter_name = detail.last_chapter_name;
                        let _ = operations::upsert_bookshelf(&db_arc.lock(), &item);
                        found += 1;
                    }
                }
            }
            found
        })
        .await
        .unwrap_or(0);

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

pub fn open_detail(ct: ContentType, path_word: String) {
    batch(|| {
        global::<DetailState>().set(DetailState(None));
        global::<DetailChaptersState>().set(DetailChaptersState(Vec::new()));
        global::<DetailErrorState>().set(DetailErrorState(None));
        global::<DetailLoadingState>().set(DetailLoadingState(true));
    });
    navigate(Route::Detail {
        content_type: ct,
        path_word: path_word.clone(),
    });
    let cfg = global::<SettingsState>().get_untracked().0;
    spawn_root(async move {
        let pw = path_word.clone();
        let cfg2 = cfg.clone();
        let res = blocking(move || {
            let detail = source::get_work_detail(&cfg2, ct, &pw)?;
            let default_group = detail
                .groups
                .first()
                .map(|g| g.path_word.clone())
                .unwrap_or_else(|| "default".to_owned());
            let chapters = source::get_chapters(&cfg2, ct, &pw, &default_group).unwrap_or_default();
            Ok::<_, String>((detail, default_group, chapters))
        })
        .await;
        match res {
            Ok(Ok((detail, grp, chs))) => batch(|| {
                global::<DetailState>().set(DetailState(Some(detail)));
                global::<DetailGroupState>().set(DetailGroupState(grp));
                global::<DetailChaptersState>().set(DetailChaptersState(chs));
                global::<DetailLoadingState>().set(DetailLoadingState(false));
            }),
            Ok(Err(e)) => batch(|| {
                global::<DetailErrorState>().set(DetailErrorState(Some(e)));
                global::<DetailLoadingState>().set(DetailLoadingState(false));
            }),
            Err(e) => batch(|| {
                global::<DetailErrorState>().set(DetailErrorState(Some(e.to_string())));
                global::<DetailLoadingState>().set(DetailLoadingState(false));
            }),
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
    let pw = global::<ReaderPathWordState>().get_untracked().0;
    let cid = global::<ReaderChapterIdState>().get_untracked().0;
    let title = global::<ReaderWorkTitleState>().get_untracked().0;
    let cover = global::<ReaderWorkCoverState>().get_untracked().0;
    let ch_name = global::<ReaderChaptersState>()
        .with_untracked(|c| c.0.iter().find(|x| x.id == cid).map(|x| x.name.clone()).unwrap_or_default());
    record_history(ContentType::Manga, &pw, &title, &cover, &cid, &ch_name, idx);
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
    batch(|| {
        global::<ReaderPathWordState>().set(ReaderPathWordState(path_word.clone()));
        global::<ReaderWorkTitleState>().set(ReaderWorkTitleState(title.clone()));
        global::<ReaderWorkCoverState>().set(ReaderWorkCoverState(cover.clone()));
        global::<ReaderChaptersState>().set(ReaderChaptersState(chapters));
        global::<ReaderChapterIdxState>().set(ReaderChapterIdxState(idx));
        global::<ReaderChapterIdState>().set(ReaderChapterIdState(chapter_id.clone()));
        global::<MangaPagesState>().set(MangaPagesState(Vec::new()));
        global::<MangaPageIdxState>().set(MangaPageIdxState(initial_page));
        global::<MangaZoomState>().set(MangaZoomState(1.0));
        global::<ReaderLoadingState>().set(ReaderLoadingState(true));
        global::<ReaderErrorState>().set(ReaderErrorState(None));
        global::<ReaderHudState>().set(ReaderHudState(true));
        global::<ReaderCpOpenState>().set(ReaderCpOpenState(false));
        global::<ReaderQsOpenState>().set(ReaderQsOpenState(false));
        global::<RouteState>().set(RouteState(Route::MangaReader {
            path_word: path_word.clone(),
            chapter_id: chapter_id.clone(),
        }));
    });
    record_history(ContentType::Manga, &path_word, &title, &cover, &chapter_id, &ch_name, initial_page);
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

pub fn manga_next_chapter() {
    let idx = global::<ReaderChapterIdxState>().get_untracked().0;
    if let Some(ch) = global::<ReaderChaptersState>().with_untracked(|c| c.0.get(idx + 1).cloned()) {
        switch_manga_chapter(ch.id);
    }
}

fn load_manga_pages_async(path_word: String, chapter_id: String) {
    let cfg = global::<SettingsState>().get_untracked().0;
    let cid_check = chapter_id.clone();
    spawn_root(async move {
        let res = blocking(move || source::get_manga_chapter_pages(&cfg, &path_word, &chapter_id)).await;
        if global::<ReaderChapterIdState>().get_untracked().0 != cid_check {
            return;
        }
        match res {
            Ok(Ok(pages)) => {
                for url in pages.iter().take(4) {
                    request_image(url);
                }
                batch(|| {
                    global::<MangaPagesState>().set(MangaPagesState(pages));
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

pub fn novel_next_volume() {
    let idx = global::<ReaderChapterIdxState>().get_untracked().0;
    if let Some(v) = global::<ReaderChaptersState>().with_untracked(|c| c.0.get(idx + 1).cloned()) {
        switch_novel_volume(v.id);
    }
}

fn load_novel_volume_async(path_word: String, volume_id: String) {
    let cfg = global::<SettingsState>().get_untracked().0;
    let vid_check = volume_id.clone();
    spawn_root(async move {
        let res = blocking(move || source::get_novel_volume_content(&cfg, &path_word, &volume_id)).await;
        if global::<ReaderChapterIdState>().get_untracked().0 != vid_check {
            return;
        }
        match res {
            Ok(Ok(blocks)) => {
                for b in &blocks {
                    if let NovelBlock::Illustration { src, .. } = b {
                        request_image(src);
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
}
pub fn set_fit_mode(f: FitMode) {
    update_settings(|s| s.fit_mode = f);
}
pub fn set_rtl(v: bool) {
    update_settings(|s| s.rtl = v);
}
pub fn set_convert_t2s(v: bool) {
    update_settings(|s| s.convert_t2s = v);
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
pub fn set_novel_font_size(sz: u32) {
    update_settings(|s| s.novel_font_size = sz.clamp(14, 32));
}
pub fn set_novel_line_height_pct(pct: u32) {
    update_settings(|s| s.novel_line_height_pct = pct.clamp(130, 240));
}
pub fn set_novel_padding(pad: u32) {
    update_settings(|s| s.novel_padding = pad.clamp(16, 120));
}
pub fn set_novel_convert_sc(v: bool) {
    update_settings(|s| s.novel_convert_sc = v);
}

pub fn save_network_settings(
    api_host: String,
    web_host: String,
    cdn_region: u8,
    proxy_mode: ProxyMode,
    proxy_host: String,
    proxy_port: u16,
) {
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
    source::reset_host_health();
    notices().notify_ok(i18n::t(locale(), "NoticeNetSaved"));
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
            global::<SpeedTestResultsState>().set(SpeedTestResultsState(list));
        }
        global::<SpeedTestRunningState>().set(SpeedTestRunningState(false));
    });
}
