//! Work detail & chapter list state and loading.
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

// ── Detail ───────────────────────────────────────────────────────────────────

pub fn detail() -> Option<WorkDetail> {
    global::<DetailState>().get().0
}
pub fn detail_group() -> String {
    global::<DetailGroupState>().get().0
}
pub fn detail_chapters() -> Vec<ChapterItem> {
    global::<DetailChaptersState>().get().0
}
pub fn detail_loading() -> bool {
    global::<DetailLoadingState>().get().0
}
pub fn detail_error() -> Option<String> {
    global::<DetailErrorState>().get().0
}

/// Opens the reader directly for a work (jumping straight to its last-read chapter/position,
/// or first chapter if unread), bypassing the Detail screen.
/// Uses cached work metadata or local downloads immediately when available; otherwise fetches
/// the chapter list in the background and enters the reader automatically.
pub fn quick_continue_reading(
    ct: ContentType,
    path_word: String,
    title: String,
    cover: String,
) {
    let hist = history_for(ct, &path_word);
    let open_with_chapters = |chapters: Vec<ChapterItem>,
                              detail_opt: Option<(WorkDetail, String)>| {
        if chapters.is_empty() {
            open_detail(ct, path_word.clone());
            return;
        }
        if let Some((detail, default_group)) = detail_opt {
            batch(|| {
                global::<DetailState>().set(DetailState(Some(detail)));
                global::<DetailGroupState>().set(DetailGroupState(default_group));
                global::<DetailChaptersState>().set(DetailChaptersState(chapters.clone()));
            });
        }
        let target_id = hist
            .as_ref()
            .and_then(|h| {
                chapters
                    .iter()
                    .any(|c| c.id == h.chapter_id)
                    .then(|| h.chapter_id.clone())
            })
            .or_else(|| chapters.first().map(|c| c.id.clone()));
        let pos = hist
            .as_ref()
            .filter(|h| target_id.as_deref() == Some(h.chapter_id.as_str()))
            .map(|h| h.position)
            .unwrap_or(0);
        if let Some(cid) = target_id {
            match ct {
                ContentType::Manga => {
                    open_manga_reader(path_word.clone(), title.clone(), cover.clone(), chapters, cid, pos)
                }
                ContentType::Novel => {
                    open_novel_reader(path_word.clone(), title.clone(), cover.clone(), chapters, cid, pos)
                }
            }
        }
    };

    // 1. Try cached work metadata in DB (drop lock BEFORE opening reader to avoid re-entrant deadlock)
    let cached_opt = current_db()
        .and_then(|db_arc| operations::get_shelf_meta(&db_arc.lock(), ct, &path_word).ok())
        .flatten();
    if let Some(cached) = cached_opt {
        if !cached.chapters.is_empty() {
            open_with_chapters(cached.chapters, Some((cached.detail, cached.default_group)));
            return;
        }
    }

    // 2. Try completed offline downloads for this work
    let dl_chapters: Vec<ChapterItem> = global::<DownloadsState>().with_untracked(|d| {
        d.0.iter()
            .filter(|t| {
                t.content_type == ct
                    && t.path_word == path_word
                    && t.status == DownloadStatus::Completed
            })
            .enumerate()
            .map(|(idx, t)| ChapterItem {
                id: t.chapter_id.clone(),
                name: t.chapter_name.clone(),
                index: idx as i64,
                size: t.total as i64,
                group_path_word: "local".to_owned(),
                prev_id: None,
                next_id: None,
                updated_at: t.updated_at.clone(),
            })
            .collect()
    });
    if !dl_chapters.is_empty() {
        open_with_chapters(dl_chapters, None);
        return;
    }

    // 3. Fetch chapters online in background and enter reader directly
    let cfg = global::<SettingsState>().get_untracked().0;
    let is_zh = locale() == Locale::ZhCn;
    notices().notify_info(if is_zh {
        "正在加载章节..."
    } else {
        "Loading chapters..."
    });
    spawn_root(async move {
        let cfg_bg = cfg.clone();
        let pw_bg = path_word.clone();
        let res = blocking(move || -> Result<(WorkDetail, String, Vec<ChapterItem>), String> {
            let detail = source::get_work_detail_cached(&cfg_bg, ct, &pw_bg, false)?.data;
            let default_group = detail
                .groups
                .first()
                .map(|g| g.path_word.clone())
                .unwrap_or_else(|| "default".to_owned());
            let chapters =
                source::get_chapters_cached(&cfg_bg, ct, &pw_bg, &default_group, false)?.data;
            Ok((detail, default_group, chapters))
        })
        .await;

        match res {
            Ok(Ok((detail, default_group, chapters))) if !chapters.is_empty() => {
                if let Some(db_arc) = current_db() {
                    let meta = CachedWorkMeta {
                        detail: detail.clone(),
                        default_group: default_group.clone(),
                        chapters: chapters.clone(),
                        cached_at: chrono::Utc::now().to_rfc3339(),
                    };
                    let _ = operations::upsert_shelf_meta(&db_arc.lock(), &meta);
                }
                let hist2 = history_for(ct, &path_word);
                let target_id = hist2
                    .as_ref()
                    .and_then(|h| {
                        chapters
                            .iter()
                            .any(|c| c.id == h.chapter_id)
                            .then(|| h.chapter_id.clone())
                    })
                    .or_else(|| chapters.first().map(|c| c.id.clone()));
                let pos = hist2
                    .as_ref()
                    .filter(|h| target_id.as_deref() == Some(h.chapter_id.as_str()))
                    .map(|h| h.position)
                    .unwrap_or(0);
                batch(|| {
                    global::<DetailState>().set(DetailState(Some(detail)));
                    global::<DetailGroupState>().set(DetailGroupState(default_group));
                    global::<DetailChaptersState>().set(DetailChaptersState(chapters.clone()));
                });
                if let Some(cid) = target_id {
                    match ct {
                        ContentType::Manga => {
                            open_manga_reader(path_word, title, cover, chapters, cid, pos)
                        }
                        ContentType::Novel => {
                            open_novel_reader(path_word, title, cover, chapters, cid, pos)
                        }
                    }
                }
            }
            Ok(Err(e)) => notices().notify_bad(e),
            Err(e) => notices().notify_bad(e.to_string()),
            _ => open_detail(ct, path_word),
        }
    });
}

