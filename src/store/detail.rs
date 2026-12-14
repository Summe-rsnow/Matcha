//! Work detail & chapter list state, loading, and §06 Shared Element (`X`) transition planning.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use bento::motion::is_reduced_motion;
use nsh_core::prelude::*;

use crate::db::models::{
    CachedWorkMeta, ChapterItem, ContentType, DownloadStatus, WorkDetail, WorkViewMode,
};
use crate::db::operations;
use crate::i18n;
use crate::image_loader;
use crate::source;

use super::settings::locale;
use super::state::*;
use super::*;

pub fn route_scope_name(route: &Route) -> &'static str {
    match route {
        Route::Bookshelf => "bookshelf",
        Route::Discover => "discover",
        Route::Category => "category",
        Route::Rank => "rank",
        Route::Search => "search",
        Route::History => "history",
        Route::Downloads => "downloads",
        _ => "",
    }
}

pub fn shared_cover_key_for_mode(
    scope: &str,
    mode: WorkViewMode,
    ct: ContentType,
    path_word: &str,
) -> String {
    let mode_tag = match mode {
        WorkViewMode::Grid => "grid",
        WorkViewMode::List => "list",
    };
    format!(
        "matcha:cover:{scope}:{mode_tag}:{}:{path_word}",
        ct.key_prefix()
    )
}

pub fn shared_cover_key(scope: &str, ct: ContentType, path_word: &str) -> String {
    let mode = global::<SettingsState>().get_untracked().0.work_view_mode;
    shared_cover_key_for_mode(scope, mode, ct, path_word)
}

pub fn set_grid_viewport_metrics(
    scope: &str,
    scroll_y: f32,
    viewport_h: f32,
    cols: usize,
    card_h: f32,
    gap: f32,
    header_offset: f32,
) {
    let next = GridViewportMetrics {
        scroll_y: scroll_y.max(0.0),
        viewport_h: viewport_h.max(0.0),
        cols: cols.max(1),
        card_h: card_h.max(1.0),
        gap: gap.max(0.0),
        header_offset: header_offset.max(0.0),
    };
    VIEWPORT_METRICS.lock().insert(scope.to_owned(), next);
}

/// Records a mounted card's real `(origin.y, height)` inside its scroll content
/// container (reported by `on_layout`), eliminating row-height / column estimation drift.
pub fn set_card_layout_y(scope: &str, ct: ContentType, path_word: &str, y: f32, height: f32) {
    if height <= 0.5 || !y.is_finite() || !height.is_finite() {
        return;
    }
    CARD_LAYOUT_Y
        .lock()
        .insert((scope.to_owned(), ct, path_word.to_owned()), (y, height));
}

/// Records the live viewable item index range reported by a virtualized `list()`
/// alongside the scope's scroll offset at the time of the callback.
pub fn set_scope_viewable_range(scope: &str, range: Option<(usize, usize)>) {
    let mut map = SCOPE_VIEWABLE_RANGE.lock();
    if let Some((first, last)) = range {
        let scroll_y = VIEWPORT_METRICS
            .lock()
            .get(scope)
            .map(|m| m.scroll_y)
            .unwrap_or(0.0)
            .max(super::navigation::scroll_offset(scope));
        map.insert(scope.to_owned(), (first, last, scroll_y));
    } else {
        map.remove(scope);
    }
}

pub fn is_card_visible_in_scope(
    scope: &str,
    ct: ContentType,
    path_word: &str,
    fallback_index: usize,
) -> bool {
    if scope == "discover" {
        return true;
    }
    let m = VIEWPORT_METRICS
        .lock()
        .get(scope)
        .copied()
        .unwrap_or_default();
    let scroll_y = m.scroll_y.max(super::navigation::scroll_offset(scope));
    if m.viewport_h <= 1.0 {
        return scroll_y <= 1.0;
    }
    if let Some(&(first, last, sample_scroll_y)) = SCOPE_VIEWABLE_RANGE.lock().get(scope)
        && (scroll_y - sample_scroll_y).abs() < m.viewport_h.max(400.0)
    {
        return (first..=last).contains(&fallback_index);
    }
    if let Some(&(local_y, height)) =
        CARD_LAYOUT_Y
            .lock()
            .get(&(scope.to_owned(), ct, path_word.to_owned()))
    {
        let item_top = m.header_offset + local_y;
        let item_bottom = item_top + height;
        return item_bottom > scroll_y + 4.0 && item_top < scroll_y + m.viewport_h - 4.0;
    }
    is_grid_card_visible(scope, fallback_index)
}

