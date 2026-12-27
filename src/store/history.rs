//! Reading history persistence and lookups.

use nsh_core::prelude::*;

use crate::db::models::{ContentType, HistoryItem};
use crate::db::operations;
use crate::i18n;

use super::settings::locale;
use super::state::*;
use super::*;

// ── History ──────────────────────────────────────────────────────────────────

pub fn history() -> Vec<HistoryItem> {
    global::<HistoryState>().get().0
}

pub fn history_for(ct: ContentType, path_word: &str) -> Option<HistoryItem> {
    global::<HistoryState>().with(|h| {
        h.0.iter()
            .find(|x| x.content_type == ct && x.path_word == path_word)
            .cloned()
    })
}

pub fn remove_history_entry(ct: ContentType, path_word: &str) {
    if let Some(db_arc) = current_db() {
        let _ = operations::remove_history(&db_arc.lock(), ct, path_word);
        reload_shelf_and_history();
    }
}

pub fn clear_all_history() {
    if let Some(db_arc) = current_db() {
        let _ = operations::clear_history(&db_arc.lock());
        reload_shelf_and_history();
        notices().notify_info(i18n::t(locale(), "NoticeHistoryCleared"));
    }
}

pub(super) fn record_history(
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
    if let Ok(mut shelf) = operations::get_bookshelf(&g)
        && let Some(s) = shelf
            .iter_mut()
            .find(|x| x.content_type == ct && x.path_word == path_word && x.has_update)
    {
        s.has_update = false;
        let _ = operations::upsert_bookshelf(&g, s);
    }
    drop(g);
    reload_shelf_and_history();
}
