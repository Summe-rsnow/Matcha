//! Online Search results screen.

use nsh_core::prelude::*;

use crate::store;
use crate::ui::{
    metrics, paged_work_scroll_container, screen_toolbar, t, text_color_role, TextRole,
};

pub fn search_screen() -> impl IntoElement {
    let m = metrics();
    let card_w = signal(if m.is_mobile { 112.0_f32 } else { 168.0_f32 });

    let (pad_l, pad_r) = crate::ui::page_horizontal_padding();
    let mut page = view()
        .flex_1()
        .h_full()
        .pt(px(if m.is_mobile { 10.0 } else { m.page_padding }))
        .gap_3();

    if m.is_mobile {
        page = page.child(when(
            || !store::search_query().trim().is_empty(),
            move || {
                view().w_full().pl(px(pad_l)).pr(px(pad_r)).child(
                    text(move || {
                        format!(
                            "\"{}\" · {}",
                            store::search_query().trim(),
                            store::search_works().total
                        )
                    })
                    .number_of_lines(1)
                    .text_xs()
                    .tabular_nums()
                    .text_color(move || text_color_role(TextRole::Secondary)),
                )
            },
        ));
    } else {
        page = page.child(screen_toolbar(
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
            .text_color(move || text_color_role(TextRole::Primary)),
            view(),
            false,
        ));
    }

    page.child(paged_work_scroll_container(
            "search",
            store::search_works,
            store::search_loading,
            store::search_error,
            || store::run_search(untracked(store::search_query), false),
            Some("SearchEmpty"),
            false,
            card_w,
            || store::run_search(untracked(store::search_query), true),
        ))
}