pub fn open_detail(ct: ContentType, path_word: String) {
    let cached_meta = current_db()
        .and_then(|db_arc| operations::get_shelf_meta(&db_arc.lock(), ct, &path_word).ok())
        .flatten();
    let has_cached = cached_meta.is_some();

    if let Some(meta) = cached_meta {
        let cover = meta.detail.cover.clone();
        batch(|| {
            global::<DetailState>().set(DetailState(Some(meta.detail)));
            global::<DetailGroupState>().set(DetailGroupState(meta.default_group));
            global::<DetailChaptersState>().set(DetailChaptersState(meta.chapters));
            global::<DetailErrorState>().set(DetailErrorState(None));
            global::<DetailLoadingState>().set(DetailLoadingState(false));
        });
        request_image(&cover);
    } else {
        batch(|| {
            global::<DetailState>().set(DetailState(None));
            global::<DetailChaptersState>().set(DetailChaptersState(Vec::new()));
            global::<DetailErrorState>().set(DetailErrorState(None));
            global::<DetailLoadingState>().set(DetailLoadingState(true));
        });
    }

    navigate(Route::Detail {
        content_type: ct,
        path_word: path_word.clone(),
    });

    fetch_detail_async(ct, path_word, has_cached, false);
}

pub fn refresh_detail() {
    let route = global::<RouteState>().get_untracked().0;
    if let Route::Detail {
        content_type: ct,
        path_word,
    } = route
    {
        global::<DetailLoadingState>().set(DetailLoadingState(true));
        fetch_detail_async(ct, path_word, true, true);
    }
}

