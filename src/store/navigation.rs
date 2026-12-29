//! Navigation state, real mobile back-stack, scroll memory, floating dock visibility,
//! and global mobile action-sheet controller.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::SyncMutex as Mutex;
use bento::ui::ActionSheetItem;
use nsh_core::prelude::*;

use crate::db::models::ContentType;

use super::state::{
    CatLoadingState, CatThemesExpandedState, CatWorksState, CategoryFilterSheetOpenState,
    ConfirmDialogPayload, ConfirmDialogState, ContentTypeState, DetailMoreSheetOpenState,
    DetailState, DiscoverBannerIdxState, DiscoverSlotsState, DownloadFilter, DownloadFilterState,
    DownloadsManageModeState, DownloadsSelectedWorkState, FilterOptsLoadingState, FilterOptsState,
    MobileActionSheetPayload, MobileActionSheetState, MobileBottomBarVisibleState,
    PrevContentTypeState, PrevRouteState, RankLoadingState, RankWorksState, ReaderChapterIdState,
    ReaderCpOpenState, ReaderErrorState, ReaderHudState, ReaderLoadingState, ReaderQsOpenState,
    ReaderReturnRouteState, Route, RouteStackState, RouteState, SCROLL_TOP_SEQ, ScrollTopTickState,
    SearchFocusSeqState, SettingsSection, SettingsSectionState, ShelfFilter, ShelfFilterState,
};

static SCROLL_OFFSETS: LazyLock<Mutex<HashMap<String, f32>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static ACTION_SHEET_SEQ: AtomicU64 = AtomicU64::new(1);
static CONFIRM_DIALOG_SEQ: AtomicU64 = AtomicU64::new(1);

pub fn mobile_bottom_bar_visible() -> bool {
    global::<MobileBottomBarVisibleState>().get().0
}

pub fn set_mobile_bottom_bar_visible(visible: bool) {
    let sig = global::<MobileBottomBarVisibleState>();
    if sig.get_untracked().0 != visible {
        sig.set(MobileBottomBarVisibleState(visible));
    }
}

pub fn downloads_manage_mode() -> bool {
    global::<DownloadsManageModeState>().get().0
}

pub fn set_downloads_manage_mode(active: bool) {
    let sig = global::<DownloadsManageModeState>();
    if sig.get_untracked().0 != active {
        sig.set(DownloadsManageModeState(active));
    }
    if !active {
        set_mobile_bottom_bar_visible(true);
    }
}

pub fn downloads_selected_work() -> Option<(ContentType, String)> {
    global::<DownloadsSelectedWorkState>().get().0
}

