//! Shared page layout primitives, scroll containers, async state shells, and
//! mobile action-sheet helpers to keep all Matcha screens DRY and platform-tuned.

use bento::shell::{effective_safe_insets, is_mobile_platform, LayoutMetrics, SafeInsets};
use bento::ui::{ActionSheetItem, ActionSheetTone};
use nsh_base::theme;
use nsh_core::prelude::*;
use nsh_core::{PanActivation, PanDirection};

use crate::db::models::{PagedWorks, WorkSummary, WorkViewMode};
use crate::store;

use super::{
    action, border_color, empty_state, grid_gap, icons, is_reduced_motion, radius_tier, t,
    text_color_role, work_grid_skeleton, work_item_view_scoped, BorderRole, ButtonKind, RadiusTier,
    TextRole,
};

/// Current platform layout metrics (delegated to `bento::shell::LayoutMetrics`).
pub fn metrics() -> LayoutMetrics {
    LayoutMetrics::current()
}

/// Current effective safe-area insets (notches, gesture bars, physical R-corners).
pub fn safe_insets() -> SafeInsets {
    effective_safe_insets()
}

/// Bottom padding and horizontal page margins shared with `bento::shell`.
pub use bento::shell::{bottom_scroll_clearance, page_horizontal_padding};

/// Opens the mobile bottom action sheet for a [`WorkSummary`].
pub fn open_work_summary_sheet(work: WorkSummary) {
    let ct = work.content_type;
    let pw = work.path_word.clone();
    let title = work.title.clone();
    let subtitle = if !work.authors.is_empty() {
        Some(SharedString::from(work.authors.join(" / ")))
    } else if !work.status_display.is_empty() {
        Some(SharedString::from(work.status_display.clone()))
    } else {
        None
    };

    store::open_action_sheet(title, subtitle, move || {
        let in_shelf = store::is_in_bookshelf(ct, &pw);
        let work_open = work.clone();
        let work_toggle = work.clone();
        vec![
            ActionSheetItem::new(t("ContextOpenDetail"), move || {
                store::open_detail_with_preview(work_open.clone());
            })
            .with_icon(icons::BOOK_OPEN),
            ActionSheetItem::new(
                if in_shelf {
                    t("BookshelfRemove")
                } else {
                    t("BookshelfAdd")
                },
                move || {
                    store::toggle_bookshelf_for_summary(work_toggle.clone());
                },
            )
            .with_icon(if in_shelf {
                icons::TRASH
            } else {
                icons::BOOKMARK
            })
            .with_tone(if in_shelf {
                ActionSheetTone::Destructive
            } else {
                ActionSheetTone::Primary
            }),
        ]
    });
}

/// Standard page header bar.
///
/// On desktop, renders the page title on the left and action controls on the right.
/// On mobile, when `hide_title_on_mobile` is `true` (because the mobile top bar
/// or explore subtabs already name the current view), collapses the redundant
/// title so the user reclaims vertical screen space for content.
pub fn screen_toolbar(
    title_el: impl IntoElement,
    actions_el: impl IntoElement,
    hide_title_on_mobile: bool,
) -> impl IntoElement {
    let mobile = is_mobile_platform();
    let (pad_l, pad_r) = page_horizontal_padding();
    let mut row = view()
        .w_full()
        .pl(px(pad_l))
        .pr(px(pad_r))
        .flex_row()
        .items_center()
        .justify_between()
        .gap_2();

    if mobile && hide_title_on_mobile {
        row = row.justify_end();
    } else {
        row = row.child(title_el);
    }
    row.child(actions_el)
}

/// Shared loading / error-with-retry / ready body wrapper (re-exported from Bento).
pub use bento::ui::async_state_shell;

