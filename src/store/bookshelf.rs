//! Local bookshelf management & update checker.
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

// ── Bookshelf & Update Checker ───────────────────────────────────────────────

pub fn bookshelf() -> Vec<BookshelfItem> {
    global::<BookshelfState>().get().0
}
pub fn bookshelf_checking() -> bool {
    global::<BookshelfCheckingState>().get().0
}
pub fn bookshelf_update_count() -> usize {
    global::<BookshelfState>().with(|b| b.0.iter().filter(|x| x.has_update).count())
}
pub fn is_in_bookshelf(ct: ContentType, path_word: &str) -> bool {
    global::<BookshelfState>()
        .with(|b| b.0.iter().any(|x| x.content_type == ct && x.path_word == path_word))
}

pub(super) fn reload_shelf_and_history() {
    if let Some(db_arc) = current_db() {
        let g = db_arc.lock();
        let shelf = operations::get_bookshelf(&g).unwrap_or_default();
        let hist = operations::get_history(&g).unwrap_or_default();
        batch(|| {
            global::<BookshelfState>().set(BookshelfState(shelf));
            global::<HistoryState>().set(HistoryState(hist));
        });
    }
}

pub(super) fn pin_cover_image(url: String, force_refresh: bool) {
    if url.trim().is_empty() {
        return;
    }
    let cfg = global::<SettingsState>().get_untracked().0;
    spawn_root(async move {
        let u_bg = url.clone();
        let res =
            blocking(move || image_loader::cache_cover_to_disk(&cfg, &u_bg, force_refresh)).await;
        if let Ok(Ok(src)) = res {
            super::images::insert_ui_image_cache(url, src);
        }
    });
}

pub fn toggle_bookshelf_for_detail() {
    let Some(detail) = global::<DetailState>().get_untracked().0 else {
        return;
    };
    let Some(db_arc) = current_db() else {
        return;
    };
    let loc = locale();
    if is_in_bookshelf(detail.content_type, &detail.path_word) {
        {
            let g = db_arc.lock();
            let _ = operations::remove_bookshelf(&g, detail.content_type, &detail.path_word);
            let _ = operations::remove_shelf_meta(&g, detail.content_type, &detail.path_word);
        }
        image_loader::remove_cached_cover(&detail.cover);
        reload_shelf_and_history();
        notices().notify_info(i18n::t(loc, "NoticeRemovedShelf"));
    } else {
        let cover_url = detail.cover.clone();
        let default_group = {
            let cur = global::<DetailGroupState>().get_untracked().0;
            if cur.is_empty() {
                detail
                    .groups
                    .first()
                    .map(|g| g.path_word.clone())
                    .unwrap_or_else(|| "default".to_owned())
            } else {
                cur
            }
        };
        let chapters = global::<DetailChaptersState>().get_untracked().0;
        let now = chrono::Utc::now().to_rfc3339();
        let item = BookshelfItem {
            content_type: detail.content_type,
            path_word: detail.path_word.clone(),
            title: detail.title.clone(),
            cover: cover_url.clone(),
            authors: detail.authors.iter().map(|a| a.name.clone()).collect(),
            status_display: detail.status_display.clone(),
            last_known_chapter_id: detail.last_chapter_id.clone(),
            last_known_chapter_name: detail.last_chapter_name.clone(),
            has_update: false,
            added_at: now.clone(),
        };
        let meta = CachedWorkMeta {
            detail,
            default_group,
            chapters,
            cached_at: now,
        };
        {
            let g = db_arc.lock();
            let _ = operations::upsert_bookshelf(&g, &item);
            let _ = operations::upsert_shelf_meta(&g, &meta);
        }
        pin_cover_image(cover_url, false);
        reload_shelf_and_history();
        notices().notify_ok(i18n::t(loc, "NoticeAddedShelf"));
    }
}

pub fn toggle_bookshelf_for_summary(work: crate::db::models::WorkSummary) {
    let Some(db_arc) = current_db() else {
        return;
    };
    let loc = locale();
    let ct = work.content_type;
    let pw = work.path_word.clone();
    if is_in_bookshelf(ct, &pw) {
        remove_from_bookshelf(ct, pw);
        notices().notify_info(i18n::t(loc, "NoticeRemovedShelf"));
        return;
    }
    let cover_url = work.cover.clone();
    let item = BookshelfItem {
        content_type: ct,
        path_word: pw.clone(),
        title: work.title,
        cover: cover_url.clone(),
        authors: work.authors,
        status_display: work.status_display,
        last_known_chapter_id: work.last_chapter_id,
        last_known_chapter_name: work.last_chapter_name,
        has_update: false,
        added_at: chrono::Utc::now().to_rfc3339(),
    };
    let _ = operations::upsert_bookshelf(&db_arc.lock(), &item);
    pin_cover_image(cover_url, false);
    reload_shelf_and_history();
    notices().notify_ok(i18n::t(loc, "NoticeAddedShelf"));

    // Background-cache full detail + chapter list so opening from bookshelf is instant
    let cfg = global::<SettingsState>().get_untracked().0;
    spawn_root(async move {
        let pw_bg = pw.clone();
        let res = blocking(move || {
            let detail = source::get_work_detail(&cfg, ct, &pw_bg)?;
            let default_group = detail
                .groups
                .first()
                .map(|g| g.path_word.clone())
                .unwrap_or_else(|| "default".to_owned());
            let chapters =
                source::get_chapters(&cfg, ct, &pw_bg, &default_group).unwrap_or_default();
            Ok::<_, String>((detail, default_group, chapters))
        })
        .await;
        if let Ok(Ok((detail, default_group, chapters))) = res {
            let meta = CachedWorkMeta {
                detail,
                default_group,
                chapters,
                cached_at: chrono::Utc::now().to_rfc3339(),
            };
            let _ = operations::upsert_shelf_meta(&db_arc.lock(), &meta);
        }
    });
}

