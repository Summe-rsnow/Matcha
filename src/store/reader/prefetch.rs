//! Cross-page and cross-chapter manga prefetch window planning & cancellation.

use std::sync::atomic::Ordering;

use nsh_core::prelude::*;

use crate::db::models::PageLayout;
use crate::source;

use crate::store::state::*;
use crate::store::*;

const MAX_CROSS_CHAPTER_PREFETCH_HOPS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChapterPrefetchDir {
    Next,
    Prev,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct MangaPrefetchPlan {
    visible: Vec<usize>,
    ahead: Vec<usize>,
    behind: Vec<usize>,
    next_chapter_count: usize,
    prev_chapter_count: usize,
}

fn compute_manga_prefetch_plan(
    page_idx: usize,
    page_len: usize,
    is_double: bool,
) -> MangaPrefetchPlan {
    if page_len == 0 {
        return MangaPrefetchPlan {
            visible: Vec::new(),
            ahead: Vec::new(),
            behind: Vec::new(),
            next_chapter_count: 0,
            prev_chapter_count: 0,
        };
    }
    let idx = page_idx.min(page_len - 1);
    let current_span = if is_double { 2 } else { 1 };
    let lookahead = if is_double {
        DOUBLE_PAGE_PREFETCH_AHEAD
    } else {
        SINGLE_PAGE_PREFETCH_AHEAD
    };
    let lookbehind = if is_double {
        DOUBLE_PAGE_PREFETCH_BEHIND
    } else {
        SINGLE_PAGE_PREFETCH_BEHIND
    };
    let min_cross = if is_double { 4 } else { 2 };

    let vis_end = idx.saturating_add(current_span).min(page_len);
    let visible = (idx..vis_end).collect();

    let target_end = idx.saturating_add(current_span + lookahead);
    let ahead = (vis_end..target_end.min(page_len)).collect();
    let next_chapter_count = if target_end > page_len {
        (target_end - page_len).max(min_cross)
    } else {
        0
    };

    let behind_start = idx.saturating_sub(lookbehind);
    let behind = (behind_start..idx).rev().collect();
    let prev_chapter_count = if idx < lookbehind {
        (lookbehind - idx).max(min_cross)
    } else {
        0
    };

    MangaPrefetchPlan {
        visible,
        ahead,
        behind,
        next_chapter_count,
        prev_chapter_count,
    }
}

/// Prefetches manga pages around `page_idx` both ahead (4 single / 8 double) and behind
/// (2 single / 4 double), and automatically crosses into adjacent next/previous chapters
/// when the prefetch window reaches either chapter boundary.
pub fn prefetch_manga_around(page_idx: usize) {
    if READER_PREFETCH_PAUSED.load(Ordering::Acquire) {
        return;
    }
    let pages = global::<MangaPagesState>().get_untracked().0;
    if pages.is_empty() {
        return;
    }
    let is_double = global::<SettingsState>().get_untracked().0.layout == PageLayout::Double;
    let plan = compute_manga_prefetch_plan(page_idx, pages.len(), is_double);

    {
        let mut vis = READER_VISIBLE_PATHS.lock();
        for &idx in &plan.visible {
            if let Some(p) = pages.get(idx) {
                vis.insert(p.clone());
            }
        }
    }

    for &idx in &plan.visible {
        if let Some(url) = pages.get(idx) {
            request_content_image_visible(url);
        }
    }
    for &idx in &plan.ahead {
        if let Some(url) = pages.get(idx) {
            request_content_image(url);
        }
    }
    for &idx in &plan.behind {
        if let Some(url) = pages.get(idx) {
            request_content_image(url);
        }
    }

    let ch_idx = global::<ReaderChapterIdxState>().get_untracked().0;
    let pw = global::<ReaderPathWordState>().get_untracked().0;
    if plan.next_chapter_count > 0 {
        prefetch_adjacent_chapter_pages(
            pw.clone(),
            ch_idx + 1,
            ChapterPrefetchDir::Next,
            plan.next_chapter_count,
            MAX_CROSS_CHAPTER_PREFETCH_HOPS,
        );
    }
    if plan.prev_chapter_count > 0 && ch_idx > 0 {
        prefetch_adjacent_chapter_pages(
            pw,
            ch_idx - 1,
            ChapterPrefetchDir::Prev,
            plan.prev_chapter_count,
            MAX_CROSS_CHAPTER_PREFETCH_HOPS,
        );
    }
}

fn enqueue_adjacent_chapter_slice(
    pages: &[String],
    dir: ChapterPrefetchDir,
    count: usize,
) -> usize {
    match dir {
        ChapterPrefetchDir::Next => {
            for url in pages.iter().take(count) {
                request_content_image(url);
            }
        }
        ChapterPrefetchDir::Prev => {
            for url in pages.iter().rev().take(count) {
                request_content_image(url);
            }
        }
    }
    count.saturating_sub(pages.len())
}

fn next_adjacent_chapter_idx(ch_idx: usize, dir: ChapterPrefetchDir) -> Option<usize> {
    match dir {
        ChapterPrefetchDir::Next => ch_idx.checked_add(1),
        ChapterPrefetchDir::Prev => ch_idx.checked_sub(1),
    }
}

fn prefetch_adjacent_chapter_pages(
    path_word: String,
    ch_idx: usize,
    dir: ChapterPrefetchDir,
    count: usize,
    hops_left: usize,
) {
    if READER_PREFETCH_PAUSED.load(Ordering::Acquire) || count == 0 || hops_left == 0 {
        return;
    }
    let Some(chapter_id) =
        global::<ReaderChaptersState>().with_untracked(|c| c.0.get(ch_idx).map(|ch| ch.id.clone()))
    else {
        return;
    };
    let key = (path_word.clone(), chapter_id.clone());
    if let Some(cached_pages) = CHAPTER_PAGES_CACHE.lock().get(&key).cloned() {
        let remaining = enqueue_adjacent_chapter_slice(&cached_pages, dir, count);
        if remaining > 0
            && let Some(next_idx) = next_adjacent_chapter_idx(ch_idx, dir)
        {
            prefetch_adjacent_chapter_pages(path_word, next_idx, dir, remaining, hops_left - 1);
        }
        return;
    }
    {
        let mut inflight = IN_FLIGHT_CHAPTER_PAGES.lock();
        if !inflight.insert(key.clone()) {
            return;
        }
    }
    let cfg = global::<SettingsState>().get_untracked().0;
    let gate_epoch = CHAPTER_GATE.current();
    spawn_root(async move {
        let pw_bg = path_word.clone();
        let cid_bg = chapter_id.clone();
        let res = blocking(move || source::get_manga_chapter_pages(&cfg, &pw_bg, &cid_bg)).await;
        IN_FLIGHT_CHAPTER_PAGES.lock().remove(&key);
        if !CHAPTER_GATE.is_current(gate_epoch) {
            HOOK_STALE_CANCELS.fetch_add(1, Ordering::AcqRel);
            return;
        }
        if let Ok(Ok(pages)) = res {
            let remaining = if !READER_PREFETCH_PAUSED.load(Ordering::Acquire) {
                enqueue_adjacent_chapter_slice(&pages, dir, count)
            } else {
                0
            };
            CHAPTER_PAGES_CACHE.lock().insert(key, pages);
            if remaining > 0
                && !READER_PREFETCH_PAUSED.load(Ordering::Acquire)
                && let Some(next_idx) = next_adjacent_chapter_idx(ch_idx, dir)
            {
                prefetch_adjacent_chapter_pages(path_word, next_idx, dir, remaining, hops_left - 1);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefetch_plan_single_page_ahead_and_behind_in_middle() {
        let plan = compute_manga_prefetch_plan(10, 20, false);
        assert_eq!(plan.visible, vec![10]);
        assert_eq!(plan.ahead, vec![11, 12, 13, 14]);
        assert_eq!(plan.behind, vec![9, 8]);
        assert_eq!(plan.next_chapter_count, 0);
        assert_eq!(plan.prev_chapter_count, 0);
    }

    #[test]
    fn prefetch_plan_double_page_doubles_ahead_behind_and_cross_chapter() {
        let mid = compute_manga_prefetch_plan(10, 25, true);
        assert_eq!(mid.visible, vec![10, 11]);
        assert_eq!(mid.ahead, vec![12, 13, 14, 15, 16, 17, 18, 19]);
        assert_eq!(mid.behind, vec![9, 8, 7, 6]);
        assert_eq!(mid.next_chapter_count, 0);
        assert_eq!(mid.prev_chapter_count, 0);

        let start = compute_manga_prefetch_plan(0, 25, true);
        assert_eq!(start.visible, vec![0, 1]);
        assert!(start.behind.is_empty());
        assert_eq!(start.prev_chapter_count, 4);
        assert_eq!(start.next_chapter_count, 0);

        let end = compute_manga_prefetch_plan(22, 25, true);
        assert_eq!(end.visible, vec![22, 23]);
        assert_eq!(end.ahead, vec![24]);
        assert_eq!(end.behind, vec![21, 20, 19, 18]);
        assert_eq!(end.next_chapter_count, 7);
        assert_eq!(end.prev_chapter_count, 0);
    }

    #[test]
    fn prefetch_plan_crosses_both_boundaries_on_short_chapter() {
        let plan = compute_manga_prefetch_plan(0, 1, false);
        assert_eq!(plan.visible, vec![0]);
        assert!(plan.ahead.is_empty());
        assert!(plan.behind.is_empty());
        assert_eq!(plan.next_chapter_count, 4);
        assert_eq!(plan.prev_chapter_count, 2);
    }
}
