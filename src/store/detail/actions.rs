//! User-facing work detail navigation, quick continue reading, refresh, and chapter group commands.

use nsh_core::prelude::*;

use crate::db::models::{CachedWorkMeta, ChapterItem, ContentType, DownloadStatus, WorkDetail};
use crate::db::operations;
use crate::i18n;
use crate::source;

use super::fetch::{fetch_detail_async, fetch_detail_chapters_only};
use super::transition::plan_and_begin_detail_transition;
use crate::store::settings::locale;
use crate::store::state::*;
use crate::store::*;

/// Opens the reader directly for a work (jumping straight to its last-read chapter/position,
/// or first chapter if unread), bypassing the Detail screen.
/// Uses cached work metadata or local downloads immediately when available; otherwise fetches
/// the chapter list in the background and enters the reader automatically.
pub fn quick_continue_reading(ct: ContentType, path_word: String, title: String, cover: String) {
    let hist = history_for(ct, &path_word);
    let open_with_chapters =
        |chapters: Vec<ChapterItem>, detail_opt: Option<(WorkDetail, String)>| {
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
                .map(|h| {
                    if h.position == usize::MAX {
                        0
                    } else {
                        h.position
                    }
                })
                .unwrap_or(0);
            if let Some(cid) = target_id {
                match ct {
                    ContentType::Manga => open_manga_reader(
                        path_word.clone(),
                        title.clone(),
                        cover.clone(),
                        chapters,
                        cid,
                        pos,
                    ),
                    ContentType::Novel => open_novel_reader(
                        path_word.clone(),
                        title.clone(),
                        cover.clone(),
                        chapters,
                        cid,
                        pos,
                    ),
                }
            }
        };

    // 1. Try cached work metadata in DB (drop lock BEFORE opening reader to avoid re-entrant deadlock)
    let cached_opt = current_db()
        .and_then(|db_arc| operations::get_shelf_meta(&db_arc.lock(), ct, &path_word).ok())
        .flatten();
    if let Some(cached) = cached_opt
        && !cached.chapters.is_empty()
    {
        open_with_chapters(cached.chapters, Some((cached.detail, cached.default_group)));
        return;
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
    notices().notify_info(i18n::t(locale(), "NoticeLoadingChapters"));
    spawn_root(async move {
        let cfg_bg = cfg.clone();
        let pw_bg = path_word.clone();
        let res = blocking(
            move || -> Result<(WorkDetail, String, Vec<ChapterItem>), String> {
                let detail = source::get_work_detail_cached(&cfg_bg, ct, &pw_bg, false)?.data;
                let default_group = detail
                    .groups
                    .first()
                    .map(|g| g.path_word.clone())
                    .unwrap_or_else(|| "default".to_owned());
                let chapters =
                    source::get_chapters_cached(&cfg_bg, ct, &pw_bg, &default_group, false)?.data;
                Ok((detail, default_group, chapters))
            },
        )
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
                    .map(|h| {
                        if h.position == usize::MAX {
                            0
                        } else {
                            h.position
                        }
                    })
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

/// Opens the Detail screen with an already-known [`crate::db::models::WorkSummary`] pre-populated
/// so the hero card renders at 0ms while full metadata and chapter tiles load progressively.
pub fn open_detail_with_preview(summary: crate::db::models::WorkSummary) {
    open_detail_with_preview_triggered(summary, DetailTrigger::NonGrid);
}

/// Opens the Detail screen from a cover card inside `scope` at `index`, enabling §06
/// Shared Element (`X`) transitions when safe, or cleanly falling back to `N`/`I`.
pub fn open_detail_from_card(
    summary: crate::db::models::WorkSummary,
    scope: &'static str,
    index: usize,
    duplicate_count: usize,
) {
    open_detail_with_preview_triggered(
        summary,
        DetailTrigger::CoverCard {
            scope,
            index,
            duplicate_count,
        },
    );
}

fn peek_fresh_detail_bundle(
    ct: ContentType,
    path_word: &str,
) -> Option<(WorkDetail, String, Option<Vec<ChapterItem>>)> {
    let cfg = global::<SettingsState>().get_untracked().0;
    let detail = source::peek_work_detail_cached(&cfg, ct, path_word)?;
    let default_group = detail
        .groups
        .first()
        .map(|g| g.path_word.clone())
        .unwrap_or_else(|| "default".to_owned());
    let chapters = source::peek_chapters_cached(&cfg, ct, path_word, &default_group);
    Some((detail, default_group, chapters))
}

fn open_detail_with_preview_triggered(
    summary: crate::db::models::WorkSummary,
    trigger: DetailTrigger,
) {
    let ct = summary.content_type;
    let path_word = summary.path_word.clone();
    let cached_meta = current_db()
        .and_then(|db_arc| operations::get_shelf_meta(&db_arc.lock(), ct, &path_word).ok())
        .flatten();
    let fresh_api = peek_fresh_detail_bundle(ct, &path_word);
    let has_cached = cached_meta.is_some() || fresh_api.is_some();

    let effective_cover = fresh_api
        .as_ref()
        .map(|(d, _, _)| d.cover.clone())
        .filter(|c| !c.trim().is_empty())
        .or_else(|| {
            cached_meta
                .as_ref()
                .map(|m| m.detail.cover.clone())
                .filter(|c| !c.trim().is_empty())
        })
        .unwrap_or_else(|| summary.cover.clone());
    plan_and_begin_detail_transition(ct, &path_word, &effective_cover, trigger);

    let mut need_async_fetch = true;
    if let Some((detail, default_group, Some(chapters))) = fresh_api {
        let cover = detail.cover.clone();
        batch(|| {
            global::<DetailState>().set(DetailState(Some(detail)));
            global::<DetailPreviewOnlyState>().set(DetailPreviewOnlyState(false));
            global::<DetailGroupState>().set(DetailGroupState(default_group));
            global::<DetailChaptersState>().set(DetailChaptersState(chapters));
            global::<DetailChaptersLoadingState>().set(DetailChaptersLoadingState(false));
            global::<DetailChaptersErrorState>().set(DetailChaptersErrorState(None));
            global::<DetailErrorState>().set(DetailErrorState(None));
            global::<DetailLoadingState>().set(DetailLoadingState(false));
        });
        request_image(&cover);
        need_async_fetch = false;
    } else if let Some(meta) = cached_meta {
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
    } else if let Some((detail, default_group, None)) = fresh_api {
        let cover = detail.cover.clone();
        batch(|| {
            global::<DetailState>().set(DetailState(Some(detail)));
            global::<DetailPreviewOnlyState>().set(DetailPreviewOnlyState(false));
            global::<DetailGroupState>().set(DetailGroupState(default_group));
            global::<DetailChaptersState>().set(DetailChaptersState(Vec::new()));
            global::<DetailChaptersLoadingState>().set(DetailChaptersLoadingState(true));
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

    if need_async_fetch {
        fetch_detail_async(ct, path_word, has_cached, false);
    }
}

pub fn open_detail(ct: ContentType, path_word: String) {
    let cached_meta = current_db()
        .and_then(|db_arc| operations::get_shelf_meta(&db_arc.lock(), ct, &path_word).ok())
        .flatten();
    let fresh_api = peek_fresh_detail_bundle(ct, &path_word);
    let has_cached = cached_meta.is_some() || fresh_api.is_some();
    let cover_hint = fresh_api
        .as_ref()
        .map(|(d, _, _)| d.cover.clone())
        .or_else(|| cached_meta.as_ref().map(|m| m.detail.cover.clone()))
        .unwrap_or_default();
    plan_and_begin_detail_transition(ct, &path_word, &cover_hint, DetailTrigger::NonGrid);

    let mut need_async_fetch = true;
    if let Some((detail, default_group, Some(chapters))) = fresh_api {
        let cover = detail.cover.clone();
        batch(|| {
            global::<DetailState>().set(DetailState(Some(detail)));
            global::<DetailPreviewOnlyState>().set(DetailPreviewOnlyState(false));
            global::<DetailGroupState>().set(DetailGroupState(default_group));
            global::<DetailChaptersState>().set(DetailChaptersState(chapters));
            global::<DetailChaptersLoadingState>().set(DetailChaptersLoadingState(false));
            global::<DetailChaptersErrorState>().set(DetailChaptersErrorState(None));
            global::<DetailErrorState>().set(DetailErrorState(None));
            global::<DetailLoadingState>().set(DetailLoadingState(false));
        });
        request_image(&cover);
        need_async_fetch = false;
    } else if let Some(meta) = cached_meta {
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
    } else if let Some((detail, default_group, None)) = fresh_api {
        let cover = detail.cover.clone();
        batch(|| {
            global::<DetailState>().set(DetailState(Some(detail)));
            global::<DetailPreviewOnlyState>().set(DetailPreviewOnlyState(false));
            global::<DetailGroupState>().set(DetailGroupState(default_group));
            global::<DetailChaptersState>().set(DetailChaptersState(Vec::new()));
            global::<DetailChaptersLoadingState>().set(DetailChaptersLoadingState(true));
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

    if need_async_fetch {
        fetch_detail_async(ct, path_word, has_cached, false);
    }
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

pub fn switch_detail_group(group: String) {
    let Some(detail) = global::<DetailState>().get_untracked().0 else {
        return;
    };
    fetch_detail_chapters_only(detail.content_type, detail.path_word, group, false);
}