pub fn set_downloads_selected_work(work: Option<(ContentType, String)>) {
    let sig = global::<DownloadsSelectedWorkState>();
    if sig.get_untracked().0 != work {
        sig.set(DownloadsSelectedWorkState(work));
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
        if clamped <= 16.0 {
            set_mobile_bottom_bar_visible(true);
        } else if let Some(prev_y) = prev {
            if clamped > prev_y + 12.0 {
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
pub fn settings_section() -> SettingsSection {
    global::<SettingsSectionState>().get().0
}
pub fn set_settings_section(sec: SettingsSection) {
    global::<SettingsSectionState>().set(SettingsSectionState(sec));
    if sec == SettingsSection::Storage {
        super::settings::refresh_cache_stats();
    }
}

/// Reactive scroll-to-top counter for a specific scroll container key.
pub fn scroll_top_tick(key: &str) -> u64 {
    let (k, seq) = global::<ScrollTopTickState>().get().0;
    if k == key { seq } else { 0 }
}

/// Triggers a smooth scroll-to-top on the scroll container registered under `key`.
pub fn trigger_scroll_top(key: &str) {
    let next = SCROLL_TOP_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    SCROLL_OFFSETS.lock().insert(key.to_owned(), 0.0);
    set_mobile_bottom_bar_visible(true);
    global::<ScrollTopTickState>().set(ScrollTopTickState((key.to_owned(), next)));
}

/// Handles tapping an Explore tab (`Discover`, `Category`, `Rank`):
/// - If on another route, navigates directly to `target`.
/// - If already on `target` and scrolled down, scrolls back to the top.
/// - If already on `target` at the top, triggers an immediate refresh with visual feedback.
pub fn on_explore_tab_tap(target: Route) {
    let cur = global::<RouteState>().get_untracked().0;
    if cur != target {
        navigate(target);
        return;
    }
    let key = match target {
        Route::Discover => "discover",
        Route::Category => "category",
        Route::Rank => "rank",
        _ => return,
    };
    if scroll_offset(key) > 4.0 {
        trigger_scroll_top(key);
        return;
    }
    match target {
        Route::Discover => super::explore::refresh_discover(),
        Route::Category => super::explore::load_category_options_and_works(),
        Route::Rank => super::explore::load_ranks(false),
        _ => {}
    }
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

// ── Global Mobile Action Sheet ───────────────────────────────────────────────

pub fn active_action_sheet() -> Option<MobileActionSheetPayload> {
    global::<MobileActionSheetState>().get().0
}

pub fn open_action_sheet(
    title: impl Into<SharedString>,
    subtitle: Option<SharedString>,
    items: impl Fn() -> Vec<ActionSheetItem> + 'static,
) {
    let id = ACTION_SHEET_SEQ.fetch_add(1, Ordering::Relaxed);
    global::<MobileActionSheetState>().set(MobileActionSheetState(Some(
        MobileActionSheetPayload {
            id,
            title: title.into(),
            subtitle,
            items: Rc::new(items),
        },
    )));
}

pub fn close_action_sheet() -> bool {
    let sig = global::<MobileActionSheetState>();
    if sig.get_untracked().0.is_some() {
        sig.set(MobileActionSheetState(None));
        true
    } else {
        false
    }
}

// ── Global Confirm Dialog & Page Bottom Sheets ───────────────────────────────

pub fn active_confirm_dialog() -> Option<ConfirmDialogPayload> {
    global::<ConfirmDialogState>().get().0
}

pub fn open_confirm_dialog(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    confirm_label: impl Into<SharedString>,
    confirm_kind: bento::ui::ButtonKind,
    danger_icon: bool,
    on_confirm: impl Fn() + 'static,
) {
    let id = CONFIRM_DIALOG_SEQ.fetch_add(1, Ordering::Relaxed);
    global::<ConfirmDialogState>().set(ConfirmDialogState(Some(ConfirmDialogPayload {
        id,
        title: title.into(),
        description: description.into(),
        confirm_label: confirm_label.into(),
        confirm_kind,
        danger_icon,
        on_confirm: Rc::new(on_confirm),
    })));
}

pub fn close_confirm_dialog() -> bool {
    let sig = global::<ConfirmDialogState>();
    if sig.get_untracked().0.is_some() {
        sig.set(ConfirmDialogState(None));
        true
    } else {
        false
    }
}

pub fn detail_more_sheet_open() -> bool {
    global::<DetailMoreSheetOpenState>().get().0
}

pub fn set_detail_more_sheet_open(open: bool) {
    global::<DetailMoreSheetOpenState>().set(DetailMoreSheetOpenState(open));
}

pub fn close_detail_more_sheet() -> bool {
    let sig = global::<DetailMoreSheetOpenState>();
    if sig.get_untracked().0 {
        sig.set(DetailMoreSheetOpenState(false));
        true
    } else {
        false
    }
}

pub fn category_filter_sheet_open() -> bool {
    global::<CategoryFilterSheetOpenState>().get().0
}

pub fn set_category_filter_sheet_open(open: bool) {
    global::<CategoryFilterSheetOpenState>().set(CategoryFilterSheetOpenState(open));
}

pub fn close_category_filter_sheet() -> bool {
    let sig = global::<CategoryFilterSheetOpenState>();
    if sig.get_untracked().0 {
        sig.set(CategoryFilterSheetOpenState(false));
        true
    } else {
        false
    }
}

// ── Routes & Navigation Stack ────────────────────────────────────────────────

pub fn route() -> Route {
    global::<RouteState>().get().0
}

pub fn reader_return_route() -> Option<Route> {
    global::<ReaderReturnRouteState>().get().0
}

/// Returns `true` when the Detail screen is active or kept mounted beneath an
/// immersive reader launched from Detail, so exiting the reader fades directly
/// back into the intact Detail page without flashing the previous tab behind it.
pub fn is_detail_mounted() -> bool {
    let r = route();
    matches!(r, Route::Detail { .. })
        || (r.is_reader() && matches!(reader_return_route(), Some(Route::Detail { .. })))
}

pub fn active_tab_route() -> Route {
    match route() {
        Route::Detail { .. } | Route::MangaReader { .. } | Route::NovelReader { .. } => {
            global::<PrevRouteState>().get().0
        }
        other => other,
    }
}

fn trigger_lazy_load_for_route(next: &Route) {
    let ct = global::<ContentTypeState>().get_untracked().0;
    match next {
        Route::Discover => {
            if !global::<DiscoverSlotsState>()
                .get_untracked()
                .0
                .has_started_for(ct)
            {
                super::explore::load_discover();
            }
        }
        Route::Category => {
            let need_opts = global::<FilterOptsState>()
                .get_untracked()
                .0
                .themes
                .is_empty()
                && !global::<FilterOptsLoadingState>().get_untracked().0;
            let need_works = global::<CatWorksState>().get_untracked().0.items.is_empty()
                && !global::<CatLoadingState>().get_untracked().0;
            if need_opts && need_works {
                super::explore::load_category_options_and_works();
            } else if need_opts {
                super::explore::load_category_options(false);
            } else if need_works {
                super::explore::load_category_works(false);
            }
        }
        Route::Rank => {
            if global::<RankWorksState>()
                .get_untracked()
                .0
                .items
                .is_empty()
                && !global::<RankLoadingState>().get_untracked().0
            {
                super::explore::load_ranks(false);
            }
        }
        Route::Settings => {
            super::settings::refresh_cache_stats();
        }
        _ => {}
    }
}

fn is_primary_tab(r: &Route) -> bool {
    matches!(
        r,
        Route::Bookshelf | Route::Discover | Route::Downloads | Route::Settings
    )
}

fn record_history_transition(cur: &Route, cur_ct: ContentType, next: &Route) {
    if cur == next || next.is_reader() {
        return;
    }
    let stack_sig = global::<RouteStackState>();
    if matches!(next, Route::Bookshelf) {
        stack_sig.set(RouteStackState(Vec::new()));
        return;
    }
    // Switching laterally within Explore subtabs does not stack redundant entries.
    if cur.is_explore() && next.is_explore() {
        return;
    }
    stack_sig.update(|s| {
        if is_primary_tab(next) {
            // Keep Bookshelf as root when hopping between primary tabs.
            s.0.clear();
            s.0.push((Route::Bookshelf, cur_ct));
        } else {
            if s.0.last().map(|(r, _)| r) != Some(cur) {
                s.0.push((cur.clone(), cur_ct));
            }
            if s.0.len() > 24 {
                s.0.remove(0);
            }
        }
    });
}

pub fn navigate(next: Route) {
    set_downloads_manage_mode(false);
    if !matches!(next, Route::Downloads) {
        set_downloads_selected_work(None);
    }
    set_mobile_bottom_bar_visible(true);
    close_action_sheet();
    close_confirm_dialog();
    close_detail_more_sheet();
    close_category_filter_sheet();
    let cur = global::<RouteState>().get_untracked().0;
    let cur_ct = global::<ContentTypeState>().get_untracked().0;

    if !cur.is_reader()
        && !matches!(cur, Route::Detail { .. })
        && matches!(next, Route::Detail { .. })
    {
        batch(|| {
            global::<PrevRouteState>().set(PrevRouteState(cur.clone()));
            global::<PrevContentTypeState>().set(PrevContentTypeState(cur_ct));
        });
    }

    record_history_transition(&cur, cur_ct, &next);
    global::<RouteState>().set(RouteState(next.clone()));
    trigger_lazy_load_for_route(&next);
}

fn navigate_without_push(target: Route, target_ct: Option<ContentType>) {
    set_downloads_manage_mode(false);
    set_mobile_bottom_bar_visible(true);
    close_action_sheet();
    close_confirm_dialog();
    close_detail_more_sheet();
    close_category_filter_sheet();
    if let Some(ct) = target_ct
        && global::<ContentTypeState>().get_untracked().0 != ct
    {
        super::settings::set_content_type(ct);
    }
    global::<RouteState>().set(RouteState(target.clone()));
    trigger_lazy_load_for_route(&target);
}

pub fn go_back_from_detail() {
    let popped = {
        let mut popped_val = None;
        global::<RouteStackState>().update(|s| {
            popped_val = s.0.pop();
        });
        popped_val
    };
    if let Some((prev, prev_ct)) = popped {
        super::detail::plan_back_from_detail_transition(&prev);
        navigate_without_push(prev, Some(prev_ct));
    } else {
        let prev = global::<PrevRouteState>().get_untracked().0;
        let prev_ct = global::<PrevContentTypeState>().get_untracked().0;
        super::detail::plan_back_from_detail_transition(&prev);
        navigate_without_push(prev, Some(prev_ct));
    }
}

/// Reactive sequence counter bumped when desktop `search.focus` (`Ctrl+F` / `Cmd+F`) fires.
pub fn search_focus_seq() -> u64 {
    global::<SearchFocusSeqState>().get().0
}

/// Requests focus on the search input (desktop title bar or mobile search bar).
pub fn request_search_focus() {
    if matches!(
        global::<RouteState>().get_untracked().0,
        Route::MangaReader { .. } | Route::NovelReader { .. }
    ) {
        return;
    }
    global::<SearchFocusSeqState>().update(|s| s.0 = s.0.wrapping_add(1));
}

/// Refreshes the active screen's data (`app.refresh` desktop shortcut).
pub fn refresh_current_view() {
    match global::<RouteState>().get_untracked().0 {
        Route::Bookshelf => super::bookshelf::check_bookshelf_updates(),
        Route::Discover => super::explore::refresh_discover(),
        Route::Category => super::explore::load_category_options_and_works(),
        Route::Rank => super::explore::load_ranks(false),
        Route::Search => {
            let q = super::explore::search_query();
            if !q.trim().is_empty() {
                super::explore::run_search(q, false);
            }
        }
        Route::Detail { .. } => super::detail::refresh_detail(),
        Route::Settings => super::settings::refresh_cache_stats_manual(),
        Route::Downloads
        | Route::History
        | Route::MangaReader { .. }
        | Route::NovelReader { .. } => {}
    }
}

/// Pops one navigation level (`navigation.back` desktop shortcut).
pub fn navigate_back() {
    let _ = handle_mobile_back();
}

pub fn go_back_from_reader() {
    super::reader::clear_pending_novel_start_at_end();
    super::history::flush_pending_history_async();
    let return_route = global::<ReaderReturnRouteState>().get_untracked().0;
    let target = if let Some(prev) = return_route {
        prev
    } else if let Some(d) = global::<DetailState>().get_untracked().0 {
        Route::Detail {
            content_type: d.content_type,
            path_word: d.path_word,
        }
    } else {
        Route::Bookshelf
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
    set_mobile_bottom_bar_visible(true);
}

/// Handles Android hardware/gesture back press following a real navigation stack.
///
/// Returns `true` if handled inside Matcha, or `false` when already on the root
/// [`Route::Bookshelf`] screen so the OS can exit/minimize the app.
pub fn handle_mobile_back() -> bool {
    if close_confirm_dialog() {
        return true;
    }
    if close_action_sheet() {
        return true;
    }
    if close_detail_more_sheet() {
        return true;
    }
    if close_category_filter_sheet() {
        return true;
    }
    if super::settings::about_open() {
        super::settings::set_about_open(false);
        return true;
    }
    match global::<RouteState>().get_untracked().0 {
        Route::MangaReader { .. } | Route::NovelReader { .. } => {
            if !super::reader::close_reader_popovers() {
                go_back_from_reader();
            }
            true
        }
        Route::Detail { .. } => {
            go_back_from_detail();
            true
        }
        Route::Bookshelf => false,
        Route::Downloads if downloads_manage_mode() => {
            set_downloads_manage_mode(false);
            true
        }
        Route::Downloads if downloads_selected_work().is_some() => {
            set_downloads_selected_work(None);
            set_download_filter(DownloadFilter::All);
            true
        }
        _ => {
            let popped = {
                let mut val = None;
                global::<RouteStackState>().update(|s| {
                    val = s.0.pop();
                });
                val
            };
            if let Some((prev, prev_ct)) = popped {
                navigate_without_push(prev, Some(prev_ct));
            } else {
                navigate_without_push(Route::Bookshelf, None);
            }
            true
        }
    }
}