/// Unified vertical scroll container for work grids/lists that automatically:
/// - remembers and restores scroll position under `scroll_key`
/// - drives mobile floating dock auto-hide/reveal on scroll
/// - updates `card_w` (and optional `container_w`) from live layout width
/// Publishes accurate grid/list viewport metrics (including measured header height and
/// list-mode single-column row height) for shared-element `X` visibility planning.
fn publish_work_viewport_metrics(
    scroll_key: &str,
    scroll_y: f32,
    viewport_h: f32,
    inner_w: f32,
    card_w: f32,
    header_h: f32,
    list_row_h: f32,
) {
    if viewport_h <= 10.0 || inner_w <= 100.0 {
        return;
    }
    let is_list = untracked(store::work_view_mode) == WorkViewMode::List;
    let (cols, card_h, gap) = if is_list {
        (1usize, list_row_h, 10.0_f32)
    } else {
        let g = grid_gap();
        let cols = ((inner_w + g) / (card_w + g)).floor().max(1.0) as usize;
        let card_h = (card_w * 1.32).round() + 54.0;
        (cols, card_h, g)
    };
    let header_offset = header_h.max(0.0);
    store::set_grid_viewport_metrics(
        scroll_key,
        scroll_y,
        viewport_h,
        cols,
        card_h,
        gap,
        header_offset,
    );
}

/// Shared scroll container for non-paginated work screens (Bookshelf, Discover):
/// - persists and restores scroll position per `scroll_key`,
/// - responds to active-tab re-tap scroll-to-top ticks,
/// - computes responsive card width (and optional container width for virtualized grids),
/// - applies safe-area-aware bottom clearance above the floating mobile dock.
pub fn work_scroll_container(
    scroll_key: &'static str,
    card_w: Signal<f32>,
    container_w: Option<Signal<f32>>,
    content: impl IntoElement,
) -> impl IntoElement {
    work_scroll_container_with_header(scroll_key, None, card_w, container_w, content)
}

/// Same as [`work_scroll_container`], with an optional scrollable `header` (e.g. Bookshelf's
/// "Continue Reading" banner) whose measured height is fed into `set_grid_viewport_metrics`
/// as `header_offset` so shared-element `X` visibility checks align with the real grid origin.
pub fn work_scroll_container_with_header(
    scroll_key: &'static str,
    header: Option<AnyElement>,
    card_w: Signal<f32>,
    container_w: Option<Signal<f32>>,
    content: impl IntoElement,
) -> impl IntoElement {
    let scroll_ref = element_ref();
    let scroll_ref_top = scroll_ref.clone();
    let restored = stored(false);
    let last_top_tick = stored(0u64);
    let m = metrics();

    effect(move || {
        let tick = store::scroll_top_tick(scroll_key);
        if tick > 0 && tick != last_top_tick.get() {
            last_top_tick.replace(tick);
            scroll_ref_top.scroll_to(point(px(0.0), px(0.0)), !is_reduced_motion());
        }
    });

    // `(viewport_h, inner_w, card_w)`
    let last_metrics = stored((0.0_f32, 0.0_f32, 168.0_f32));
    let header_h = stored(0.0_f32);

    effect(move || {
        let _mode = store::work_view_mode();
        let (vh, iw, cw) = last_metrics.get();
        publish_work_viewport_metrics(
            scroll_key,
            store::scroll_offset(scroll_key),
            vh,
            iw,
            cw,
            header_h.get(),
            124.0,
        );
    });

    let mut scroll_body = view()
        .w_full()
        .gap_3()
        .pb(move || px(bottom_scroll_clearance()));
    if let Some(hdr) = header {
        scroll_body = scroll_body.child(hdr);
    }
    scroll_body = scroll_body.child(
        view()
            .w_full()
            .on_layout(move |b: &Bounds<Points>| {
                let top = b.origin.y.0.max(0.0);
                if (header_h.get() - top).abs() > 0.5 {
                    header_h.replace(top);
                    let (vh, iw, cw) = last_metrics.get();
                    publish_work_viewport_metrics(
                        scroll_key,
                        store::scroll_offset(scroll_key),
                        vh,
                        iw,
                        cw,
                        top,
                        124.0,
                    );
                }
            })
            .child(content),
    );

    scroll()
        .element_ref(&scroll_ref)
        .flex_1()
        .w_full()
        .on_scroll(move |e: &ScrollEvent| {
            let y = e.offset.y.0;
            store::set_scroll_offset(scroll_key, y);
            let (vh, iw, cw) = last_metrics.get();
            publish_work_viewport_metrics(scroll_key, y, vh, iw, cw, header_h.get(), 124.0);
        })
        .on_layout(move |b: &Bounds<Points>| {
            let (pad_l, pad_r) = page_horizontal_padding();
            let inner_w = (b.size.width.0 - pad_l - pad_r).max(0.0);
            if inner_w > 100.0 {
                if let Some(cw_sig) = container_w
                    && (cw_sig.get_untracked() - inner_w).abs() > 4.0
                {
                    cw_sig.set(inner_w);
                }
                let next = m.compute_card_width(inner_w);
                if (card_w.get_untracked() - next).abs() > 1.5 {
                    card_w.set(next);
                }
                last_metrics.replace((b.size.height.0, inner_w, next));
                publish_work_viewport_metrics(
                    scroll_key,
                    store::scroll_offset(scroll_key),
                    b.size.height.0,
                    inner_w,
                    next,
                    header_h.get(),
                    124.0,
                );
            }
            if !restored.get() {
                restored.replace(true);
                let y = store::scroll_offset(scroll_key);
                if y > 0.5 {
                    scroll_ref.scroll_to(point(px(0.0), px(y)), false);
                }
            }
        })
        .child(scroll_body)
}

