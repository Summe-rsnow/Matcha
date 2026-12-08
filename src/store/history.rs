//! Reading history persistence and lookups.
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

// ── History ──────────────────────────────────────────────────────────────────

pub fn history() -> Vec<HistoryItem> {
    global::<HistoryState>().get().0
}

pub fn history_for(ct: ContentType, path_word: &str) -> Option<HistoryItem> {
    global::<HistoryState>()
        .with(|h| h.0.iter().find(|x| x.content_type == ct && x.path_word == path_word).cloned())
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
    if let Ok(mut shelf) = operations::get_bookshelf(&g) {
        if let Some(s) = shelf.iter_mut().find(|x| x.content_type == ct && x.path_word == path_word && x.has_update) {
            s.has_update = false;
            let _ = operations::upsert_bookshelf(&g, s);
        }
    }
    drop(g);
    reload_shelf_and_history();
}