pub fn is_grid_card_visible(scope: &str, index: usize) -> bool {
    let m = VIEWPORT_METRICS
        .lock()
        .get(scope)
        .copied()
        .unwrap_or_default();
    let scroll_y = m.scroll_y.max(super::navigation::scroll_offset(scope));
    if m.viewport_h <= 1.0 {
        return scroll_y <= 1.0;
    }
    let cols = m.cols.max(1);
    let row = index / cols;
    let item_top = m.header_offset + (row as f32) * (m.card_h + m.gap);
    let item_bottom = item_top + m.card_h;
    item_bottom > scroll_y + 4.0 && item_top < scroll_y + m.viewport_h - 4.0
}

fn scope_items_for_lookup(scope: &str, ct: ContentType) -> Vec<(ContentType, String)> {
    match scope {
        "bookshelf" => {
            let f = global::<ShelfFilterState>().get_untracked().0;
            global::<BookshelfState>().with_untracked(|b| {
                b.0.iter()
                    .filter(|x| match f {
                        ShelfFilter::All => true,
                        ShelfFilter::Manga => x.content_type == ContentType::Manga,
                        ShelfFilter::Novel => x.content_type == ContentType::Novel,
                    })
                    .map(|x| (x.content_type, x.path_word.clone()))
                    .collect()
            })
        }
        "category" => global::<CatWorksState>().with_untracked(|w| {
            w.0.items
                .iter()
                .map(|x| (x.content_type, x.path_word.clone()))
                .collect()
        }),
        "rank" => global::<RankWorksState>().with_untracked(|w| {
            w.0.items
                .iter()
                .map(|x| (x.content_type, x.path_word.clone()))
                .collect()
        }),
        "search" => global::<SearchWorksState>().with_untracked(|w| {
            w.0.items
                .iter()
                .map(|x| (x.content_type, x.path_word.clone()))
                .collect()
        }),
        "discover" => global::<DiscoverSlotsState>().with_untracked(|s| {
            let mut out = Vec::new();
            let push_slot = |slot: &DiscoverSlot, out: &mut Vec<(ContentType, String)>| {
                if let DiscoverSlot::Ready(items) = slot {
                    for x in items {
                        out.push((x.content_type, x.path_word.clone()));
                    }
                }
            };
            match ct {
                ContentType::Manga => {
                    push_slot(&s.0.banners, &mut out);
                    push_slot(&s.0.recs, &mut out);
                    push_slot(&s.0.newest, &mut out);
                    push_slot(&s.0.popular, &mut out);
                }
                ContentType::Novel => {
                    push_slot(&s.0.novel_popular, &mut out);
                    push_slot(&s.0.novel_latest, &mut out);
                }
            }
            out
        }),
        "history" => global::<HistoryState>().with_untracked(|h| {
            h.0.iter()
                .map(|x| (x.content_type, x.path_word.clone()))
                .collect()
        }),
        _ => Vec::new(),
    }
}

pub fn discover_work_occurrence_count(ct: ContentType, path_word: &str) -> usize {
    scope_items_for_lookup("discover", ct)
        .into_iter()
        .filter(|(c, pw)| *c == ct && pw == path_word)
        .count()
}

