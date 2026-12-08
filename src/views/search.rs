//! Online Search results screen.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::db::models::WorkViewMode;
use crate::store;
use crate::ui::{
    action, compute_card_width, empty_state, t, view_mode_toggle_button, work_item_view,
    ButtonKind,
};

pub fn search_screen() -> impl IntoElement {
    let card_w = signal(168.0_f32);
    let scroll_ref = element_ref();
    let restored = stored(false);

    let is_mobile = bento::shell::is_mobile_platform();
    let pad = if is_mobile { 12.0_f32 } else { 20.0_f32 };

    view()
        .flex_1()
        .h_full()
        .pt(px(pad))
        .gap_3()
        .child(
            view()
                .px(px(pad))
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    text(move || {
                        let q = store::search_query();
                        if q.trim().is_empty() {
                            t("SearchTitle").to_owned()
                        } else {
                            format!("{} · \"{}\"", t("SearchTitle"), q.trim())
                        }
                    })
                    .flex_1()
                    .min_w(px(0.0))
                    .number_of_lines(1)
                    .role(AccessibilityRole::Header)
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().foreground),
                )
                .child(view_mode_toggle_button()),
        )
        .child(
            scroll()
                .element_ref(&scroll_ref)
                .flex_1()
                .on_scroll(|e: &ScrollEvent| store::set_scroll_offset("search", e.offset.y.0))
                .on_layout(move |b: &Bounds<Points>| {
                    let inner_w = (b.size.width.0 - pad * 2.0).max(0.0);
                    let next = compute_card_width(inner_w);
                    if (card_w.get_untracked() - next).abs() > 1.5 {
                        card_w.set(next);
                    }
                    if !restored.get() {
                        restored.replace(true);
                        let y = store::scroll_offset("search");
                        if y > 0.5 {
                            scroll_ref.scroll_to(point(px(0.0), px(y)), false);
                        }
                    }
                })
                .child(dynamic(move || {
                    let paged = store::search_works();
                    let loading = store::search_loading();
                    if loading && paged.items.is_empty() {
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
                    if paged.items.is_empty() {
                        return view()
                            .py_12()
                            .child(empty_state(
                                move || SharedString::from(t("NoResults")),
                                move || SharedString::from(t("SearchEmpty")),
                            ))
                            .into_element();
                    }
                    let has_more = paged.items.len() < paged.total;
                    let is_list = store::work_view_mode() == WorkViewMode::List;
                    let mut grid = if is_list {
                        view().w_full().px(px(pad)).gap_2p5()
                    } else {
                        view().w_full().px(px(pad)).flex_row().flex_wrap().gap(px(crate::ui::grid_gap()))
                    };
                    for item in paged.items {
                        grid = grid.child(work_item_view(item, None, move || card_w.get()));
                    }
                    view()
                        .w_full()
                        .gap_4()
                        .pb_6()
                        .child(grid)
                        .child(when(move || has_more, move || {
                            view().w_full().items_center().child(action(
                                ButtonKind::Secondary,
                                move || SharedString::from(t("LoadMore")),
                                move || store::run_search(untracked(store::search_query), true),
                            ))
                        }))
                        .into_element()
                })),
        )
}
