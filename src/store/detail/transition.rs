//! §06 Shared Element (`X`) cover-to-detail transition planning and viewport visibility tracking.

use std::sync::Arc;
use std::time::Duration;

use bento::motion::is_reduced_motion;
use nsh_core::prelude::*;

use crate::db::models::{ContentType, WorkViewMode};

use crate::store::state::*;
use crate::store::*;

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
            .max(scroll_offset(scope));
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
    let scroll_y = m.scroll_y.max(scroll_offset(scope));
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
    let scroll_y = m.scroll_y.max(scroll_offset(scope));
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

pub(in crate::store) fn plan_and_begin_detail_transition(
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
            let cover_ok =
                !cover_url.trim().is_empty() && !untracked(|| is_image_failed(cover_url));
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

pub(in crate::store) fn plan_back_from_detail_transition(target_route: &Route) {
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
/// Namespacing by view mode ensures Grid <-> List toggles never accidentally pair a subset of
/// currently mounted covers across layouts while keeping Cover <-> Detail `X` transitions intact.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_card_visibility_accounts_for_measured_header_offset() {
        let scope = "ki001-test-scope";
        set_grid_viewport_metrics(scope, 240.0, 600.0, 3, 200.0, 12.0, 96.0);
        assert!(is_grid_card_visible(scope, 0));
        assert!(is_grid_card_visible(scope, 9));
        assert!(!is_grid_card_visible(scope, 12));

        set_grid_viewport_metrics(scope, 300.0, 600.0, 3, 200.0, 12.0, 96.0);
        assert!(!is_grid_card_visible(scope, 0));
        assert!(is_grid_card_visible(scope, 3));

        set_card_layout_y(scope, ContentType::Manga, "tall-card", 420.0, 260.0);
        assert!(is_card_visible_in_scope(
            scope,
            ContentType::Manga,
            "tall-card",
            99
        ));
        set_grid_viewport_metrics(scope, 780.0, 600.0, 3, 200.0, 12.0, 96.0);
        assert!(!is_card_visible_in_scope(
            scope,
            ContentType::Manga,
            "tall-card",
            0
        ));
    }
}
