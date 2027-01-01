//! Thin Matcha host adapter wiring online light-novel store state into [`mochi::novel_reader_screen_with_hooks`].

use std::rc::Rc;

use mochi::{NovelReaderHost, NovelReaderSettings, ReaderChapterInfo};
use nsh_core::element::desktop::WindowRef;
use nsh_core::prelude::IntoElement;

use crate::store::{self, Route};

/// Immersive light-novel reader screen backed by [`mochi`].
pub fn novel_reader_screen(win: WindowRef) -> impl IntoElement {
    let host = NovelReaderHost {
        is_active: Rc::new(|| matches!(store::route(), Route::NovelReader { .. })),
        loading: Rc::new(store::reader_loading),
        error: Rc::new(store::reader_error),
        blocks: Rc::new(store::novel_blocks),
        char_offset: Rc::new(store::novel_reader_char_offset),
        set_char_offset: Rc::new(store::set_novel_char_offset),
        settings: Rc::new(|| {
            let s = store::settings();
            NovelReaderSettings {
                page_mode: s.novel_page_mode,
                theme: s.novel_theme,
                font_size: s.novel_font_size,
                line_height_pct: s.novel_line_height_pct,
                padding: s.novel_padding,
                vertical_padding: s.novel_vertical_padding,
                paragraph_spacing: s.novel_paragraph_spacing,
                columns: s.novel_columns,
                convert_sc: s.novel_convert_sc,
            }
        }),
        set_page_mode: Rc::new(store::set_novel_page_mode),
        set_theme: Rc::new(store::set_novel_theme),
        set_font_size: Rc::new(store::set_novel_font_size),
        set_line_height_pct: Rc::new(store::set_novel_line_height_pct),
        set_padding: Rc::new(store::set_novel_padding),
        set_vertical_padding: Rc::new(store::set_novel_vertical_padding),
        set_paragraph_spacing: Rc::new(store::set_novel_paragraph_spacing),
        set_columns: Rc::new(store::set_novel_columns),
        set_convert_sc: Rc::new(store::set_novel_convert_sc),
        show_status_bar: Rc::new(|| store::settings().reader_show_status_bar),
        set_show_status_bar: Rc::new(store::set_reader_show_status_bar),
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
        prev_chapter: Rc::new(store::novel_prev_volume),
        prev_chapter_at_end: Some(Rc::new(store::novel_prev_volume_at_end)),
        next_chapter: Rc::new(store::novel_next_volume),
        select_chapter: Rc::new(|_, id| store::switch_novel_volume(id)),
        hud_visible: Rc::new(store::reader_hud_visible),
        toggle_hud: Rc::new(store::toggle_reader_hud),
        chapter_picker_open: Rc::new(store::reader_cp_open),
        set_chapter_picker_open: Rc::new(store::set_reader_cp_open),
        quick_settings_open: Rc::new(store::reader_qs_open),
        set_quick_settings_open: Rc::new(store::set_reader_qs_open),
        close_popovers: Rc::new(store::close_reader_popovers),
        go_back: Rc::new(store::go_back_from_reader),
        image_src_for: Rc::new(store::image_src_for),
        request_image: Rc::new(store::request_content_image),
        on_bind_flip: Some(Rc::new(store::set_novel_flip_handler)),
    };
    mochi::novel_reader_screen_with_hooks(win, host, store::reader_image_hooks())
}
