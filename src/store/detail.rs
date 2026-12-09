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
pub fn detail_preview_only() -> bool {
    global::<DetailPreviewOnlyState>().get().0
}
pub fn detail_group() -> String {
    global::<DetailGroupState>().get().0
}
pub fn detail_chapters() -> Vec<ChapterItem> {
    global::<DetailChaptersState>().get().0
}
pub fn detail_chapters_loading() -> bool {
    global::<DetailChaptersLoadingState>().get().0
}
pub fn detail_chapters_error() -> Option<String> {
    global::<DetailChaptersErrorState>().get().0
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

fn preview_detail_from_summary(s: crate::db::models::WorkSummary) -> WorkDetail {
    WorkDetail {
        content_type: s.content_type,
        path_word: s.path_word,
        title: s.title,
        alias: String::new(),
        cover: s.cover,
        brief: s.brief,
        authors: s
            .authors
            .into_iter()
            .map(|name| crate::db::models::TagItem {
                name,
                path_word: String::new(),
                count: 0,
            })
            .collect(),
        themes: Vec::new(),
        status_display: s.status_display,
        region_display: String::new(),
        popular: s.popular,
        updated_at: s.updated_at,
        last_chapter_id: s.last_chapter_id,
        last_chapter_name: s.last_chapter_name,
        groups: Vec::new(),
    }
}

/// Opens the Detail screen with an already-known [`WorkSummary`] pre-populated so the
/// hero card renders at 0ms while full metadata and chapter tiles load progressively.
pub fn open_detail_with_preview(summary: crate::db::models::WorkSummary) {
    let ct = summary.content_type;
    let path_word = summary.path_word.clone();
    let cached_meta = current_db()
        .and_then(|db_arc| operations::get_shelf_meta(&db_arc.lock(), ct, &path_word).ok())
        .flatten();
    let has_cached = cached_meta.is_some();

    if let Some(meta) = cached_meta {
        let cover = meta.detail.cover.clone();
        batch(|| {
            global::<DetailState>().set(DetailState(Some(meta.detail)));
            global::<DetailPreviewOnlyState>().set(DetailPreviewOnlyState(false));
            global::<DetailGroupState>().set(DetailGroupState(meta.default_group));
            global::<DetailChaptersState>().set(DetailChaptersState(meta.chapters));
            global::<DetailChaptersLoadingState>().set(DetailChaptersLoadingState(false));
            global::<DetailChaptersErrorState>().set(DetailChaptersErrorState(None));
            global::<DetailErrorState>().set(DetailErrorState(None));
            global::<DetailLoadingState>().set(DetailLoadingState(false));
        });
        request_image(&cover);
    } else {
        let preview = preview_detail_from_summary(summary);
        let cover = preview.cover.clone();
        batch(|| {
            global::<DetailState>().set(DetailState(Some(preview)));
            global::<DetailPreviewOnlyState>().set(DetailPreviewOnlyState(true));
            global::<DetailGroupState>().set(DetailGroupState(String::new()));
            global::<DetailChaptersState>().set(DetailChaptersState(Vec::new()));
            global::<DetailChaptersLoadingState>().set(DetailChaptersLoadingState(true));
            global::<DetailChaptersErrorState>().set(DetailChaptersErrorState(None));
            global::<DetailErrorState>().set(DetailErrorState(None));
            global::<DetailLoadingState>().set(DetailLoadingState(true));
        });
        request_image(&cover);
    }

    navigate(Route::Detail {
        content_type: ct,
        path_word: path_word.clone(),
    });

    fetch_detail_async(ct, path_word, has_cached, false);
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
            global::<DetailPreviewOnlyState>().set(DetailPreviewOnlyState(false));
            global::<DetailGroupState>().set(DetailGroupState(meta.default_group));
            global::<DetailChaptersState>().set(DetailChaptersState(meta.chapters));
            global::<DetailChaptersLoadingState>().set(DetailChaptersLoadingState(false));
            global::<DetailChaptersErrorState>().set(DetailChaptersErrorState(None));
            global::<DetailErrorState>().set(DetailErrorState(None));
            global::<DetailLoadingState>().set(DetailLoadingState(false));
        });
        request_image(&cover);
    } else {
        batch(|| {
            global::<DetailState>().set(DetailState(None));
            global::<DetailPreviewOnlyState>().set(DetailPreviewOnlyState(false));
            global::<DetailGroupState>().set(DetailGroupState(String::new()));
            global::<DetailChaptersState>().set(DetailChaptersState(Vec::new()));
            global::<DetailChaptersLoadingState>().set(DetailChaptersLoadingState(true));
            global::<DetailChaptersErrorState>().set(DetailChaptersErrorState(None));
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
        let has_existing = global::<DetailState>().get_untracked().0.is_some();
        batch(|| {
            global::<DetailLoadingState>().set(DetailLoadingState(true));
            global::<DetailErrorState>().set(DetailErrorState(None));
            global::<DetailChaptersLoadingState>().set(DetailChaptersLoadingState(true));
            global::<DetailChaptersErrorState>().set(DetailChaptersErrorState(None));
        });
        fetch_detail_async(ct, path_word, has_existing, true);
    }
}

pub fn retry_detail_chapters() {
    let Some(detail) = global::<DetailState>().get_untracked().0 else {
        refresh_detail();
        return;
    };
    let group = {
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
    fetch_detail_chapters_only(detail.content_type, detail.path_word, group, true);
}

fn is_still_viewing_detail(seq: u64, ct: ContentType, path_word: &str) -> bool {
    DETAIL_REQ_SEQ.load(Ordering::SeqCst) == seq
        && matches!(
            global::<RouteState>().get_untracked().0,
            Route::Detail {
                content_type: rct,
                path_word: ref rpw,
            } if rct == ct && rpw == path_word
        )
}

fn fetch_detail_async(ct: ContentType, path_word: String, has_cached: bool, force_refresh: bool) {
    let seq = DETAIL_REQ_SEQ.fetch_add(1, Ordering::SeqCst) + 1;
    let cfg = global::<SettingsState>().get_untracked().0;
    let db_opt = current_db();
    spawn_root(async move {
        // Phase 1: Fetch work detail metadata and commit hero + group bar immediately
        let pw1 = path_word.clone();
        let cfg1 = cfg.clone();
        let detail_res =
            blocking(move || source::get_work_detail_cached(&cfg1, ct, &pw1, force_refresh)).await;

        let still_viewing = is_still_viewing_detail(seq, ct, &path_word);
        let (detail, default_group, detail_stale) = match detail_res {
            Ok(Ok(detail_out)) => {
                let d = detail_out.data;
                let grp = d
                    .groups
                    .first()
                    .map(|g| g.path_word.clone())
                    .unwrap_or_else(|| "default".to_owned());
                (d, grp, detail_out.from_stale_cache)
            }
            Ok(Err(e)) => {
                if still_viewing {
                    let has_any = has_cached || global::<DetailState>().get_untracked().0.is_some();
                    if !has_any {
                        batch(|| {
                            global::<DetailErrorState>().set(DetailErrorState(Some(e)));
                            global::<DetailLoadingState>().set(DetailLoadingState(false));
                            global::<DetailChaptersLoadingState>()
                                .set(DetailChaptersLoadingState(false));
                        });
                    } else {
                        batch(|| {
                            global::<DetailLoadingState>().set(DetailLoadingState(false));
                            global::<DetailChaptersLoadingState>()
                                .set(DetailChaptersLoadingState(false));
                            if global::<DetailChaptersState>()
                                .get_untracked()
                                .0
                                .is_empty()
                            {
                                global::<DetailChaptersErrorState>()
                                    .set(DetailChaptersErrorState(Some(e.clone())));
                            }
                        });
                        notices().notify_bad(e);
                    }
                }
                return;
            }
            Err(e) => {
                let msg = e.to_string();
                if still_viewing {
                    let has_any = has_cached || global::<DetailState>().get_untracked().0.is_some();
                    if !has_any {
                        batch(|| {
                            global::<DetailErrorState>().set(DetailErrorState(Some(msg)));
                            global::<DetailLoadingState>().set(DetailLoadingState(false));
                            global::<DetailChaptersLoadingState>()
                                .set(DetailChaptersLoadingState(false));
                        });
                    } else {
                        batch(|| {
                            global::<DetailLoadingState>().set(DetailLoadingState(false));
                            global::<DetailChaptersLoadingState>()
                                .set(DetailChaptersLoadingState(false));
                            if global::<DetailChaptersState>()
                                .get_untracked()
                                .0
                                .is_empty()
                            {
                                global::<DetailChaptersErrorState>()
                                    .set(DetailChaptersErrorState(Some(msg.clone())));
                            }
                        });
                        notices().notify_bad(msg);
                    }
                }
                return;
            }
        };

        if still_viewing {
            if detail_stale {
                notices().notify_info(i18n::t(locale(), "NoticeStaleCache"));
            }
            request_image(&detail.cover);
            batch(|| {
                global::<DetailState>().set(DetailState(Some(detail.clone())));
                global::<DetailPreviewOnlyState>().set(DetailPreviewOnlyState(false));
                global::<DetailGroupState>().set(DetailGroupState(default_group.clone()));
                global::<DetailErrorState>().set(DetailErrorState(None));
                global::<DetailLoadingState>().set(DetailLoadingState(false));
                if !has_cached || force_refresh {
                    global::<DetailChaptersLoadingState>().set(DetailChaptersLoadingState(true));
                    global::<DetailChaptersErrorState>().set(DetailChaptersErrorState(None));
                }
            });
        }

        // Phase 2: Fetch chapters independently so hero is already interactive
        let pw2 = path_word.clone();
        let grp2 = default_group.clone();
        let cfg2 = cfg;
        let ch_res =
            blocking(move || source::get_chapters_cached(&cfg2, ct, &pw2, &grp2, force_refresh))
                .await;

        let still_viewing_ch = is_still_viewing_detail(seq, ct, &path_word);
        match ch_res {
            Ok(Ok(ch_out)) => {
                if ch_out.from_stale_cache && !detail_stale && still_viewing_ch {
                    notices().notify_info(i18n::t(locale(), "NoticeStaleCache"));
                }
                let chs = ch_out.data;
                // Keep bookshelf metadata & cover cache fresh if this work is shelved
                if is_in_bookshelf(ct, &path_word) {
                    if let Some(db_arc) = db_opt {
                        let meta = CachedWorkMeta {
                            detail: detail.clone(),
                            default_group: default_group.clone(),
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
                                let cover_changed =
                                    !detail.cover.is_empty() && detail.cover != s.cover;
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
                if still_viewing_ch {
                    batch(|| {
                        global::<DetailChaptersState>().set(DetailChaptersState(chs));
                        global::<DetailChaptersErrorState>().set(DetailChaptersErrorState(None));
                        global::<DetailChaptersLoadingState>()
                            .set(DetailChaptersLoadingState(false));
                    });
                }
            }
            Ok(Err(e)) => {
                if still_viewing_ch {
                    batch(|| {
                        global::<DetailChaptersErrorState>().set(DetailChaptersErrorState(Some(e)));
                        global::<DetailChaptersLoadingState>()
                            .set(DetailChaptersLoadingState(false));
                    });
                }
            }
            Err(e) => {
                if still_viewing_ch {
                    batch(|| {
                        global::<DetailChaptersErrorState>()
                            .set(DetailChaptersErrorState(Some(e.to_string())));
                        global::<DetailChaptersLoadingState>()
                            .set(DetailChaptersLoadingState(false));
                    });
                }
            }
        }
    });
}

fn fetch_detail_chapters_only(
    ct: ContentType,
    pw: String,
    group: String,
    force_refresh: bool,
) {
    let seq = DETAIL_GROUP_SEQ.fetch_add(1, Ordering::SeqCst) + 1;
    batch(|| {
        global::<DetailGroupState>().set(DetailGroupState(group.clone()));
        global::<DetailChaptersLoadingState>().set(DetailChaptersLoadingState(true));
        global::<DetailChaptersErrorState>().set(DetailChaptersErrorState(None));
    });
    let cfg = global::<SettingsState>().get_untracked().0;
    let pw_chk = pw.clone();
    spawn_root(async move {
        let res =
            blocking(move || source::get_chapters_cached(&cfg, ct, &pw, &group, force_refresh))
                .await;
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
        match res {
            Ok(Ok(outcome)) => {
                if outcome.from_stale_cache {
                    notices().notify_info(i18n::t(locale(), "NoticeStaleCache"));
                }
                batch(|| {
                    global::<DetailChaptersState>().set(DetailChaptersState(outcome.data));
                    global::<DetailChaptersErrorState>().set(DetailChaptersErrorState(None));
                    global::<DetailChaptersLoadingState>().set(DetailChaptersLoadingState(false));
                });
            }
            Ok(Err(e)) => batch(|| {
                global::<DetailChaptersErrorState>().set(DetailChaptersErrorState(Some(e)));
                global::<DetailChaptersLoadingState>().set(DetailChaptersLoadingState(false));
            }),
            Err(e) => batch(|| {
                global::<DetailChaptersErrorState>()
                    .set(DetailChaptersErrorState(Some(e.to_string())));
                global::<DetailChaptersLoadingState>().set(DetailChaptersLoadingState(false));
            }),
        }
    });
}

pub fn switch_detail_group(group: String) {
    let Some(detail) = global::<DetailState>().get_untracked().0 else {
        return;
    };
    fetch_detail_chapters_only(detail.content_type, detail.path_word, group, false);
}

