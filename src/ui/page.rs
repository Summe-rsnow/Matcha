//! Shared page layout primitives, scroll containers, async state shells, and
//! mobile action-sheet helpers to keep all Matcha screens DRY and platform-tuned.

use std::collections::HashMap;

use bento::responsive::{CardGridSpec, grid_columns_and_width_for};
use bento::shell::{LayoutMetrics, SafeInsets, effective_safe_insets, is_mobile_platform};
use bento::ui::{ActionSheetItem, ActionSheetTone};
use nsh_base::theme;
use nsh_core::prelude::*;
use nsh_core::{PanActivation, PanDirection};

use crate::db::models::{PagedWorks, WorkSummary, WorkViewMode};
use crate::store;

use super::{
    BorderRole, ButtonKind, RadiusTier, TextRole, action, border_color, empty_state, grid_gap,
    icons, is_reduced_motion, radius_tier, t, text_color_role, work_grid_skeleton,
    work_item_view_scoped,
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
        let title_rm = work.title.clone();
        let pw_rm = pw.clone();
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
                    if in_shelf {
                        let title_s = title_rm.clone();
                        let pw_s = pw_rm.clone();
                        store::open_confirm_dialog(
                            t("BookshelfRemoveConfirmTitle"),
                            super::tf("BookshelfRemoveConfirmDesc", &[("title", &title_s)]),
                            t("BookshelfRemove"),
                            ButtonKind::Destructive,
                            true,
                            move || store::remove_from_bookshelf(ct, pw_s.clone()),
                        );
                    } else {
                        store::toggle_bookshelf_for_summary(work_toggle.clone());
                    }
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
    let mut row = view()
        .w_full()
        .pl(move || px(page_horizontal_padding().0))
        .pr(move || px(page_horizontal_padding().1))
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
///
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
    let scroll_ref_top = scroll_ref;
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

    effect(move || {
        let sz = store::card_size();
        let (vh, iw, _) = last_metrics.get();
        if iw > 100.0 {
            let next = grid_columns_and_width_for(iw, CardGridSpec::media_sized(m.is_mobile, sz)).1;
            if (card_w.get_untracked() - next).abs() > 1.5 {
                card_w.set(next);
            }
            publish_work_viewport_metrics(
                scroll_key,
                untracked(|| store::scroll_offset(scroll_key)),
                vh,
                iw,
                next,
                header_h.get(),
                124.0,
            );
        }
    });

    scroll()
        .element_ref(&scroll_ref)
        .flex_1()
        .w_full()
        .keyboard_dismiss_mode(KeyboardDismissMode::Interactive)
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
                let next = grid_columns_and_width_for(
                    inner_w,
                    CardGridSpec::media_sized(m.is_mobile, untracked(store::card_size)),
                )
                .1;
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

fn paged_item_keys(items: &[WorkSummary]) -> Vec<String> {
    let mut seen: HashMap<(crate::db::models::ContentType, &str), usize> =
        HashMap::with_capacity(items.len());
    items
        .iter()
        .map(|item| {
            let entry = seen
                .entry((item.content_type, item.path_word.as_str()))
                .or_insert(0);
            *entry += 1;
            if *entry == 1 {
                format!("{}:{}", item.content_type.key_prefix(), item.path_word)
            } else {
                format!(
                    "{}:{}#{}",
                    item.content_type.key_prefix(),
                    item.path_word,
                    *entry
                )
            }
        })
        .collect()
}

/// Paginated works scroll container with an optional scrollable `header` placed
/// directly above a virtualized grid/list (`list()` + `CardGridSpec::media`).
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
    let scroll_ref_top = scroll_ref;
    let restored = stored(false);
    let last_top_tick = stored(0u64);
    let m = metrics();
    let is_mobile = m.is_mobile;
    let spec = CardGridSpec::media_sized(is_mobile, untracked(store::card_size));
    let cols_sig = signal(if is_mobile {
        spec.compact_min_cols
    } else {
        spec.min_cols.max(4)
    });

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
    let pull_reduced = raw_pull_y;
    effect(move || {
        if is_reduced_motion() {
            pull_reduced.set(0.0);
        }
    });

    let paged_memo = computed(paged);
    let has_more_tracked =
        move || paged_memo.with(|p| !p.items.is_empty() && p.items.len() < p.total);
    let has_more_untracked =
        move || paged_memo.with_untracked(|p| !p.items.is_empty() && p.items.len() < p.total);
    let empty_state_kind = computed(move || {
        if paged_memo.with(|p| !p.items.is_empty()) {
            3u8
        } else if loading() {
            0u8
        } else if error().is_some() {
            1u8
        } else {
            2u8
        }
    });

    let py_end = raw_pull_y;

    let inner_content = dynamic(move || {
        let kind = empty_state_kind.get();
        let is_list = store::work_view_mode() == WorkViewMode::List;
        let cols = if is_list { 1 } else { cols_sig.get().max(1) };

        match kind {
            0 => {
                let count = if is_mobile { 6 } else { 12 };
                return view()
                    .w_full()
                    .pl(move || px(page_horizontal_padding().0))
                    .pr(move || px(page_horizontal_padding().1))
                    .child(work_grid_skeleton(is_list, card_w.get(), count))
                    .into_element();
            }
            1 => {
                let err_msg = error().unwrap_or_default();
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
            2 => {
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
            _ => {}
        }

        let gap = spec.gap;
        let dup_counts = computed(move || {
            paged_memo.with(|p| {
                let mut map: HashMap<(crate::db::models::ContentType, String), usize> =
                    HashMap::with_capacity(p.items.len());
                for x in &p.items {
                    *map.entry((x.content_type, x.path_word.clone()))
                        .or_insert(0) += 1;
                }
                map
            })
        });
        let mut virtual_list = list(
            move || paged_memo.with(|p| p.items.len()),
            move |at| {
                let cell_data = computed(move || {
                    let item = paged_memo.with(|p| p.items.get(at.index()).cloned())?;
                    let dup = dup_counts.with(|m| {
                        m.get(&(item.content_type, item.path_word.clone()))
                            .copied()
                            .unwrap_or(1)
                    });
                    Some((item, dup))
                });
                dynamic(move || {
                    let Some((item, dup)) = cell_data.get() else {
                        return view().into_element();
                    };
                    let badge = if ranked { Some(at.index() + 1) } else { None };
                    work_item_view_scoped(
                        item,
                        badge,
                        move || card_w.get(),
                        Some((scroll_key, at.index(), dup)),
                    )
                })
            },
        )
        .key(format!("{scroll_key}-paged-{cols}-{is_list}"))
        .keys(move || paged_memo.with(|p| paged_item_keys(&p.items)))
        .viewport(ListViewport::Parent)
        .on_viewable_items_change(move |v: &ViewableItems| {
            store::set_scope_viewable_range(scroll_key, v.viewable);
        });

        virtual_list = if is_list {
            virtual_list
                .row_gap(px(10.0))
                .estimated_item_size(px(140.0))
        } else {
            virtual_list
                .columns(cols as u32)
                .column_gap(px(gap))
                .row_gap(px(gap))
                .estimated_item_size(px(if is_mobile { 208.0 } else { 286.0 }))
        };

        let footer = if is_mobile {
            view()
                .w_full()
                .py_3()
                .items_center()
                .justify_center()
                .gap_1p5()
                .child(when(
                    move || has_more_tracked() && !loading(),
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
                    move || has_more_tracked() && loading(),
                    || {
                        text(move || t("LoadingMore"))
                            .text_xs()
                            .text_color(move || theme().primary)
                    },
                ))
                .child(when(
                    move || !has_more_tracked(),
                    || {
                        text(move || t("AllLoaded"))
                            .text_xs()
                            .text_color(move || text_color_role(TextRole::Secondary))
                    },
                ))
                .into_element()
        } else {
            view()
                .w_full()
                .child(when(has_more_tracked, move || {
                    view().w_full().items_center().child(action(
                        ButtonKind::Secondary,
                        move || SharedString::from(t("LoadMore")),
                        on_load_more,
                    ))
                }))
                .child(when(
                    move || !has_more_tracked(),
                    || {
                        view().w_full().py_2().items_center().child(
                            text(move || t("AllLoaded"))
                                .text_xs()
                                .text_color(move || text_color_role(TextRole::Secondary)),
                        )
                    },
                ))
                .into_element()
        };

        view()
            .w_full()
            .gap_4()
            .child(
                view()
                    .w_full()
                    .pl(move || px(page_horizontal_padding().0))
                    .pr(move || px(page_horizontal_padding().1))
                    .child(virtual_list),
            )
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

    effect(move || {
        let sz = store::card_size();
        let (vh, iw, _) = last_paged_metrics.get();
        if iw > 100.0 {
            let live_spec = CardGridSpec::media_sized(m.is_mobile, sz);
            let (next_cols, next) = grid_columns_and_width_for(iw, live_spec);
            if cols_sig.get_untracked() != next_cols {
                cols_sig.set(next_cols);
            }
            if (card_w.get_untracked() - next).abs() > 1.5 {
                card_w.set(next);
            }
            publish_work_viewport_metrics(
                scroll_key,
                untracked(|| store::scroll_offset(scroll_key)),
                vh,
                iw,
                next,
                paged_header_h.get(),
                140.0,
            );
        }
    });

    let scroll_el = scroll()
        .element_ref(&scroll_ref)
        .flex_1()
        .w_full()
        .keyboard_dismiss_mode(KeyboardDismissMode::Interactive)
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
                let live_spec = CardGridSpec::media_sized(m.is_mobile, untracked(store::card_size));
                let (next_cols, next) = grid_columns_and_width_for(inner_w, live_spec);
                if cols_sig.get_untracked() != next_cols {
                    cols_sig.set(next_cols);
                }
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
