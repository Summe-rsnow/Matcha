//! Online Search results screen.

use bento::shell::horizontal_fading_scroll;
use bento::ui::{focus_ring, icon_action_with_tip};
use nsh_core::prelude::*;

use crate::store;
use crate::ui::{
    BorderRole, ButtonKind, RadiusTier, SurfaceRole, TextRole, action_sm, border_color, icons,
    metrics, paged_work_scroll_container, radius_tier, screen_toolbar, surface_color, t,
    text_color_role, tf,
};

pub fn search_screen() -> impl IntoElement {
    let m = metrics();
    let card_w = signal(if m.is_mobile { 112.0_f32 } else { 168.0_f32 });

    let mut page = view()
        .flex_1()
        .h_full()
        .pt(px(if m.is_mobile { 10.0 } else { m.page_padding }))
        .gap_3();

    if m.is_mobile {
        page = page.child(when(
            || !store::search_query().trim().is_empty(),
            move || {
                view()
                    .w_full()
                    .pl(move || px(crate::ui::page_horizontal_padding().0))
                    .pr(move || px(crate::ui::page_horizontal_padding().1))
                    .child(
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

    let history_bar = when(
        || !store::search_history().is_empty(),
        move || {
            let chips = dynamic(|| {
                let entries = store::search_history();
                let mut row = view().flex_row().items_center().gap_1p5();
                for entry in entries {
                    let q_run = entry.query.clone();
                    let q_rm_tip = entry.query.clone();
                    let q_tip = entry.query.clone();
                    let q_rm = entry.query.clone();
                    let q_lbl = entry.query.clone();
                    let q_chip = entry.query;
                    row = row.child(
                        view()
                            .h(px(30.0))
                            .pl_2p5()
                            .pr_1()
                            .rounded(move || radius_tier(RadiusTier::Full))
                            .border_1()
                            .border_color(move || border_color(BorderRole::Subtle))
                            .bg(move || surface_color(SurfaceRole::Inset))
                            .flex_row()
                            .items_center()
                            .gap_1()
                            .child(
                                nsh_base::button()
                                    .on_press(move || {
                                        store::set_search_query(&q_run);
                                        store::submit_search();
                                    })
                                    .focus_visible(focus_ring)
                                    .accessibility_label(Some(SharedString::from(q_lbl.clone())))
                                    .child(
                                        text(q_chip)
                                            .max_w(px(140.0))
                                            .number_of_lines(1)
                                            .text_xs()
                                            .text_color(move || text_color_role(TextRole::Primary)),
                                    ),
                            )
                            .child(icon_action_with_tip(
                                crate::ui::IconKind::Subtle,
                                icons::CLOSE,
                                move || {
                                    SharedString::from(tf(
                                        "SearchHistoryRemoveOne",
                                        &[("query", &q_rm_tip)],
                                    ))
                                },
                                move || {
                                    SharedString::from(tf(
                                        "SearchHistoryRemoveOne",
                                        &[("query", &q_tip)],
                                    ))
                                },
                                || false,
                                move || store::remove_search_history(&q_rm),
                            )),
                    );
                }
                row
            });

            view()
                .test_id("search-history-bar")
                .w_full()
                .pl(move || px(crate::ui::page_horizontal_padding().0))
                .pr(move || px(crate::ui::page_horizontal_padding().1))
                .gap_1p5()
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            text(move || t("SearchHistoryTitle"))
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || text_color_role(TextRole::Secondary)),
                        )
                        .child(action_sm(
                            ButtonKind::Ghost,
                            move || SharedString::from(t("SearchHistoryClear")),
                            || {
                                store::open_confirm_dialog(
                                    t("SearchHistoryClearConfirmTitle"),
                                    t("SearchHistoryClearConfirmDesc"),
                                    t("SearchHistoryClear"),
                                    ButtonKind::Destructive,
                                    true,
                                    store::clear_search_history,
                                );
                            },
                        )),
                )
                .child(horizontal_fading_scroll(12.0).w_full().child(chips))
        },
    );

    page.child(history_bar).child(paged_work_scroll_container(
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
