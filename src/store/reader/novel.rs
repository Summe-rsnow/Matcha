//! Light-novel reader session lifecycle, volume switching, and offline loading.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use nsh_core::prelude::*;

use crate::db::models::{ChapterItem, ContentType, DownloadStatus};
use crate::db::operations;
use crate::novel::NovelBlock;
use crate::source;

use crate::store::state::*;
use crate::store::*;

/// Dedicated start-at-end flag so `usize::MAX` is never stored in `NovelOffsetState` or `redb` history.
static PENDING_NOVEL_START_AT_END: AtomicBool = AtomicBool::new(false);

type NovelFlipCb = Rc<dyn Fn(i32)>;

thread_local! {
    /// Active novel reader animated page-flip callback (`dir > 0` next, `dir < 0` prev).
    static NOVEL_FLIP_CB: RefCell<Option<NovelFlipCb>> = const { RefCell::new(None) };
}

pub fn set_novel_flip_handler(cb: Option<NovelFlipCb>) {
    NOVEL_FLIP_CB.with(|slot| {
        *slot.borrow_mut() = cb;
    });
}

pub fn novel_step_page(delta: i32) {
    let cb = NOVEL_FLIP_CB.with(|slot| slot.borrow().clone());
    if let Some(cb) = cb {
        cb(delta);
    }
}

pub(in crate::store) fn clear_pending_novel_start_at_end() {
    PENDING_NOVEL_START_AT_END.store(false, Ordering::Release);
}

pub fn novel_blocks() -> Vec<NovelBlock> {
    global::<NovelBlocksState>().get().0
}

pub fn novel_char_offset() -> usize {
    global::<NovelOffsetState>().get().0
}

/// Reader-facing char offset passed to `Mochi`: returns `usize::MAX` transiently only while
/// aligning a freshly loaded volume opened via `novel_prev_volume_at_end`.
pub fn novel_reader_char_offset() -> usize {
    let blocks_ready = !global::<ReaderLoadingState>().get().0
        && !global::<NovelBlocksState>().with(|b| b.0.is_empty());
    if blocks_ready && PENDING_NOVEL_START_AT_END.load(Ordering::Acquire) {
        usize::MAX
    } else {
        novel_char_offset()
    }
}

pub fn set_novel_char_offset(offset: usize) {
    PENDING_NOVEL_START_AT_END.store(false, Ordering::Release);
    let safe_offset = if offset == usize::MAX { 0 } else { offset };
    global::<NovelOffsetState>().set(NovelOffsetState(safe_offset));
    let pw = global::<ReaderPathWordState>().get_untracked().0;
    let vid = global::<ReaderChapterIdState>().get_untracked().0;
    let title = global::<ReaderWorkTitleState>().get_untracked().0;
    let cover = global::<ReaderWorkCoverState>().get_untracked().0;
    let ch_name = global::<ReaderChaptersState>().with_untracked(|c| {
        c.0.iter()
            .find(|x| x.id == vid)
            .map(|x| x.name.clone())
            .unwrap_or_default()
    });
    record_history(
        ContentType::Novel,
        &pw,
        &title,
        &cover,
        &vid,
        &ch_name,
        safe_offset,
    );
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

    let start_at_end = initial_offset == usize::MAX;
    let safe_initial = if start_at_end { 0 } else { initial_offset };
    PENDING_NOVEL_START_AT_END.store(start_at_end, Ordering::SeqCst);

    // Check completed offline downloads BEFORE remote disk cache so downloaded volumes win.
    let has_offline_download = global::<DownloadsState>().with_untracked(|d| {
        let dl_key =
            crate::db::models::DownloadTask::task_key(ContentType::Novel, &path_word, &volume_id);
        d.0.iter().any(|t| {
            t.id == dl_key && t.status == DownloadStatus::Completed && t.novel_blocks_path.is_some()
        })
    });

    let preloaded_blocks: Option<Vec<NovelBlock>> = if has_offline_download {
        None
    } else {
        let cfg = global::<SettingsState>().get_untracked().0;
        source::peek_novel_volume_content_cached(&cfg, &path_word, &volume_id)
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
            global::<NovelOffsetState>().set(NovelOffsetState(safe_initial));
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
            safe_initial,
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
        global::<NovelOffsetState>().set(NovelOffsetState(safe_initial));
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
    record_history(
        ContentType::Novel,
        &path_word,
        &title,
        &cover,
        &volume_id,
        &vol_name,
        safe_initial,
    );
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
    let seq = READER_REQ_SEQ.fetch_add(1, Ordering::SeqCst) + 1;
    let cfg = global::<SettingsState>().get_untracked().0;
    let vid_check = volume_id.clone();
    let db_opt = current_db();
    spawn_root(async move {
        let res = blocking(move || -> Result<Vec<NovelBlock>, String> {
            // Offline-first: load locally downloaded novel blocks on the blocking pool.
            if let Some(db_arc) = db_opt
                && let Ok(Some(dl)) = operations::get_download(
                    &db_arc.lock(),
                    ContentType::Novel,
                    &path_word,
                    &volume_id,
                )
                && dl.status == DownloadStatus::Completed
                && let Some(ref blocks_path) = dl.novel_blocks_path
                && let Ok(raw) = std::fs::read_to_string(blocks_path)
                && let Ok(blocks) = serde_json::from_str::<Vec<NovelBlock>>(&raw)
            {
                return Ok(blocks);
            }
            source::get_novel_volume_content(&cfg, &path_word, &volume_id)
        })
        .await;
        if READER_REQ_SEQ.load(Ordering::SeqCst) != seq
            || !matches!(
                global::<RouteState>().get_untracked().0,
                Route::NovelReader { .. }
            )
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
