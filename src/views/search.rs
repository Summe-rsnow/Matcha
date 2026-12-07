//! Online Search results screen.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::store;
use crate::ui::{action, empty_state, t, work_card, ButtonKind};

pub fn search_screen() -> impl IntoElement {
    view()
        .flex_1()
        .h_full()
        .p_5()
        .gap_3()
        .child(
            text(move || {
                let q = store::search_query();
                if q.trim().is_empty() {
                    t("SearchTitle").to_owned()
                } else {
                    format!("{} · \"{}\"", t("SearchTitle"), q.trim())
                }
            })
            .role(AccessibilityRole::Header)
            .text_lg()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(move || theme().foreground),
        )
        .child(scroll().flex_1().child(dynamic(|| {
            let paged = store::search_works();
            let loading = store::search_loading();
            if loading && paged.items.is_empty() {
                return view()
                    .py_12()
                    .items_center()
                    .child(text(move || t("Loading")).text_sm().text_color(move || theme().muted_foreground))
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
            let mut grid = view().w_full().flex_row().flex_wrap().gap_3();
            for item in paged.items {
                grid = grid.child(work_card(item, None));
            }
            let q = store::search_query();
            view()
                .w_full()
                .gap_4()
                .pb_6()
                .child(grid)
                .child(when(move || has_more, move || {
                    let q2 = q.clone();
                    view().w_full().items_center().child(action(
                        ButtonKind::Secondary,
                        move || SharedString::from(t("LoadMore")),
                        move || store::run_search(q2.clone(), true),
                    ))
                }))
                .into_element()
        })))
}
