//! Thin Matcha host adapter wiring online manga store state into [`mochi::manga_reader_screen`].

use std::rc::Rc;

use mochi::{MangaReaderHost, PageLayout, ReaderChapterInfo, ReadingMode};
use nsh_core::element::desktop::WindowRef;
use nsh_core::prelude::IntoElement;

use crate::store::{self, Route};

fn step_page(delta: i32) {
    if store::reader_loading() {
        return;
    }
    let pages = store::manga_pages();
    if pages.is_empty() {
        return;
    }
    let s = store::settings();
    let dir = if s.rtl && store::reader_reading_mode() == ReadingMode::PageFlip {
        -delta
    } else {
        delta
    };
    let step = if s.layout == PageLayout::Double { 2 } else { 1 };
    let cur = store::manga_page_index();
    if dir > 0 {
        if cur + step >= pages.len() {
            store::manga_next_chapter();
        } else {
            let next = cur + step;
            store::set_manga_page_index(next);
        }
    } else if cur == 0 {
        store::manga_prev_chapter_at_end();
    } else {
        let prev = cur.saturating_sub(step);
        store::set_manga_page_index(prev);
    }
}

/// Full-bleed immersive online manga reader backed by [`mochi`].
pub fn manga_reader_screen(win: WindowRef) -> impl IntoElement {
    let host = MangaReaderHost {
        is_active: Rc::new(|| matches!(store::route(), Route::MangaReader { .. })),
        loading: Rc::new(store::reader_loading),
        images: Rc::new(store::manga_pages),
        image_src: Rc::new(|idx| {
            store::manga_pages()
                .get(idx)
                .and_then(|url| store::image_src_for(url))
        }),
        request_image: Rc::new(store::request_content_image),
        page: Rc::new(store::manga_page_index),
        set_page: Rc::new(store::set_manga_page_index),
        prev_page: Rc::new(|| step_page(-1)),
        next_page: Rc::new(|| step_page(1)),
        mode: Rc::new(store::reader_reading_mode),
        set_mode: Rc::new(store::set_reader_reading_mode),
        layout: Rc::new(|| store::settings().layout),
        set_layout: Rc::new(store::set_page_layout),
        fit_mode: Rc::new(|| store::settings().fit_mode),
        set_fit_mode: Rc::new(store::set_fit_mode),
        rtl: Rc::new(|| store::settings().rtl),
        set_rtl: Rc::new(store::set_rtl),
        chapters: Rc::new(|| {
            store::reader_chapters()
                .into_iter()
                .map(|c| ReaderChapterInfo {
                    id: c.id,
                    name: c.name,
                    page_count: None,
                })
                .collect()
        }),
        chapter_index: Rc::new(store::reader_chapter_index),
        current_chapter_name: Rc::new(|| {
            let chs = store::reader_chapters();
            let idx = store::reader_chapter_index();
            chs.get(idx).map(|c| c.name.clone()).unwrap_or_default()
        }),
        has_prev_chapter: Rc::new(|| store::reader_chapter_index() > 0),
        has_next_chapter: Rc::new(|| {
            let total = store::reader_chapters().len();
            total > 0 && store::reader_chapter_index() + 1 < total
        }),
        prev_chapter: Rc::new(store::manga_prev_chapter),
        prev_chapter_at_end: Some(Rc::new(store::manga_prev_chapter_at_end)),
        next_chapter: Rc::new(store::manga_next_chapter),
        go_to_chapter: Rc::new(|idx| {
            if let Some(ch) = store::reader_chapters().get(idx) {
                store::switch_manga_chapter(ch.id.clone());
            }
        }),
        hud_visible: Rc::new(store::reader_hud_visible),
        toggle_hud: Rc::new(store::toggle_reader_hud),
        chapter_picker_open: Rc::new(store::reader_cp_open),
        set_chapter_picker_open: Rc::new(store::set_reader_cp_open),
        quick_settings_open: Rc::new(store::reader_qs_open),
        set_quick_settings_open: Rc::new(store::set_reader_qs_open),
        close_popovers: Rc::new(store::close_reader_popovers),
        go_back: Rc::new(store::go_back_from_reader),
        show_status_bar: Rc::new(|| store::settings().reader_show_status_bar),
        set_show_status_bar: Rc::new(store::set_reader_show_status_bar),
        scroll_gap: Rc::new(|| store::settings().manga_scroll_gap),
        set_scroll_gap: Rc::new(store::set_manga_scroll_gap),
        save_image: Some(Rc::new(store::save_manga_page_image)),
    };
    mochi::manga_reader_screen(win, host)
}
