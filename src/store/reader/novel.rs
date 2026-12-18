//! Light-novel reader session lifecycle, volume switching, and offline loading.

use std::sync::atomic::Ordering;

use nsh_core::prelude::*;

use crate::db::models::{ChapterItem, ContentType, DownloadStatus};
use crate::db::operations;
use crate::novel::NovelBlock;
use crate::source;

use crate::store::state::*;
use crate::store::*;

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
        offset,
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

    let preloaded_blocks: Option<Vec<NovelBlock>> = {
        let mut found = None;
        if let Some(db_arc) = current_db()
            && let Ok(Some(dl)) =
                operations::get_download(&db_arc.lock(), ContentType::Novel, &path_word, &volume_id)
            && dl.status == DownloadStatus::Completed
            && let Some(ref blocks_path) = dl.novel_blocks_path
            && let Ok(raw) = std::fs::read_to_string(blocks_path)
            && let Ok(blocks) = serde_json::from_str::<Vec<NovelBlock>>(&raw)
        {
            found = Some(blocks);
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
    record_history(
        ContentType::Novel,
        &path_word,
        &title,
        &cover,
        &volume_id,
        &vol_name,
        initial_offset,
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
    // Offline-first: load locally downloaded novel blocks if present on disk
    if let Some(db_arc) = current_db()
        && let Ok(Some(dl)) =
            operations::get_download(&db_arc.lock(), ContentType::Novel, &path_word, &volume_id)
        && dl.status == DownloadStatus::Completed
        && let Some(ref blocks_path) = dl.novel_blocks_path
        && let Ok(raw) = std::fs::read_to_string(blocks_path)
        && let Ok(blocks) = serde_json::from_str::<Vec<NovelBlock>>(&raw)
    {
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

    let seq = READER_REQ_SEQ.fetch_add(1, Ordering::SeqCst) + 1;
    let cfg = global::<SettingsState>().get_untracked().0;
    let vid_check = volume_id.clone();
    spawn_root(async move {
        let res =
            blocking(move || source::get_novel_volume_content(&cfg, &path_word, &volume_id)).await;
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