pub fn remove_from_bookshelf(ct: ContentType, path_word: String) {
    let old_cover = global::<BookshelfState>().with_untracked(|b| {
        b.0.iter()
            .find(|x| x.content_type == ct && x.path_word == path_word)
            .map(|x| x.cover.clone())
    });
    if let Some(db_arc) = current_db() {
        {
            let g = db_arc.lock();
            let _ = operations::remove_bookshelf(&g, ct, &path_word);
            let _ = operations::remove_shelf_meta(&g, ct, &path_word);
        }
        if let Some(cover) = old_cover {
            image_loader::remove_cached_cover(&cover);
        }
        reload_shelf_and_history();
    }
}

pub fn check_bookshelf_updates() {
    if global::<BookshelfCheckingState>().get_untracked().0 {
        return;
    }
    let items = global::<BookshelfState>().get_untracked().0;
    if items.is_empty() {
        return;
    }
    let cfg = global::<SettingsState>().get_untracked().0;
    let Some(db_arc) = current_db() else {
        return;
    };
    global::<BookshelfCheckingState>().set(BookshelfCheckingState(true));
    spawn_root(async move {
        let (updated_count, refreshed_covers) = blocking(move || {
            let mut found = 0usize;
            let mut covers: Vec<(String, ImageSrc)> = Vec::new();
            for mut item in items {
                if let Ok(detail_out) =
                    source::get_work_detail_cached(&cfg, item.content_type, &item.path_word, true)
                {
                    let detail = detail_out.data;
                    let latest_id = detail.last_chapter_id.clone();
                    if latest_id.is_some() && latest_id != item.last_known_chapter_id {
                        item.has_update = true;
                        found += 1;
                    }
                    let old_cover = item.cover.clone();
                    let cover_changed = !detail.cover.is_empty() && detail.cover != old_cover;

                    item.title = detail.title.clone();
                    item.cover = detail.cover.clone();
                    item.authors = detail.authors.iter().map(|a| a.name.clone()).collect();
                    item.status_display = detail.status_display.clone();
                    if latest_id.is_some() {
                        item.last_known_chapter_id = latest_id;
                        item.last_known_chapter_name = detail.last_chapter_name.clone();
                    }

                    let default_group = detail
                        .groups
                        .first()
                        .map(|g| g.path_word.clone())
                        .unwrap_or_else(|| "default".to_owned());
                    let chapters = source::get_chapters_cached(
                        &cfg,
                        item.content_type,
                        &item.path_word,
                        &default_group,
                        true,
                    )
                    .map(|o| o.data)
                    .unwrap_or_default();

                    if cover_changed && !old_cover.is_empty() {
                        image_loader::remove_cached_cover(&old_cover);
                    }
                    // Checking bookshelf updates also refreshes pinned covers on disk.
                    if let Ok(src) = image_loader::cache_cover_to_disk(&cfg, &item.cover, true) {
                        covers.push((item.cover.clone(), src));
                    }

                    let meta = CachedWorkMeta {
                        detail,
                        default_group,
                        chapters,
                        cached_at: chrono::Utc::now().to_rfc3339(),
                    };
                    let g = db_arc.lock();
                    let _ = operations::upsert_bookshelf(&g, &item);
                    let _ = operations::upsert_shelf_meta(&g, &meta);
                }
            }
            // Prune any orphaned cover files in covers_pinned/ not matching current bookshelf items.
            if let Some(cache) = crate::cache::global() {
                let keep: HashSet<String> = operations::get_bookshelf(&db_arc.lock())
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|it| !it.cover.trim().is_empty())
                    .map(|it| format!("{}.img", crate::cache::policy::url_hash_64_hex(&it.cover)))
                    .collect();
                let pinned_dir = cache.pinned_covers_dir();
                if let Ok(entries) = std::fs::read_dir(&pinned_dir) {
                    for entry in entries.flatten() {
                        let p = entry.path();
                        if p.is_file() {
                            let fname = entry.file_name().to_string_lossy().into_owned();
                            if !keep.contains(&fname) {
                                let _ = std::fs::remove_file(p);
                            }
                        }
                    }
                }
            }
            (found, covers)
        })
        .await
        .unwrap_or((0, Vec::new()));

        if !refreshed_covers.is_empty() {
            for (url, src) in refreshed_covers {
                super::images::insert_ui_image_cache(url, src);
            }
        }
        reload_shelf_and_history();
        super::settings::refresh_cache_stats();
        global::<BookshelfCheckingState>().set(BookshelfCheckingState(false));
        let msg = if locale() == Locale::ZhCn {
            if updated_count > 0 {
                format!("追更完成：发现 {updated_count} 部作品有新章节")
            } else {
                "追更完成：暂无新章节".to_owned()
            }
        } else if updated_count > 0 {
            format!("Found updates for {updated_count} work(s)")
        } else {
            "All shelved works are up to date".to_owned()
        };
        notices().notify_ok(msg);
    });
}

