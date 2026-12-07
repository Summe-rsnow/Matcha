//! Online Search results screen.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::store;
use crate::ui::{action, compute_card_width, empty_state, t, work_card_sized, ButtonKind};

pub fn search_screen() -> impl IntoElement {
    let card_w = signal(168.0_f32);
    let scroll_ref = element_ref();
    let restored = stored(false);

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
        .child(
            scroll()
                .element_ref(&scroll_ref)
                .flex_1()
                .on_scroll(|e: &ScrollEvent| store::set_scroll_offset("search", e.offset.y.0))
                .on_layout(move |b: &Bounds<Points>| {
                    let next = compute_card_width(b.size.width.0);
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
                    let mut grid = view().w_full().flex_row().flex_wrap().gap_3();
                    for item in paged.items {
                        grid = grid.child(work_card_sized(item, None, move || card_w.get()));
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
                })),
        )
}
