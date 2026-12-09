//! Manga & light-novel reader session state, chapter switching, and prefetch.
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

