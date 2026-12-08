//! Shared page layout primitives, scroll containers, async state shells, and
//! mobile action-sheet helpers to keep all Matcha screens DRY and platform-tuned.

use std::cell::Cell;
use std::rc::Rc;

use bento::shell::{effective_safe_insets, is_mobile_platform, LayoutMetrics, SafeInsets};
use bento::ui::{ActionSheetItem, ActionSheetTone};
use nsh_base::theme;
use nsh_core::prelude::*;
use nsh_core::{PanActivation, PanDirection};

use crate::db::models::{PagedWorks, WorkSummary, WorkViewMode};
use crate::store;

use super::{action, empty_state, grid_gap, icons, t, work_item_view, ButtonKind};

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
        let pw_open = pw.clone();
        let work_toggle = work.clone();
        vec![
            ActionSheetItem::new(t("ContextOpenDetail"), move || {
                store::open_detail(ct, pw_open.clone());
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
    let restored = stored(false);
    let m = metrics();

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
pub fn paged_work_scroll_container(
    scroll_key: &'static str,
    paged: impl Fn() -> PagedWorks + Copy + 'static,
    loading: impl Fn() -> bool + Copy + 'static,
    empty_hint_key: Option<&'static str>,
    ranked: bool,
    card_w: Signal<f32>,
    on_load_more: impl Fn() + Copy + 'static,
) -> impl IntoElement {
    let scroll_ref = element_ref();
    let restored = stored(false);
    let m = metrics();
    let is_mobile = m.is_mobile;

    let at_bottom = Rc::new(Cell::new(false));
    let pull_start_y = Rc::new(Cell::new(None::<f32>));
    let pull_last_y = Rc::new(Cell::new(None::<f32>));
    let pull_damped = Rc::new(Cell::new(0.0_f32));
    let pull_y = animated_value(0.0);
    let pull_progress = signal(0.0_f32);

    const TRIGGER_PULL_DP: f32 = 40.0;

    let has_more_untracked = move || {
        let p = untracked(paged);
        !p.items.is_empty() && p.items.len() < p.total
    };

    let at_bot_scroll = Rc::clone(&at_bottom);
    let at_bot_claim = Rc::clone(&at_bottom);
    let sy_g = Rc::clone(&pull_start_y);
    let ly_g = Rc::clone(&pull_last_y);
    let pd_g = Rc::clone(&pull_damped);
    let sy_m = Rc::clone(&pull_start_y);
    let ly_m = Rc::clone(&pull_last_y);
    let pd_m = Rc::clone(&pull_damped);
    let sy_r = Rc::clone(&pull_start_y);
    let ly_r = Rc::clone(&pull_last_y);
    let pd_r = Rc::clone(&pull_damped);
    let sy_t = Rc::clone(&pull_start_y);
    let ly_t = Rc::clone(&pull_last_y);
    let pd_t = Rc::clone(&pull_damped);

    let py_m = pull_y.clone();
    let py_r = pull_y.clone();
    let py_t = pull_y.clone();

    let inner_content = dynamic(move || {
        let data = paged();
        let is_loading = loading();
        if is_loading && data.items.is_empty() {
            return view()
                .py_12()
                .items_center()
                .child(
                    text(move || t("Loading"))
                        .text_sm()
                        .text_color(move || theme().muted_foreground),
                )
                .into_element();
        }
        if data.items.is_empty() {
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
        let is_list = store::work_view_mode() == WorkViewMode::List;
        let (pad_l, pad_r) = page_horizontal_padding();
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
                        let ready = move || pull_progress.get() >= 1.0;
                        view()
                            .items_center()
                            .gap_1p5()
                            .child(
                                view()
                                    .w(move || px(24.0 + pull_progress.get() * 48.0))
                                    .h(px(3.0))
                                    .rounded_full()
                                    .bg(move || {
                                        if ready() {
                                            theme().primary
                                        } else {
                                            theme().border
                                        }
                                    }),
                            )
                            .child(
                                text(move || {
                                    if ready() {
                                        t("ReleaseToLoadMore")
                                    } else {
                                        t("PullUpToLoadMore")
                                    }
                                })
                                .text_xs()
                                .style_with(move |s| {
                                    if ready() {
                                        s.font_weight(FontWeight::SEMIBOLD)
                                            .text_color(move || theme().primary)
                                    } else {
                                        s.text_color(move || theme().muted_foreground)
                                    }
                                }),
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

    let scroll_el = scroll()
        .element_ref(&scroll_ref)
        .flex_1()
        .w_full()
        .on_scroll(move |e: &ScrollEvent| {
            store::set_scroll_offset(scroll_key, e.offset.y.0);
            let max_y = (e.content_size.height.0 - e.size.height.0).max(0.0);
            let near_bottom = max_y <= 8.0 || e.offset.y.0 >= max_y - 28.0;
            at_bot_scroll.set(near_bottom);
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
        .child(
            view()
                .w_full()
                .pb(move || px(bottom_scroll_clearance()))
                .child(inner_content),
        );

    if !is_mobile {
        return scroll_el.into_element();
    }

    view()
        .flex_1()
        .w_full()
        .min_h(px(0.0))
        .overflow_hidden()
        .claim_touches(
            TouchClaim::on_pan(
                PanActivation::vertical(px(8.0), px(22.0)).direction(PanDirection::Up),
            )
            .capture()
            .ask(move |req: &ClaimRequest| {
                if at_bot_claim.get() && has_more_untracked() && !untracked(loading) {
                    req.claim();
                }
            }),
        )
        .keep_touches(true)
        .on_responder_grant(move |e: &ResponderEvent| {
            sy_g.set(Some(e.page.y.0));
            ly_g.set(Some(e.page.y.0));
            pd_g.set(0.0);
        })
        .on_responder_move(move |e: &ResponderEvent| {
            ly_m.set(Some(e.page.y.0));
            let fallback_dy = sy_m.get().map(|s| e.page.y.0 - s).unwrap_or(0.0);
            let dy = if e.gesture.delta.y.0.abs() > fallback_dy.abs() {
                e.gesture.delta.y.0
            } else {
                fallback_dy
            };
            let raw_up = (-dy).max(0.0);
            // Rubber-band resistance curve: soft start, firmer resistance past threshold
            let damped = ((raw_up * 0.48) / (1.0 + raw_up / 260.0)).min(76.0);
            pd_m.set(damped);
            pull_progress.set((damped / TRIGGER_PULL_DP).clamp(0.0, 1.0));
            if !reduce_motion() {
                py_m.set(-damped);
            }
        })
        .on_responder_release(move |e: &ResponderEvent| {
            let _ = (sy_r.take(), ly_r.take());
            let damped = pd_r.replace(0.0);
            let vy = e.gesture.vy;
            pull_progress.set(0.0);
            if reduce_motion() {
                py_r.set(0.0);
            } else {
                py_r.spring(0.0, Spring::new(260.0).damping_ratio(0.88));
            }
            if (damped >= TRIGGER_PULL_DP || vy <= -280.0)
                && has_more_untracked()
                && !untracked(loading)
            {
                on_load_more();
            }
        })
        .on_responder_terminate(move |_: &ResponderEvent| {
            sy_t.set(None);
            ly_t.set(None);
            pd_t.set(0.0);
            pull_progress.set(0.0);
            if reduce_motion() {
                py_t.set(0.0);
            } else {
                py_t.spring(0.0, Spring::new(260.0).damping_ratio(0.88));
            }
        })
        .child(
            view()
                .flex_1()
                .w_full()
                .h_full()
                .bind_translate_y(&pull_y)
                .child(scroll_el),
        )
        .into_element()
}