pub(super) fn plan_and_begin_detail_transition(
    ct: ContentType,
    path_word: &str,
    cover_url: &str,
    trigger: DetailTrigger,
) {
    let prev_gen = global::<DetailTransitionState>().with_untracked(|s| s.0.generation);
    let next_gen = prev_gen.wrapping_add(1);

    let (kind, fallback, shared_key, scope, in_flight) = match trigger {
        DetailTrigger::NonGrid => {
            if is_reduced_motion() {
                (
                    DetailTransitionKind::Instant,
                    DetailTransitionFallback::ReducedMotion,
                    None,
                    String::new(),
                    false,
                )
            } else {
                (
                    DetailTransitionKind::Navigation,
                    DetailTransitionFallback::NonGridTrigger,
                    None,
                    String::new(),
                    false,
                )
            }
        }
        DetailTrigger::CoverCard {
            scope,
            index,
            duplicate_count,
        } => {
            let scope_str = scope.to_owned();
            let dup_count = duplicate_count.max(
                scope_items_for_lookup(scope, ct)
                    .into_iter()
                    .filter(|(c, pw)| *c == ct && pw == path_word)
                    .count(),
            );
            let cover_ok = !cover_url.trim().is_empty() && !untracked(|| is_image_failed(cover_url));
            let visible = is_card_visible_in_scope(scope, ct, path_word, index);

            if is_reduced_motion() {
                (
                    DetailTransitionKind::Instant,
                    DetailTransitionFallback::ReducedMotion,
                    None,
                    scope_str,
                    false,
                )
            } else if dup_count > 1 {
                (
                    DetailTransitionKind::Navigation,
                    DetailTransitionFallback::DuplicateId,
                    None,
                    scope_str,
                    false,
                )
            } else if !cover_ok {
                (
                    DetailTransitionKind::Navigation,
                    DetailTransitionFallback::ImageFailed,
                    None,
                    scope_str,
                    false,
                )
            } else if !visible {
                (
                    DetailTransitionKind::Navigation,
                    DetailTransitionFallback::SourceOffscreen,
                    None,
                    scope_str,
                    false,
                )
            } else {
                (
                    DetailTransitionKind::SharedElement,
                    DetailTransitionFallback::None,
                    Some(shared_cover_key(scope, ct, path_word)),
                    scope_str,
                    true,
                )
            }
        }
    };

    let next_telemetry = DetailTransitionTelemetry {
        kind,
        fallback,
        back_kind: DetailTransitionKind::Instant,
        back_fallback: DetailTransitionFallback::None,
        shared_key,
        scope,
        content_type: ct,
        path_word: path_word.to_owned(),
        in_flight,
        suppress_return_shared: false,
        generation: next_gen,
    };
    *LAST_DETAIL_TELEMETRY.lock() = next_telemetry.clone();
    global::<DetailTransitionState>().set(DetailTransitionState(next_telemetry));

    if in_flight {
        set_timeout_root(Duration::from_millis(310), move || {
            {
                let mut guard = LAST_DETAIL_TELEMETRY.lock();
                if guard.generation == next_gen {
                    guard.in_flight = false;
                }
            }
            global::<DetailTransitionState>().update(|s| {
                if s.0.generation == next_gen {
                    s.0.in_flight = false;
                }
            });
        });
    }
}