/// Shared paginated works scroll + grid/list container used by Category, Rank, and Search.
///
/// - **Desktop**: displays a classic "Load More" button when more pages exist.
/// - **Mobile**: removes manual button tapping in favor of a rubber-band pull-up
///   overscroll gesture at the bottom of the list (keep pulling upward past resistance
///   to trigger `on_load_more`, or flick upward firmly while at the bottom).
#[allow(clippy::too_many_arguments)]
pub fn paged_work_scroll_container(
    scroll_key: &'static str,
    paged: impl Fn() -> PagedWorks + Copy + 'static,
    loading: impl Fn() -> bool + Copy + 'static,
    error: impl Fn() -> Option<String> + Copy + 'static,
    on_retry: impl Fn() + Copy + 'static,
    empty_hint_key: Option<&'static str>,
    ranked: bool,
    card_w: Signal<f32>,
    on_load_more: impl Fn() + Copy + 'static,
) -> impl IntoElement {
    paged_work_scroll_container_with_header(
        scroll_key,
        None,
        paged,
        loading,
        error,
        on_retry,
        empty_hint_key,
        ranked,
        card_w,
        on_load_more,
    )
}

/// Paginated works scroll container with an optional scrollable `header` placed
/// directly above the grid/list (e.g. Category filter bars scrolling naturally with content).
#[allow(clippy::too_many_arguments)]
pub fn paged_work_scroll_container_with_header(
    scroll_key: &'static str,
    header: Option<AnyElement>,
    paged: impl Fn() -> PagedWorks + Copy + 'static,
    loading: impl Fn() -> bool + Copy + 'static,
    error: impl Fn() -> Option<String> + Copy + 'static,
    on_retry: impl Fn() + Copy + 'static,
    empty_hint_key: Option<&'static str>,
    ranked: bool,
    card_w: Signal<f32>,
    on_load_more: impl Fn() + Copy + 'static,
) -> impl IntoElement {
    let scroll_ref = element_ref();
    let scroll_ref_top = scroll_ref.clone();
    let restored = stored(false);
    let last_top_tick = stored(0u64);
    let m = metrics();
    let is_mobile = m.is_mobile;

    effect(move || {
        let tick = store::scroll_top_tick(scroll_key);
        if tick > 0 && tick != last_top_tick.get() {
            last_top_tick.replace(tick);
            scroll_ref_top.scroll_to(point(px(0.0), px(0.0)), !is_reduced_motion());
        }
    });

    let raw_pull_y = animated_value(0.0);
    let damped_pull_y = raw_pull_y.interpolate(
        &[-300.0, -160.0, -80.0, 0.0, 40.0],
        &[-76.0, -56.0, -34.0, 0.0, 0.0],
    );
    let pull_reduced = raw_pull_y.clone();
    effect(move || {
        if is_reduced_motion() {
            pull_reduced.set(0.0);
        }
    });

    let has_more_tracked = move || {
        let p = paged();
        !p.items.is_empty() && p.items.len() < p.total
    };
    let has_more_untracked = move || {
        let p = untracked(paged);
        !p.items.is_empty() && p.items.len() < p.total
    };

    let py_end = raw_pull_y.clone();

    let inner_content = dynamic(move || {
        let data = paged();
        let is_loading = loading();
        let is_list = store::work_view_mode() == WorkViewMode::List;
        let (pad_l, pad_r) = page_horizontal_padding();

        if is_loading && data.items.is_empty() {
            let count = if is_mobile { 6 } else { 12 };
            return view()
                .w_full()
                .pl(px(pad_l))
                .pr(px(pad_r))
                .child(work_grid_skeleton(is_list, card_w.get(), count))
                .into_element();
        }
        if data.items.is_empty() {
            if let Some(err_msg) = error() {
                return view()
                    .test_id("paged-error-state")
                    .w_full()
                    .py_12()
                    .px_6()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .child(
                        text(err_msg)
                            .text_sm()
                            .text_color(move || theme().destructive),
                    )
                    .child(action(
                        ButtonKind::Primary,
                        move || SharedString::from(t("Retry")),
                        on_retry,
                    ))
                    .into_element();
            }
            return if let Some(hint_key) = empty_hint_key {
                view()
                    .py_12()
                    .child(empty_state(
                        move || SharedString::from(t("NoResults")),
                        move || SharedString::from(t(hint_key)),
                    ))
                    .into_element()
            } else {
                view()
                    .py_12()
                    .items_center()
                    .child(
                        text(move || t("NoResults"))
                            .text_sm()
                            .text_color(move || theme().muted_foreground),
                    )
                    .into_element()
            };
        }

        let has_more = data.items.len() < data.total;
        let mut grid = if is_list {
            view().w_full().pl(px(pad_l)).pr(px(pad_r)).gap_2p5()
        } else {
            view()
                .w_full()
                .pl(px(pad_l))
                .pr(px(pad_r))
                .flex_row()
                .flex_wrap()
                .gap(px(grid_gap()))
        };
        let mut counts: std::collections::HashMap<(crate::db::models::ContentType, String), usize> =
            std::collections::HashMap::new();
        for item in &data.items {
            *counts
                .entry((item.content_type, item.path_word.clone()))
                .or_insert(0) += 1;
        }
        for (idx, item) in data.items.into_iter().enumerate() {
            let badge = if ranked { Some(idx + 1) } else { None };
            let dup = counts
                .get(&(item.content_type, item.path_word.clone()))
                .copied()
                .unwrap_or(1);
            grid = grid.child(work_item_view_scoped(
                item,
                badge,
                move || card_w.get(),
                Some((scroll_key, idx, dup)),
            ));
        }

        let footer = if is_mobile {
            view()
                .w_full()
                .py_3()
                .items_center()
                .justify_center()
                .gap_1p5()
                .child(when(
                    move || has_more && !loading(),
                    move || {
                        view()
                            .items_center()
                            .gap_1p5()
                            .child(
                                view()
                                    .w(px(32.0))
                                    .h(px(3.0))
                                    .rounded(move || radius_tier(RadiusTier::Full))
                                    .bg(move || border_color(BorderRole::Subtle)),
                            )
                            .child(
                                text(move || t("PullUpToLoadMore"))
                                    .text_xs()
                                    .text_color(move || text_color_role(TextRole::Secondary)),
                            )
                    },
                ))
                .child(when(
                    move || has_more && loading(),
                    || {
                        text(move || t("LoadingMore"))
                            .text_xs()
                            .text_color(move || theme().primary)
                    },
                ))
                .child(when(
                    move || !has_more,
                    || {
                        text(move || t("AllLoaded"))
                            .text_xs()
                            .text_color(move || text_color_role(TextRole::Secondary))
                    },
                ))
                .into_element()
        } else if has_more {
            view()
                .w_full()
                .items_center()
                .child(action(
                    ButtonKind::Secondary,
                    move || SharedString::from(t("LoadMore")),
                    on_load_more,
                ))
                .into_element()
        } else {
            view()
                .w_full()
                .py_2()
                .items_center()
                .child(
                    text(move || t("AllLoaded"))
                        .text_xs()
                        .text_color(move || text_color_role(TextRole::Secondary)),
                )
                .into_element()
        };

        view()
            .w_full()
            .gap_4()
            .child(grid)
            .child(footer)
            .into_element()
    });

    // `(viewport_h, inner_w, card_w)`
    let last_paged_metrics = stored((0.0_f32, 0.0_f32, 168.0_f32));
    let paged_header_h = stored(0.0_f32);

    effect(move || {
        let _mode = store::work_view_mode();
        let (vh, iw, cw) = last_paged_metrics.get();
        publish_work_viewport_metrics(
            scroll_key,
            store::scroll_offset(scroll_key),
            vh,
            iw,
            cw,
            paged_header_h.get(),
            140.0,
        );
    });

    let mut scroll_body = view()
        .w_full()
        .gap_3()
        .pb(move || px(bottom_scroll_clearance()));
    if let Some(hdr) = header {
        scroll_body = scroll_body.child(hdr);
    }
    scroll_body = scroll_body.child(
        view()
            .w_full()
            .on_layout(move |b: &Bounds<Points>| {
                let top = b.origin.y.0.max(0.0);
                if (paged_header_h.get() - top).abs() > 0.5 {
                    paged_header_h.replace(top);
                    let (vh, iw, cw) = last_paged_metrics.get();
                    publish_work_viewport_metrics(
                        scroll_key,
                        store::scroll_offset(scroll_key),
                        vh,
                        iw,
                        cw,
                        top,
                        140.0,
                    );
                }
            })
            .child(inner_content),
    );

    let scroll_el = scroll()
        .element_ref(&scroll_ref)
        .flex_1()
        .w_full()
        .on_scroll(move |e: &ScrollEvent| {
            let y = e.offset.y.0;
            store::set_scroll_offset(scroll_key, y);
            let (vh, iw, cw) = last_paged_metrics.get();
            publish_work_viewport_metrics(scroll_key, y, vh, iw, cw, paged_header_h.get(), 140.0);
        })
        .on_layout(move |b: &Bounds<Points>| {
            let (pad_l, pad_r) = page_horizontal_padding();
            let inner_w = (b.size.width.0 - pad_l - pad_r).max(0.0);
            if inner_w > 100.0 {
                let next = m.compute_card_width(inner_w);
                if (card_w.get_untracked() - next).abs() > 1.5 {
                    card_w.set(next);
                }
                last_paged_metrics.replace((b.size.height.0, inner_w, next));
                publish_work_viewport_metrics(
                    scroll_key,
                    store::scroll_offset(scroll_key),
                    b.size.height.0,
                    inner_w,
                    next,
                    paged_header_h.get(),
                    140.0,
                );
            }
            if !restored.get() {
                restored.replace(true);
                let y = store::scroll_offset(scroll_key);
                if y > 0.5 {
                    scroll_ref.scroll_to(point(px(0.0), px(y)), false);
                }
            }
        })
        .child(scroll_body);

    if !is_mobile {
        return scroll_el.into_element();
    }

    let inner_wrap = view()
        .flex_1()
        .w_full()
        .h_full()
        .bind_translate_y(&damped_pull_y)
        .child(scroll_el);

    view()
        .flex_1()
        .w_full()
        .min_h(px(0.0))
        .overflow_hidden()
        .pan_enabled(move || has_more_tracked() && !loading())
        .pan_activation(PanActivation::vertical(px(8.0), px(22.0)).direction(PanDirection::Up))
        .pan_values(None, Some(&raw_pull_y))
        .on_pan_end(move |e: &PanEvent| {
            if is_reduced_motion() {
                py_end.set(0.0);
            } else {
                py_end.spring(0.0, bento::motion::drag_release_spring());
            }
            if !e.cancelled
                && (e.translation.y.0 <= -64.0 || e.velocity_y <= -320.0)
                && has_more_untracked()
                && !untracked(loading)
            {
                on_load_more();
            }
        })
        .child(inner_wrap)
        .into_element()
}
