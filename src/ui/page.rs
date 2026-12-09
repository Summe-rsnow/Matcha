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
    action, empty_state, grid_gap, icons, t, work_grid_skeleton, work_item_view, ButtonKind,
};

/// Current platform layout metrics (delegated to `bento::shell::LayoutMetrics`).
pub fn metrics() -> LayoutMetrics {
    LayoutMetrics::current()
}

/// Current effective safe-area insets (notches, gesture bars, physical R-corners).
pub fn safe_insets() -> SafeInsets {
    effective_safe_insets()
}

/// Bottom padding required for scrollable pages so trailing cards/controls
/// always clear the floating bottom capsule dock on mobile.
pub fn bottom_scroll_clearance() -> f32 {
    if is_mobile_platform() {
        safe_insets().floating_dock_scroll_clearance()
    } else {
        24.0
    }
}

/// Horizontal page padding that respects both platform density and landscape
/// display cutouts (`safe_area.left / right`).
pub fn page_horizontal_padding() -> (f32, f32) {
    let base = metrics().page_padding;
    safe_insets().horizontal_safe_margin(base)
}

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

/// Shared loading / error-with-retry / ready body wrapper.
pub fn async_state_shell<FReady, EReady>(
    is_loading_empty: impl Fn() -> bool + Copy + 'static,
    error_when_empty: impl Fn() -> Option<String> + Copy + 'static,
    on_retry: impl Fn() + Copy + 'static,
    ready: FReady,
) -> impl IntoElement
where
    FReady: Fn() -> EReady + 'static,
    EReady: IntoElement + 'static,
{
    let ready = std::rc::Rc::new(ready);
    when(is_loading_empty, || {
        view()
            .flex_1()
            .items_center()
            .justify_center()
            .child(
                text(move || t("Loading"))
                    .text_sm()
                    .text_color(move || theme().muted_foreground),
            )
    })
    .otherwise(move || {
        let ready_inner = std::rc::Rc::clone(&ready);
        when(
            move || error_when_empty().is_some(),
            move || {
                view()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .px_6()
                    .child(
                        text(move || error_when_empty().unwrap_or_default())
                            .text_sm()
                            .text_color(move || theme().destructive),
                    )
                    .child(action(
                        ButtonKind::Primary,
                        move || SharedString::from(t("Retry")),
                        on_retry,
                    ))
            },
        )
        .otherwise(move || (ready_inner)().into_element())
    })
}

/// Unified vertical scroll container for work grids/lists that automatically:
/// - remembers and restores scroll position under `scroll_key`
/// - drives mobile floating dock auto-hide/reveal on scroll
/// - updates `card_w` (and optional `container_w`) from live layout width
/// - applies safe-area-aware bottom clearance above the floating mobile dock.
pub fn work_scroll_container(
    scroll_key: &'static str,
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
            scroll_ref_top.scroll_to(point(px(0.0), px(0.0)), !reduce_motion());
        }
    });

    scroll()
        .element_ref(&scroll_ref)
        .flex_1()
        .w_full()
        .on_scroll(move |e: &ScrollEvent| store::set_scroll_offset(scroll_key, e.offset.y.0))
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
            }
            if !restored.get() {
                restored.replace(true);
                let y = store::scroll_offset(scroll_key);
                if y > 0.5 {
                    scroll_ref.scroll_to(point(px(0.0), px(y)), false);
                }
            }
        })
        .child(
            view()
                .w_full()
                .pb(move || px(bottom_scroll_clearance()))
                .child(content),
        )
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
            scroll_ref_top.scroll_to(point(px(0.0), px(0.0)), !reduce_motion());
        }
    });

    let raw_pull_y = animated_value(0.0);
    let damped_pull_y = raw_pull_y.interpolate(
        &[-300.0, -160.0, -80.0, 0.0, 40.0],
        &[-76.0, -56.0, -34.0, 0.0, 0.0],
    );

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
        for (idx, item) in data.items.into_iter().enumerate() {
            let badge = if ranked { Some(idx + 1) } else { None };
            grid = grid.child(work_item_view(item, badge, move || card_w.get()));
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
                                    .rounded_full()
                                    .bg(move || theme().border),
                            )
                            .child(
                                text(move || t("PullUpToLoadMore"))
                                    .text_xs()
                                    .text_color(move || theme().muted_foreground),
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
                            .text_color(move || theme().muted_foreground)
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
                        .text_color(move || theme().muted_foreground),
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

    let mut scroll_body = view()
        .w_full()
        .gap_3()
        .pb(move || px(bottom_scroll_clearance()));
    if let Some(hdr) = header {
        scroll_body = scroll_body.child(hdr);
    }
    scroll_body = scroll_body.child(inner_content);

    let scroll_el = scroll()
        .element_ref(&scroll_ref)
        .flex_1()
        .w_full()
        .on_scroll(move |e: &ScrollEvent| {
            store::set_scroll_offset(scroll_key, e.offset.y.0);
        })
        .on_layout(move |b: &Bounds<Points>| {
            let (pad_l, pad_r) = page_horizontal_padding();
            let inner_w = (b.size.width.0 - pad_l - pad_r).max(0.0);
            if inner_w > 100.0 {
                let next = m.compute_card_width(inner_w);
                if (card_w.get_untracked() - next).abs() > 1.5 {
                    card_w.set(next);
                }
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

    let inner_wrap = view().flex_1().w_full().h_full().child(scroll_el);
    let inner_wrap = if reduce_motion() {
        inner_wrap
    } else {
        inner_wrap.bind_translate_y(&damped_pull_y)
    };

    view()
        .flex_1()
        .w_full()
        .min_h(px(0.0))
        .overflow_hidden()
        .pan_enabled(move || has_more_tracked() && !loading())
        .pan_activation(PanActivation::vertical(px(8.0), px(22.0)).direction(PanDirection::Up))
        .pan_values(None, Some(&raw_pull_y))
        .on_pan_end(move |e: &PanEvent| {
            if reduce_motion() {
                py_end.set(0.0);
            } else {
                py_end.spring(0.0, Spring::new(260.0).damping_ratio(0.88));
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