pub(super) fn plan_back_from_detail_transition(target_route: &Route) {
    let cur = global::<DetailTransitionState>().with_untracked(|s| s.0.clone());
    let next_gen = cur.generation.wrapping_add(1);
    let detail_now = global::<DetailState>().with_untracked(|d| d.0.clone());
    let target_scope = route_scope_name(target_route);

    if is_reduced_motion() {
        let next_telemetry = DetailTransitionTelemetry {
            kind: cur.kind,
            fallback: cur.fallback,
            back_kind: DetailTransitionKind::Instant,
            back_fallback: DetailTransitionFallback::ReducedMotion,
            shared_key: None,
            scope: target_scope.to_owned(),
            content_type: cur.content_type,
            path_word: cur.path_word,
            in_flight: false,
            suppress_return_shared: true,
            generation: next_gen,
        };
        *LAST_DETAIL_TELEMETRY.lock() = next_telemetry.clone();
        global::<DetailTransitionState>().set(DetailTransitionState(next_telemetry));
        return;
    }

    if cur.in_flight && cur.kind == DetailTransitionKind::SharedElement {
        let next_telemetry = DetailTransitionTelemetry {
            kind: cur.kind,
            fallback: cur.fallback,
            back_kind: DetailTransitionKind::Navigation,
            back_fallback: DetailTransitionFallback::Interrupted,
            shared_key: None,
            scope: target_scope.to_owned(),
            content_type: cur.content_type,
            path_word: cur.path_word,
            in_flight: false,
            suppress_return_shared: true,
            generation: next_gen,
        };
        *LAST_DETAIL_TELEMETRY.lock() = next_telemetry.clone();
        global::<DetailTransitionState>().set(DetailTransitionState(next_telemetry));
        return;
    }

    let Some(detail_rec) = detail_now else {
        let next_telemetry = DetailTransitionTelemetry {
            kind: cur.kind,
            fallback: cur.fallback,
            back_kind: DetailTransitionKind::Navigation,
            back_fallback: DetailTransitionFallback::SourceOffscreen,
            shared_key: None,
            scope: target_scope.to_owned(),
            content_type: cur.content_type,
            path_word: cur.path_word,
            in_flight: false,
            suppress_return_shared: true,
            generation: next_gen,
        };
        *LAST_DETAIL_TELEMETRY.lock() = next_telemetry.clone();
        global::<DetailTransitionState>().set(DetailTransitionState(next_telemetry));
        return;
    };

    let items = scope_items_for_lookup(target_scope, detail_rec.content_type);
    let matches: Vec<usize> = items
        .iter()
        .enumerate()
        .filter(|(_, (c, pw))| *c == detail_rec.content_type && pw == &detail_rec.path_word)
        .map(|(idx, _)| idx)
        .collect();
    let cover_ok =
        !detail_rec.cover.trim().is_empty() && !untracked(|| is_image_failed(&detail_rec.cover));

    let (back_kind, back_fallback, shared_key, suppress) =
        if cur.kind != DetailTransitionKind::SharedElement || cur.scope != target_scope {
            (
                DetailTransitionKind::Navigation,
                if cur.fallback == DetailTransitionFallback::None {
                    DetailTransitionFallback::NonGridTrigger
                } else {
                    cur.fallback
                },
                None,
                true,
            )
        } else if matches.len() > 1 {
            (
                DetailTransitionKind::Navigation,
                DetailTransitionFallback::DuplicateId,
                None,
                true,
            )
        } else if !cover_ok {
            (
                DetailTransitionKind::Navigation,
                DetailTransitionFallback::ImageFailed,
                None,
                true,
            )
        } else if matches.first().is_none_or(|&idx| {
            !is_card_visible_in_scope(
                target_scope,
                detail_rec.content_type,
                &detail_rec.path_word,
                idx,
            )
        }) {
            (
                DetailTransitionKind::Navigation,
                DetailTransitionFallback::SourceOffscreen,
                None,
                true,
            )
        } else {
            (
                DetailTransitionKind::SharedElement,
                DetailTransitionFallback::None,
                Some(shared_cover_key(
                    target_scope,
                    detail_rec.content_type,
                    &detail_rec.path_word,
                )),
                false,
            )
        };

    let next_telemetry = DetailTransitionTelemetry {
        kind: cur.kind,
        fallback: cur.fallback,
        back_kind,
        back_fallback,
        shared_key,
        scope: target_scope.to_owned(),
        content_type: detail_rec.content_type,
        path_word: detail_rec.path_word,
        in_flight: false,
        suppress_return_shared: suppress,
        generation: next_gen,
    };
    *LAST_DETAIL_TELEMETRY.lock() = next_telemetry.clone();
    global::<DetailTransitionState>().set(DetailTransitionState(next_telemetry));
}

/// Returns `true` while the source cover for `(scope, ct, path_word)` is lifted into Detail.
pub fn is_shared_cover_lifted(scope: &str, ct: ContentType, path_word: &str) -> bool {
    if !matches!(global::<RouteState>().get().0, Route::Detail { .. }) {
        return false;
    }
    global::<DetailTransitionState>().with(|s| {
        s.0.kind == DetailTransitionKind::SharedElement
            && s.0.scope == scope
            && s.0.content_type == ct
            && s.0.path_word == path_word
            && s.0.shared_key.is_some()
    })
}

