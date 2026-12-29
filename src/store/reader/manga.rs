//! Manga reader session lifecycle, chapter navigation, zoom, and page stepping.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use nsh_core::prelude::*;

use crate::db::models::{ChapterItem, ContentType, DownloadStatus, PageLayout, ReadingMode};
use crate::db::operations;
use crate::source;

use super::prefetch::prefetch_manga_around;
use super::reader_loading;
use crate::store::settings::manga_reading_mode_pref_untracked;
use crate::store::state::*;
use crate::store::*;

static PENDING_MANGA_START_AT_END: AtomicBool = AtomicBool::new(false);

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
    let ch_name = global::<ReaderChaptersState>().with_untracked(|c| {
        c.0.iter()
            .find(|x| x.id == cid)
            .map(|x| x.name.clone())
            .unwrap_or_default()
    });
    record_history(ContentType::Manga, &pw, &title, &cover, &cid, &ch_name, idx);
}

pub fn manga_zoom() -> f32 {
    global::<MangaZoomState>().get().0
}

pub fn set_manga_zoom(z: f32) {
    global::<MangaZoomState>().set(MangaZoomState(z.clamp(0.5, 3.0)));
}

pub fn open_manga_reader(
    path_word: String,
    title: String,
    cover: String,
    chapters: Vec<ChapterItem>,
    chapter_id: String,
    initial_page: usize,
) {
    let idx = chapters
        .iter()
        .position(|c| c.id == chapter_id)
        .unwrap_or(0);
    let ch_name = chapters
        .get(idx)
        .map(|c| c.name.clone())
        .unwrap_or_default();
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
        let initial_mode = manga_reading_mode_pref_untracked(&path_word)
            .unwrap_or_else(|| global::<SettingsState>().get_untracked().0.reading_mode);
        global::<ReaderReadingModeState>().set(ReaderReadingModeState(initial_mode));
    }
    CHAPTER_GATE.advance();
    READER_VISIBLE_PATHS.lock().clear();
    READER_PREFETCH_PAUSED.store(false, Ordering::Release);
    let start_at_end = initial_page == usize::MAX;

    // Check whether a completed offline download exists BEFORE consulting remote memory/API
    // caches so downloaded chapters are always preferred (especially offline).
    let has_offline_download = global::<DownloadsState>().with_untracked(|d| {
        let key =
            crate::db::models::DownloadTask::task_key(ContentType::Manga, &path_word, &chapter_id);
        d.0.iter().any(|t| {
            t.id == key && t.status == DownloadStatus::Completed && !t.local_files.is_empty()
        })
    });

    // Resolve cached chapter pages synchronously ONLY when no completed offline download exists.
    let preloaded_pages: Option<Vec<String>> = if has_offline_download {
        None
    } else {
        let key = (path_word.clone(), chapter_id.clone());
        let mut found = CHAPTER_PAGES_CACHE.lock().get(&key).cloned();
        if found.is_none() {
            let cfg = global::<SettingsState>().get_untracked().0;
            if let Some(cached_pages) =
                source::peek_manga_chapter_pages_cached(&cfg, &path_word, &chapter_id)
            {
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
    if let Some(ch) = global::<ReaderChaptersState>().with_untracked(|c| c.0.get(idx - 1).cloned())
    {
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
    if let Some(ch) = global::<ReaderChaptersState>().with_untracked(|c| c.0.get(idx - 1).cloned())
    {
        let pw = global::<ReaderPathWordState>().get_untracked().0;
        let title = global::<ReaderWorkTitleState>().get_untracked().0;
        let cover = global::<ReaderWorkCoverState>().get_untracked().0;
        let chs = global::<ReaderChaptersState>().get_untracked().0;
        open_manga_reader(pw, title, cover, chs, ch.id, usize::MAX);
    }
}

pub fn manga_next_chapter() {
    let idx = global::<ReaderChapterIdxState>().get_untracked().0;
    if let Some(ch) = global::<ReaderChaptersState>().with_untracked(|c| c.0.get(idx + 1).cloned())
    {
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
    let key = (path_word.clone(), chapter_id.clone());
    let has_offline_download = global::<DownloadsState>().with_untracked(|d| {
        let dl_key =
            crate::db::models::DownloadTask::task_key(ContentType::Manga, &path_word, &chapter_id);
        d.0.iter().any(|t| {
            t.id == dl_key && t.status == DownloadStatus::Completed && !t.local_files.is_empty()
        })
    });

    // 1. Memory chapter pages cache (only when no completed offline download exists)
    if !has_offline_download
        && let Some(cached_pages) = CHAPTER_PAGES_CACHE.lock().get(&key).cloned()
    {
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
    let db_opt = current_db();
    spawn_root(async move {
        let res = blocking(move || -> (bool, Result<Vec<String>, String>) {
            // 2. Offline-first: check locally downloaded chapter files on the blocking pool.
            if let Some(db_arc) = db_opt
                && let Ok(Some(dl)) = operations::get_download(
                    &db_arc.lock(),
                    ContentType::Manga,
                    &path_word,
                    &chapter_id,
                )
                && dl.status == DownloadStatus::Completed
                && !dl.local_files.is_empty()
                && Path::new(&dl.local_files[0]).exists()
            {
                return (true, Ok(dl.local_files));
            }
            (
                false,
                source::get_manga_chapter_pages(&cfg, &path_word, &chapter_id),
            )
        })
        .await;
        if let Ok((false, Ok(ref pages))) = res {
            CHAPTER_PAGES_CACHE.lock().insert(key, pages.clone());
        }
        if READER_REQ_SEQ.load(Ordering::SeqCst) != seq
            || !matches!(
                global::<RouteState>().get_untracked().0,
                Route::MangaReader { .. }
            )
            || global::<ReaderChapterIdState>().get_untracked().0 != cid_check
        {
            return;
        }
        match res {
            Ok((_, Ok(pages))) => {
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
            Ok((_, Err(e))) => batch(|| {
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

/// Computes the next page index (or `None` to advance chapter / `Some(prev)` to step back)
/// for `manga_step_page`, honoring `PageFlip`-only double spread so odd-page resumes and
/// scroll mode never skip the last page.
fn compute_manga_step(
    cur: usize,
    total: usize,
    delta: i32,
    is_page_flip: bool,
    is_double_layout: bool,
    rtl: bool,
) -> Option<usize> {
    if total == 0 {
        return None;
    }
    let dir = if rtl && is_page_flip { -delta } else { delta };
    let is_double = is_page_flip && is_double_layout;
    let step = if is_double { 2 } else { 1 };
    if dir > 0 {
        if is_double {
            // If resumed on an odd index or short tail, never skip `total - 1` silently:
            // `[cur, cur + 1]` already covers `total - 1` when `cur + 1 >= total - 1`.
            if cur + 2 >= total {
                None
            } else {
                Some((cur + 2).min(total - 1))
            }
        } else if cur + 1 >= total {
            None
        } else {
            Some(cur + 1)
        }
    } else if cur == 0 {
        None
    } else {
        Some(cur.saturating_sub(step))
    }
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
    let is_page_flip =
        global::<ReaderReadingModeState>().get_untracked().0 == ReadingMode::PageFlip;
    let is_double_layout = s.layout == PageLayout::Double;
    let cur = manga_page_index();
    let dir = if s.rtl && is_page_flip { -delta } else { delta };
    match compute_manga_step(
        cur,
        pages.len(),
        delta,
        is_page_flip,
        is_double_layout,
        s.rtl,
    ) {
        Some(next) => set_manga_page_index(next),
        None if dir > 0 => manga_next_chapter(),
        None => manga_prev_chapter_at_end(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manga_step_respects_scroll_mode_and_double_spread_tail() {
        // Scroll mode with Double layout preference must step by 1 (never skip last page).
        assert_eq!(compute_manga_step(4, 6, 1, false, true, false), Some(5));
        assert_eq!(compute_manga_step(5, 6, 1, false, true, false), None);

        // Double PageFlip: `[3, 4]` with total 6 still has page 5 ahead; `[4, 5]` ends chapter.
        assert_eq!(compute_manga_step(3, 6, 1, true, true, false), Some(5));
        assert_eq!(compute_manga_step(4, 6, 1, true, true, false), None);
        assert_eq!(compute_manga_step(3, 5, 1, true, true, false), None);

        // Stepping back from odd resume index 1 clamps to 0.
        assert_eq!(compute_manga_step(1, 6, -1, true, true, false), Some(0));
        assert_eq!(compute_manga_step(0, 6, -1, true, true, false), None);

        // RTL inverts direction only in PageFlip mode.
        assert_eq!(compute_manga_step(2, 6, 1, true, true, true), Some(0));
        assert_eq!(compute_manga_step(2, 6, 1, false, true, true), Some(3));
    }
}
