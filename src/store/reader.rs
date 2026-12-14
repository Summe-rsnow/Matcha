//! Manga & light-novel reader session state, chapter switching, prefetch, and §06 Mochi hooks.

use std::cell::Cell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use mochi::ReaderImageHooks;
use nsh_core::prelude::*;

use crate::db::models::{
    ChapterItem, ContentType, DownloadStatus, PageLayout, ProxyMode, ReadingMode,
};
use crate::db::operations;
use crate::downloader;
use crate::i18n;
use crate::image_loader;
use crate::novel::NovelBlock;
use crate::source;

use super::settings::locale;
use super::state::*;
use super::*;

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

const MAX_CROSS_CHAPTER_PREFETCH_HOPS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChapterPrefetchDir {
    Next,
    Prev,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct MangaPrefetchPlan {
    visible: Vec<usize>,
    ahead: Vec<usize>,
    behind: Vec<usize>,
    next_chapter_count: usize,
    prev_chapter_count: usize,
}

fn compute_manga_prefetch_plan(
    page_idx: usize,
    page_len: usize,
    is_double: bool,
) -> MangaPrefetchPlan {
    if page_len == 0 {
        return MangaPrefetchPlan {
            visible: Vec::new(),
            ahead: Vec::new(),
            behind: Vec::new(),
            next_chapter_count: 0,
            prev_chapter_count: 0,
        };
    }
    let idx = page_idx.min(page_len - 1);
    let current_span = if is_double { 2 } else { 1 };
    let lookahead = if is_double {
        DOUBLE_PAGE_PREFETCH_AHEAD
    } else {
        SINGLE_PAGE_PREFETCH_AHEAD
    };
    let lookbehind = if is_double {
        DOUBLE_PAGE_PREFETCH_BEHIND
    } else {
        SINGLE_PAGE_PREFETCH_BEHIND
    };
    let min_cross = if is_double { 4 } else { 2 };

    let vis_end = idx.saturating_add(current_span).min(page_len);
    let visible = (idx..vis_end).collect();

    let target_end = idx.saturating_add(current_span + lookahead);
    let ahead = (vis_end..target_end.min(page_len)).collect();
    let next_chapter_count = if target_end > page_len {
        (target_end - page_len).max(min_cross)
    } else {
        0
    };

    let behind_start = idx.saturating_sub(lookbehind);
    let behind = (behind_start..idx).rev().collect();
    let prev_chapter_count = if idx < lookbehind {
        (lookbehind - idx).max(min_cross)
    } else {
        0
    };

    MangaPrefetchPlan {
        visible,
        ahead,
        behind,
        next_chapter_count,
        prev_chapter_count,
    }
}

/// Prefetches manga pages around `page_idx` both ahead (4 single / 8 double) and behind
/// (2 single / 4 double), and automatically crosses into adjacent next/previous chapters
/// when the prefetch window reaches either chapter boundary.
pub fn prefetch_manga_around(page_idx: usize) {
    if READER_PREFETCH_PAUSED.load(Ordering::Acquire) {
        return;
    }
    let pages = global::<MangaPagesState>().get_untracked().0;
    if pages.is_empty() {
        return;
    }
    let is_double = global::<SettingsState>().get_untracked().0.layout == PageLayout::Double;
    let plan = compute_manga_prefetch_plan(page_idx, pages.len(), is_double);

    {
        let mut vis = READER_VISIBLE_PATHS.lock();
        for &idx in &plan.visible {
            if let Some(p) = pages.get(idx) {
                vis.insert(p.clone());
            }
        }
    }

    for &idx in &plan.visible {
        if let Some(url) = pages.get(idx) {
            request_content_image_visible(url);
        }
    }
    for &idx in &plan.ahead {
        if let Some(url) = pages.get(idx) {
            request_content_image(url);
        }
    }
    for &idx in &plan.behind {
        if let Some(url) = pages.get(idx) {
            request_content_image(url);
        }
    }

    let ch_idx = global::<ReaderChapterIdxState>().get_untracked().0;
    let pw = global::<ReaderPathWordState>().get_untracked().0;
    if plan.next_chapter_count > 0 {
        prefetch_adjacent_chapter_pages(
            pw.clone(),
            ch_idx + 1,
            ChapterPrefetchDir::Next,
            plan.next_chapter_count,
            MAX_CROSS_CHAPTER_PREFETCH_HOPS,
        );
    }
    if plan.prev_chapter_count > 0 && ch_idx > 0 {
        prefetch_adjacent_chapter_pages(
            pw,
            ch_idx - 1,
            ChapterPrefetchDir::Prev,
            plan.prev_chapter_count,
            MAX_CROSS_CHAPTER_PREFETCH_HOPS,
        );
    }
}

fn enqueue_adjacent_chapter_slice(
    pages: &[String],
    dir: ChapterPrefetchDir,
    count: usize,
) -> usize {
    match dir {
        ChapterPrefetchDir::Next => {
            for url in pages.iter().take(count) {
                request_content_image(url);
            }
        }
        ChapterPrefetchDir::Prev => {
            for url in pages.iter().rev().take(count) {
                request_content_image(url);
            }
        }
    }
    count.saturating_sub(pages.len())
}

fn next_adjacent_chapter_idx(ch_idx: usize, dir: ChapterPrefetchDir) -> Option<usize> {
    match dir {
        ChapterPrefetchDir::Next => ch_idx.checked_add(1),
        ChapterPrefetchDir::Prev => ch_idx.checked_sub(1),
    }
}

fn prefetch_adjacent_chapter_pages(
    path_word: String,
    ch_idx: usize,
    dir: ChapterPrefetchDir,
    count: usize,
    hops_left: usize,
) {
    if READER_PREFETCH_PAUSED.load(Ordering::Acquire) || count == 0 || hops_left == 0 {
        return;
    }
    let Some(chapter_id) = global::<ReaderChaptersState>()
        .with_untracked(|c| c.0.get(ch_idx).map(|ch| ch.id.clone()))
    else {
        return;
    };
    let key = (path_word.clone(), chapter_id.clone());
    if let Some(cached_pages) = CHAPTER_PAGES_CACHE.lock().get(&key).cloned() {
        let remaining = enqueue_adjacent_chapter_slice(&cached_pages, dir, count);
        if remaining > 0
            && let Some(next_idx) = next_adjacent_chapter_idx(ch_idx, dir)
        {
            prefetch_adjacent_chapter_pages(path_word, next_idx, dir, remaining, hops_left - 1);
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
    let gate_epoch = CHAPTER_GATE.current();
    spawn_root(async move {
        let pw_bg = path_word.clone();
        let cid_bg = chapter_id.clone();
        let res = blocking(move || source::get_manga_chapter_pages(&cfg, &pw_bg, &cid_bg)).await;
        IN_FLIGHT_CHAPTER_PAGES.lock().remove(&key);
        if !CHAPTER_GATE.is_current(gate_epoch) {
            HOOK_STALE_CANCELS.fetch_add(1, Ordering::AcqRel);
            return;
        }
        if let Ok(Ok(pages)) = res {
            let remaining = if !READER_PREFETCH_PAUSED.load(Ordering::Acquire) {
                enqueue_adjacent_chapter_slice(&pages, dir, count)
            } else {
                0
            };
            CHAPTER_PAGES_CACHE.lock().insert(key, pages);
            if remaining > 0
                && !READER_PREFETCH_PAUSED.load(Ordering::Acquire)
                && let Some(next_idx) = next_adjacent_chapter_idx(ch_idx, dir)
            {
                prefetch_adjacent_chapter_pages(path_word, next_idx, dir, remaining, hops_left - 1);
            }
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
    let prev_pw = global::<ReaderPathWordState>().get_untracked().0;
    let already_in_reader = matches!(
        cur_route,
        Route::MangaReader { .. } | Route::NovelReader { .. }
    );
    if !already_in_reader {
        global::<ReaderReturnRouteState>().set(ReaderReturnRouteState(Some(cur_route)));
    }
    // Apply per-manga preferred reading mode whenever entering a manga freshly
    // (in-reader mode switches during the same session never overwrite this preference).
    if !already_in_reader || prev_pw != path_word {
        let initial_mode = super::settings::manga_reading_mode_pref_untracked(&path_word)
            .unwrap_or_else(|| global::<SettingsState>().get_untracked().0.reading_mode);
        global::<ReaderReadingModeState>().set(ReaderReadingModeState(initial_mode));
    }
    CHAPTER_GATE.advance();
    READER_VISIBLE_PATHS.lock().clear();
    READER_PREFETCH_PAUSED.store(false, Ordering::Release);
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
        if found.is_none() {
            let cfg = global::<SettingsState>().get_untracked().0;
            if let Some(cached_pages) =
                source::peek_manga_chapter_pages_cached(&cfg, &path_word, &chapter_id)
            {
                let key = (path_word.clone(), chapter_id.clone());
                CHAPTER_PAGES_CACHE.lock().insert(key, cached_pages.clone());
                found = Some(cached_pages);
            }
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
            && global::<ReaderReadingModeState>().get_untracked().0 == ReadingMode::PageFlip;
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
                let requested = if PENDING_MANGA_START_AT_END.swap(false, Ordering::SeqCst) {
                    usize::MAX
                } else {
                    global::<MangaPageIdxState>().get_untracked().0
                };
                let cur_page = resolve_loaded_manga_page(requested, dl.local_files.len());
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
        let requested = if PENDING_MANGA_START_AT_END.swap(false, Ordering::SeqCst) {
            usize::MAX
        } else {
            global::<MangaPageIdxState>().get_untracked().0
        };
        let cur_page = resolve_loaded_manga_page(requested, cached_pages.len());
        batch(|| {
            global::<MangaPageIdxState>().set(MangaPageIdxState(cur_page));
            global::<MangaPagesState>().set(MangaPagesState(cached_pages));
            global::<ReaderErrorState>().set(ReaderErrorState(None));
            global::<ReaderLoadingState>().set(ReaderLoadingState(false));
        });
        prefetch_manga_around(cur_page);
        return;
    }

    let seq = READER_REQ_SEQ.fetch_add(1, Ordering::SeqCst) + 1;
    let cfg = global::<SettingsState>().get_untracked().0;
    let cid_check = chapter_id.clone();
    spawn_root(async move {
        let res = blocking(move || source::get_manga_chapter_pages(&cfg, &path_word, &chapter_id)).await;
        if let Ok(Ok(ref pages)) = res {
            CHAPTER_PAGES_CACHE.lock().insert(key, pages.clone());
        }
        if READER_REQ_SEQ.load(Ordering::SeqCst) != seq
            || !matches!(global::<RouteState>().get_untracked().0, Route::MangaReader { .. })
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
    CHAPTER_GATE.advance();
    READER_VISIBLE_PATHS.lock().clear();
    READER_PREFETCH_PAUSED.store(false, Ordering::Release);

    let preloaded_blocks: Option<Vec<NovelBlock>> = {
        let mut found = None;
        if let Some(db_arc) = current_db() {
            if let Ok(Some(dl)) = operations::get_download(
                &db_arc.lock(),
                ContentType::Novel,
                &path_word,
                &volume_id,
            ) {
                if dl.status == DownloadStatus::Completed {
                    if let Some(ref blocks_path) = dl.novel_blocks_path {
                        if let Ok(raw) = std::fs::read_to_string(blocks_path) {
                            if let Ok(blocks) = serde_json::from_str::<Vec<NovelBlock>>(&raw) {
                                found = Some(blocks);
                            }
                        }
                    }
                }
            }
        }
        if found.is_none() {
            let cfg = global::<SettingsState>().get_untracked().0;
            found = source::peek_novel_volume_content_cached(&cfg, &path_word, &volume_id);
        }
        found
    };

    if let Some(blocks) = preloaded_blocks {
        for b in &blocks {
            if let NovelBlock::Illustration { src, .. } = b {
                request_content_image(src);
            }
        }
        batch(|| {
            global::<ReaderPathWordState>().set(ReaderPathWordState(path_word.clone()));
            global::<ReaderWorkTitleState>().set(ReaderWorkTitleState(title.clone()));
            global::<ReaderWorkCoverState>().set(ReaderWorkCoverState(cover.clone()));
            global::<ReaderChaptersState>().set(ReaderChaptersState(volumes));
            global::<ReaderChapterIdxState>().set(ReaderChapterIdxState(idx));
            global::<ReaderChapterIdState>().set(ReaderChapterIdState(volume_id.clone()));
            global::<NovelBlocksState>().set(NovelBlocksState(blocks));
            global::<NovelOffsetState>().set(NovelOffsetState(initial_offset));
            global::<ReaderLoadingState>().set(ReaderLoadingState(false));
            global::<ReaderErrorState>().set(ReaderErrorState(None));
            global::<ReaderHudState>().set(ReaderHudState(true));
            global::<ReaderCpOpenState>().set(ReaderCpOpenState(false));
            global::<ReaderQsOpenState>().set(ReaderQsOpenState(false));
            global::<RouteState>().set(RouteState(Route::NovelReader {
                path_word: path_word.clone(),
                volume_id: volume_id.clone(),
            }));
        });
        record_history(
            ContentType::Novel,
            &path_word,
            &title,
            &cover,
            &volume_id,
            &vol_name,
            initial_offset,
        );
        return;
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

    let seq = READER_REQ_SEQ.fetch_add(1, Ordering::SeqCst) + 1;
    let cfg = global::<SettingsState>().get_untracked().0;
    let vid_check = volume_id.clone();
    spawn_root(async move {
        let res = blocking(move || source::get_novel_volume_content(&cfg, &path_word, &volume_id)).await;
        if READER_REQ_SEQ.load(Ordering::SeqCst) != seq
            || !matches!(global::<RouteState>().get_untracked().0, Route::NovelReader { .. })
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
    let loc = locale();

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
                notices().notify_bad(i18n::tf(loc, "NoticeSaveFailed", &[("err", &e)]));
                return;
            }
            _ => {
                notices().notify_bad(i18n::t(loc, "NoticeImageNotLoaded"));
                return;
            }
        };

        if bento::shell::is_mobile_platform() {
            let filename = mochi::image_cache::suggested_page_filename(
                &work_title,
                &ch_name,
                page_idx,
                &bytes,
            );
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

            match mochi::image_cache::save_page_bytes_to_dirs(&filename, &bytes, &candidates) {
                Ok(dest) => {
                    let path_s = dest.display().to_string();
                    notices().notify_ok(i18n::tf(loc, "NoticeSavedImage", &[("path", &path_s)]));
                }
                Err(last_err) => {
                    notices().notify_bad(i18n::tf(loc, "NoticeSaveFailed", &[("err", &last_err)]));
                }
            }
        } else {
            match mochi::image_cache::save_page_bytes_dialog(
                &work_title,
                &ch_name,
                page_idx,
                &bytes,
            )
            .await
            {
                Ok(mochi::image_cache::SavePageOutcome::Saved(path)) => {
                    let path_s = path.display().to_string();
                    notices().notify_ok(i18n::tf(loc, "NoticeSavedTo", &[("path", &path_s)]));
                }
                Ok(mochi::image_cache::SavePageOutcome::Cancelled) => {}
                Err(mochi::image_cache::SavePageError::WriteFailed(err_s)) => {
                    notices().notify_bad(i18n::tf(loc, "NoticeSaveFailed", &[("err", &err_s)]));
                }
                Err(mochi::image_cache::SavePageError::DialogFailed(err_s)) => {
                    notices().notify_bad(i18n::tf(
                        loc,
                        "NoticeSaveDialogFailed",
                        &[("err", &err_s)],
                    ));
                }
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

/// Advances or rewinds the active manga reader page by `delta` (`+1` or `-1`), honoring RTL & double-spread.
pub fn manga_step_page(delta: i32) {
    if reader_loading() {
        return;
    }
    let pages = manga_pages();
    if pages.is_empty() {
        return;
    }
    let s = global::<SettingsState>().get_untracked().0;
    let dir = if s.rtl && global::<ReaderReadingModeState>().get_untracked().0 == ReadingMode::PageFlip
    {
        -delta
    } else {
        delta
    };
    let step = if s.layout == PageLayout::Double { 2 } else { 1 };
    let cur = manga_page_index();
    if dir > 0 {
        if cur + step >= pages.len() {
            manga_next_chapter();
        } else {
            set_manga_page_index(cur + step);
        }
    } else if cur == 0 {
        manga_prev_chapter_at_end();
    } else {
        set_manga_page_index(cur.saturating_sub(step));
    }
}

/// Snapshot of §06 [`ReaderImageHooks`] activity for diagnostics and tests.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReaderHookStats {
    pub chapter_change_count: u64,
    pub chapter_gate_epoch: u64,
    pub stale_cancels: u64,
    pub prioritize_calls: u64,
    pub last_prioritized_indices: Vec<usize>,
    pub prefetch_paused: bool,
    pub prefetch_pause_events: u64,
    pub background_trims: u64,
}

/// Returns a snapshot of Matcha's wired [`ReaderImageHooks`] lifecycle & image-budget state.
pub fn reader_hook_stats() -> ReaderHookStats {
    ReaderHookStats {
        chapter_change_count: HOOK_CHAPTER_CHANGES.load(Ordering::Acquire),
        chapter_gate_epoch: CHAPTER_GATE.current(),
        stale_cancels: HOOK_STALE_CANCELS.load(Ordering::Acquire),
        prioritize_calls: HOOK_PRIORITIZE_CALLS.load(Ordering::Acquire),
        last_prioritized_indices: HOOK_LAST_PRIORITIZED.lock().clone(),
        prefetch_paused: READER_PREFETCH_PAUSED.load(Ordering::Acquire),
        prefetch_pause_events: HOOK_PREFETCH_PAUSE_EVENTS.load(Ordering::Acquire),
        background_trims: HOOK_BACKGROUND_TRIMS.load(Ordering::Acquire),
    }
}

/// Builds Matcha's [`mochi::ReaderImageHooks`] connecting chapter-switch cancellation,
/// visible-first request priority, and `Lifecycle::Background` prefetch pause & cache trim.
pub fn reader_image_hooks() -> ReaderImageHooks {
    // Mochi's `on_chapter_change` effect runs once on mount with the initial
    // chapter index. That notification is not a chapter switch: advancing the
    // gate there would invalidate the in-flight chapter-page request started
    // by `open_manga_reader` and leave `ReaderLoadingState(true)` forever.
    let mounted = Rc::new(Cell::new(false));
    ReaderImageHooks {
        on_chapter_change: Some(Rc::new(move |_chapter_idx| {
            if !mounted.replace(true) {
                return;
            }
            CHAPTER_GATE.advance();
            READER_VISIBLE_PATHS.lock().clear();
            HOOK_CHAPTER_CHANGES.fetch_add(1, Ordering::AcqRel);
        })),
        prioritize_visible: Some(Rc::new(|visible| {
            HOOK_PRIORITIZE_CALLS.fetch_add(1, Ordering::AcqRel);
            *HOOK_LAST_PRIORITIZED.lock() = visible.to_vec();
            let pages = global::<MangaPagesState>().get_untracked().0;
            let mut vis_paths = READER_VISIBLE_PATHS.lock();
            vis_paths.clear();
            for &idx in visible {
                if let Some(p) = pages.get(idx) {
                    vis_paths.insert(p.clone());
                }
            }
            let prioritized: Vec<String> = visible
                .iter()
                .filter_map(|&idx| pages.get(idx).cloned())
                .collect();
            drop(vis_paths);
            for url in prioritized {
                request_content_image_visible(&url);
            }
        })),
        on_prefetch_paused: Some(Rc::new(|paused| {
            let prev = READER_PREFETCH_PAUSED.swap(paused, Ordering::AcqRel);
            if prev != paused {
                HOOK_PREFETCH_PAUSE_EVENTS.fetch_add(1, Ordering::AcqRel);
                if !paused
                    && matches!(
                        global::<RouteState>().get_untracked().0,
                        Route::MangaReader { .. }
                    )
                {
                    prefetch_manga_around(global::<MangaPageIdxState>().get_untracked().0);
                }
            }
        })),
        on_background_trim: Some(Rc::new(|| {
            HOOK_BACKGROUND_TRIMS.fetch_add(1, Ordering::AcqRel);
            image_loader::trim_on_background();
            let mut keep_urls: HashSet<String> = global::<BookshelfState>()
                .with_untracked(|b| b.0.iter().map(|x| x.cover.clone()).collect());
            for p in READER_VISIBLE_PATHS.lock().iter() {
                keep_urls.insert(p.clone());
            }
            super::images::trim_ui_image_cache_keeping(&keep_urls);
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefetch_plan_single_page_ahead_and_behind_in_middle() {
        let plan = compute_manga_prefetch_plan(10, 20, false);
        assert_eq!(plan.visible, vec![10]);
        assert_eq!(plan.ahead, vec![11, 12, 13, 14]);
        assert_eq!(plan.behind, vec![9, 8]);
        assert_eq!(plan.next_chapter_count, 0);
        assert_eq!(plan.prev_chapter_count, 0);
    }

    #[test]
    fn prefetch_plan_double_page_doubles_ahead_behind_and_cross_chapter() {
        let mid = compute_manga_prefetch_plan(10, 25, true);
        assert_eq!(mid.visible, vec![10, 11]);
        assert_eq!(mid.ahead, vec![12, 13, 14, 15, 16, 17, 18, 19]);
        assert_eq!(mid.behind, vec![9, 8, 7, 6]);
        assert_eq!(mid.next_chapter_count, 0);
        assert_eq!(mid.prev_chapter_count, 0);

        let start = compute_manga_prefetch_plan(0, 25, true);
        assert_eq!(start.visible, vec![0, 1]);
        assert!(start.behind.is_empty());
        assert_eq!(start.prev_chapter_count, 4);
        assert_eq!(start.next_chapter_count, 0);

        let end = compute_manga_prefetch_plan(22, 25, true);
        assert_eq!(end.visible, vec![22, 23]);
        assert_eq!(end.ahead, vec![24]);
        assert_eq!(end.behind, vec![21, 20, 19, 18]);
        assert_eq!(end.next_chapter_count, 7);
        assert_eq!(end.prev_chapter_count, 0);
    }

    #[test]
    fn prefetch_plan_crosses_both_boundaries_on_short_chapter() {
        let plan = compute_manga_prefetch_plan(0, 1, false);
        assert_eq!(plan.visible, vec![0]);
        assert!(plan.ahead.is_empty());
        assert!(plan.behind.is_empty());
        assert_eq!(plan.next_chapter_count, 4);
        assert_eq!(plan.prev_chapter_count, 2);
    }
}