/// Computes the scoped `View::shared_element` key for a collection card cover in an explicit
/// [`WorkViewMode`], returning `None` under `is_reduced_motion()`, duplicate IDs, failed cover
/// loads, or mid-flight back-interrupt suppression.
///
/// Namespacing by view mode ensures Grid ↔ List toggles never accidentally pair a subset of
/// currently mounted covers across layouts while keeping Cover ↔ Detail `X` transitions intact.
pub fn card_shared_element_key_for_mode(
    scope: &str,
    mode: WorkViewMode,
    ct: ContentType,
    path_word: &str,
    cover_url: &str,
    duplicate_count: usize,
) -> Option<Arc<str>> {
    if is_reduced_motion()
        || duplicate_count > 1
        || path_word.is_empty()
        || cover_url.trim().is_empty()
        || is_image_failed(cover_url)
    {
        return None;
    }
    let suppressed = global::<DetailTransitionState>().with(|s| {
        s.0.suppress_return_shared
            && s.0.scope == scope
            && s.0.content_type == ct
            && s.0.path_word == path_word
    });
    if suppressed {
        return None;
    }
    Some(Arc::from(shared_cover_key_for_mode(
        scope, mode, ct, path_word,
    )))
}

/// Computes the scoped `View::shared_element` key for a collection card cover using the active
/// view mode.
pub fn card_shared_element_key(
    scope: &str,
    ct: ContentType,
    path_word: &str,
    cover_url: &str,
    duplicate_count: usize,
) -> Option<Arc<str>> {
    let mode = global::<SettingsState>().get().0.work_view_mode;
    card_shared_element_key_for_mode(scope, mode, ct, path_word, cover_url, duplicate_count)
}

/// Computes the `View::shared_element` key for the Detail hero cover.
pub fn detail_shared_element_key() -> Option<Arc<str>> {
    if is_reduced_motion() {
        return None;
    }
    global::<DetailTransitionState>().with(|s| {
        if s.0.kind == DetailTransitionKind::SharedElement {
            s.0.shared_key.as_deref().map(Arc::from)
        } else {
            None
        }
    })
}

pub fn detail_transition_kind() -> DetailTransitionKind {
    if is_reduced_motion() {
        return DetailTransitionKind::Instant;
    }
    global::<DetailTransitionState>().with(|s| s.0.kind)
}

pub fn detail_transition_telemetry() -> DetailTransitionTelemetry {
    LAST_DETAIL_TELEMETRY.lock().clone()
}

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
    notices().notify_info(i18n::t(locale(), "NoticeLoadingChapters"));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_card_visibility_accounts_for_measured_header_offset() {
        let scope = "ki001-test-scope";
        // Banner height + gap = 96pt; 3 cols; card_h = 200pt; gap = 12pt; viewport_h = 600pt.
        // Row 0 spans [96, 296]. Row 3 spans [96 + 3*212, 96 + 3*212 + 200] = [732, 932].
        set_grid_viewport_metrics(scope, 240.0, 600.0, 3, 200.0, 12.0, 96.0);
        // At scroll_y = 240, viewport covers [240, 840]:
        // - Row 0 bottom is 296 > 244 -> visible (would be misjudged offscreen if header_offset were 0!)
        assert!(is_grid_card_visible(scope, 0));
        // - Row 3 top is 732 < 836 -> visible
        assert!(is_grid_card_visible(scope, 9));
        // - Row 4 top is 944 >= 836 -> offscreen
        assert!(!is_grid_card_visible(scope, 12));

        // Scroll past row 0 completely (scroll_y = 300 > 296):
        set_grid_viewport_metrics(scope, 300.0, 600.0, 3, 200.0, 12.0, 96.0);
        assert!(!is_grid_card_visible(scope, 0));
        assert!(is_grid_card_visible(scope, 3));

        // Real measured card layout overrides formula estimation completely (e.g. tall wrapped card):
        set_card_layout_y(scope, ContentType::Manga, "tall-card", 420.0, 260.0);
        // Real span: [96 + 420, 96 + 420 + 260] = [516, 776], inside viewport [300, 900]:
        assert!(is_card_visible_in_scope(scope, ContentType::Manga, "tall-card", 99));
        // Scroll past its real bottom (scroll_y = 780):
        set_grid_viewport_metrics(scope, 780.0, 600.0, 3, 200.0, 12.0, 96.0);
        assert!(!is_card_visible_in_scope(scope, ContentType::Manga, "tall-card", 0));
    }
}