fn fetch_detail_async(ct: ContentType, path_word: String, has_cached: bool, force_refresh: bool) {
    let seq = DETAIL_REQ_SEQ.fetch_add(1, Ordering::SeqCst) + 1;
    let cfg = global::<SettingsState>().get_untracked().0;
    let db_opt = current_db();
    spawn_root(async move {
        let pw = path_word.clone();
        let cfg2 = cfg.clone();
        let res = blocking(move || {
            let detail_out = source::get_work_detail_cached(&cfg2, ct, &pw, force_refresh)?;
            let detail = detail_out.data;
            let default_group = detail
                .groups
                .first()
                .map(|g| g.path_word.clone())
                .unwrap_or_else(|| "default".to_owned());
            let ch_out = source::get_chapters_cached(&cfg2, ct, &pw, &default_group, force_refresh);
            let from_stale =
                detail_out.from_stale_cache || ch_out.as_ref().is_ok_and(|o| o.from_stale_cache);
            let chapters = ch_out.map(|o| o.data).unwrap_or_default();
            Ok::<_, String>((detail, default_group, chapters, from_stale))
        })
        .await;

        let is_latest = DETAIL_REQ_SEQ.load(Ordering::SeqCst) == seq;
        let still_viewing = is_latest
            && matches!(
                global::<RouteState>().get_untracked().0,
                Route::Detail {
                    content_type: rct,
                    path_word: ref rpw,
                } if rct == ct && rpw == &path_word
            );

        match res {
            Ok(Ok((detail, grp, chs, from_stale))) => {
                if from_stale && still_viewing {
                    notices().notify_info(i18n::t(locale(), "NoticeStaleCache"));
                }
                // Keep bookshelf metadata & cover cache fresh if this work is shelved
                if is_in_bookshelf(ct, &path_word) {
                    if let Some(db_arc) = db_opt {
                        let meta = CachedWorkMeta {
                            detail: detail.clone(),
                            default_group: grp.clone(),
                            chapters: chs.clone(),
                            cached_at: chrono::Utc::now().to_rfc3339(),
                        };
                        let g = db_arc.lock();
                        let _ = operations::upsert_shelf_meta(&g, &meta);
                        if let Ok(mut shelf) = operations::get_bookshelf(&g) {
                            if let Some(s) = shelf
                                .iter_mut()
                                .find(|x| x.content_type == ct && x.path_word == path_word)
                            {
                                let cover_changed = !detail.cover.is_empty() && detail.cover != s.cover;
                                if cover_changed && !s.cover.is_empty() {
                                    image_loader::remove_cached_cover(&s.cover);
                                }
                                s.title = detail.title.clone();
                                s.cover = detail.cover.clone();
                                s.authors =
                                    detail.authors.iter().map(|a| a.name.clone()).collect();
                                s.status_display = detail.status_display.clone();
                                if detail.last_chapter_id.is_some() {
                                    s.last_known_chapter_id = detail.last_chapter_id.clone();
                                    s.last_known_chapter_name = detail.last_chapter_name.clone();
                                }
                                let _ = operations::upsert_bookshelf(&g, s);
                                pin_cover_image(detail.cover.clone(), cover_changed);
                            }
                        }
                        drop(g);
                        reload_shelf_and_history();
                    }
                }
                if still_viewing {
                    batch(|| {
                        global::<DetailState>().set(DetailState(Some(detail)));
                        global::<DetailGroupState>().set(DetailGroupState(grp));
                        global::<DetailChaptersState>().set(DetailChaptersState(chs));
                        global::<DetailErrorState>().set(DetailErrorState(None));
                        global::<DetailLoadingState>().set(DetailLoadingState(false));
                    });
                }
            }
            Ok(Err(e)) => {
                if still_viewing {
                    if !has_cached {
                        batch(|| {
                            global::<DetailErrorState>().set(DetailErrorState(Some(e)));
                            global::<DetailLoadingState>().set(DetailLoadingState(false));
                        });
                    } else {
                        global::<DetailLoadingState>().set(DetailLoadingState(false));
                        notices().notify_bad(e);
                    }
                }
            }
            Err(e) => {
                if still_viewing {
                    if !has_cached {
                        batch(|| {
                            global::<DetailErrorState>()
                                .set(DetailErrorState(Some(e.to_string())));
                            global::<DetailLoadingState>().set(DetailLoadingState(false));
                        });
                    } else {
                        global::<DetailLoadingState>().set(DetailLoadingState(false));
                        notices().notify_bad(e.to_string());
                    }
                }
            }
        }
    });
}

pub fn switch_detail_group(group: String) {
    let Some(detail) = global::<DetailState>().get_untracked().0 else {
        return;
    };
    let seq = DETAIL_GROUP_SEQ.fetch_add(1, Ordering::SeqCst) + 1;
    global::<DetailGroupState>().set(DetailGroupState(group.clone()));
    global::<DetailLoadingState>().set(DetailLoadingState(true));
    let cfg = global::<SettingsState>().get_untracked().0;
    let ct = detail.content_type;
    let pw = detail.path_word;
    let pw_chk = pw.clone();
    spawn_root(async move {
        let res = blocking(move || source::get_chapters(&cfg, ct, &pw, &group)).await;
        if DETAIL_GROUP_SEQ.load(Ordering::SeqCst) != seq {
            return;
        }
        let still_same_work = global::<DetailState>()
            .get_untracked()
            .0
            .is_some_and(|d| d.content_type == ct && d.path_word == pw_chk);
        if !still_same_work {
            return;
        }
        if let Ok(Ok(chs)) = res {
            global::<DetailChaptersState>().set(DetailChaptersState(chs));
        }
        global::<DetailLoadingState>().set(DetailLoadingState(false));
    });
}

