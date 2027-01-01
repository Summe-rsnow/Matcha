//! Manga & light-novel reader session state, chapter switching, prefetch, and §06 Mochi hooks.

mod manga;
mod media;
mod novel;
mod prefetch;

use nsh_core::prelude::*;

use crate::db::models::ChapterItem;

use super::state::*;

pub use manga::{
    manga_next_chapter, manga_page_index, manga_pages, manga_prev_chapter,
    manga_prev_chapter_at_end, manga_step_page, manga_zoom, open_manga_reader,
    set_manga_page_index, set_manga_zoom, switch_manga_chapter,
};
pub use media::{
    ReaderHookStats, reader_hook_stats, reader_image_hooks, save_manga_page_image,
    save_network_settings,
};
pub(in crate::store) use novel::clear_pending_novel_start_at_end;
pub use novel::{
    novel_blocks, novel_char_offset, novel_next_volume, novel_prev_volume,
    novel_prev_volume_at_end, novel_reader_char_offset, novel_step_page, open_novel_reader,
    set_novel_char_offset, set_novel_flip_handler, switch_novel_volume,
};
pub use prefetch::prefetch_manga_around;

// ── Shared Reader Session State ──────────────────────────────────────────────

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
