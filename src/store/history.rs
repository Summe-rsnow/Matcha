//! Reading history persistence and lookups (UI-instant in-memory updates, debounced async `redb` writes).

use std::collections::HashMap;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use nsh_core::prelude::*;

use crate::SyncMutex as Mutex;
use crate::db::models::{ContentType, HistoryItem};
use crate::db::operations;
use crate::i18n;

use super::settings::locale;
use super::state::*;

const HISTORY_DEBOUNCE_MS: u64 = 350;

static HISTORY_FLUSH_SEQ: AtomicU64 = AtomicU64::new(0);
static PENDING_HISTORY: LazyLock<Mutex<HashMap<(ContentType, String), (HistoryItem, bool)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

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
    PENDING_HISTORY.lock().remove(&(ct, path_word.to_owned()));
    global::<HistoryState>().update(|h| {
        h.0.retain(|x| !(x.content_type == ct && x.path_word == path_word));
    });
    if let Some(db_arc) = current_db() {
        let pw = path_word.to_owned();
        spawn_root(async move {
            let _ = blocking(move || operations::remove_history(&db_arc.lock(), ct, &pw)).await;
        });
    }
}

pub fn clear_all_history() {
    PENDING_HISTORY.lock().clear();
    HISTORY_FLUSH_SEQ.fetch_add(1, Ordering::Relaxed);
    global::<HistoryState>().set(HistoryState(Vec::new()));
    if let Some(db_arc) = current_db() {
        spawn_root(async move {
            let _ = blocking(move || operations::clear_history(&db_arc.lock())).await;
        });
    }
    notices().notify_info(i18n::t(locale(), "NoticeHistoryCleared"));
}

pub(super) fn reset_pending_history_for_new_session() {
    PENDING_HISTORY.lock().clear();
    HISTORY_FLUSH_SEQ.fetch_add(1, Ordering::Relaxed);
}

/// Immediately flushes all coalesced history writes on the blocking pool (e.g. on reader exit).
pub(super) fn flush_pending_history_async() {
    let batch_items: Vec<(HistoryItem, bool)> = {
        let mut pending = PENDING_HISTORY.lock();
        if pending.is_empty() {
            return;
        }
        pending.drain().map(|(_, v)| v).collect()
    };
    let Some(db_arc) = current_db() else {
        return;
    };
    spawn_root(async move {
        let _ = blocking(move || {
            let g = db_arc.lock();
            for (item, clear_shelf_update) in batch_items {
                let _ = operations::upsert_history(&g, &item);
                if clear_shelf_update
                    && let Ok(mut shelf) = operations::get_bookshelf(&g)
                    && let Some(s) = shelf.iter_mut().find(|x| {
                        x.content_type == item.content_type
                            && x.path_word == item.path_word
                            && x.has_update
                    })
                {
                    s.has_update = false;
                    let _ = operations::upsert_bookshelf(&g, s);
                }
            }
        })
        .await;
    });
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

    // Update UI-observable history and bookshelf update dot immediately without blocking on redb.
    let mut cleared_update = false;
    global::<BookshelfState>().update(|shelf| {
        if let Some(s) = shelf
            .0
            .iter_mut()
            .find(|x| x.content_type == ct && x.path_word == path_word && x.has_update)
        {
            s.has_update = false;
            cleared_update = true;
        }
    });
    let item_mem = item.clone();
    global::<HistoryState>().update(|h| {
        h.0.retain(|x| !(x.content_type == ct && x.path_word == path_word));
        h.0.insert(0, item_mem);
    });

    if current_db().is_none() {
        return;
    }

    {
        let mut pending = PENDING_HISTORY.lock();
        let key = (ct, path_word.to_owned());
        let prev_clear = pending.get(&key).is_some_and(|(_, c)| *c);
        pending.insert(key, (item, prev_clear || cleared_update));
    }
    let seq = HISTORY_FLUSH_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    set_timeout_root(Duration::from_millis(HISTORY_DEBOUNCE_MS), move || {
        if HISTORY_FLUSH_SEQ.load(Ordering::Relaxed) == seq {
            flush_pending_history_async();
        }
    });
}
