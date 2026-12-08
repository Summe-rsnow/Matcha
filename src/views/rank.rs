//! Rankings screen with Day/Week/Month/Total and Male/Female filters.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::db::models::{AudienceType, ContentType, RankDateType, WorkViewMode};
use crate::store;
use crate::ui::{
    action, compute_card_width, segmented_text_group, segmented_text_item, t,
    view_mode_toggle_button, work_item_view, ButtonKind,
};

pub fn rank_screen() -> impl IntoElement {
    let is_mobile = bento::shell::is_mobile_platform();
    let pad = if is_mobile { 12.0_f32 } else { 20.0_f32 };
    let card_w = signal(if is_mobile { 160.0_f32 } else { 168.0_f32 });
    let scroll_ref = element_ref();
    let restored = stored(false);

    view()
        .flex_1()
        .h_full()
        .pt(px(pad))
        .gap_3()
        .child(
            view()
                .px(px(pad))
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    text(move || t("NavRank"))
                        .role(AccessibilityRole::Header)
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(view_mode_toggle_button())
                        .child(
                            segmented_text_group()
                                .child(segmented_text_item(
                                    || store::rank_date() == RankDateType::Day,
                                    move || SharedString::from(t("RankDay")),
                                    || store::set_rank_date(RankDateType::Day),
                                ))
                                .child(segmented_text_item(
                                    || store::rank_date() == RankDateType::Week,
                                    move || SharedString::from(t("RankWeek")),
                                    || store::set_rank_date(RankDateType::Week),
                                ))
                                .child(segmented_text_item(
                                    || store::rank_date() == RankDateType::Month,
                                    move || SharedString::from(t("RankMonth")),
                                    || store::set_rank_date(RankDateType::Month),
                                ))
                                .child(segmented_text_item(
                                    || store::rank_date() == RankDateType::Total,
                                    move || SharedString::from(t("RankTotal")),
                                    || store::set_rank_date(RankDateType::Total),
                                )),
                        )
                        .child(when(
                            || store::content_type() == ContentType::Manga,
                            || {
                                segmented_text_group()
                                    .child(segmented_text_item(
                                        || store::rank_audience() == AudienceType::Male,
                                        move || SharedString::from(t("AudienceMale")),
                                        || store::set_rank_audience(AudienceType::Male),
                                    ))
                                    .child(segmented_text_item(
                                        || store::rank_audience() == AudienceType::Female,
                                        move || SharedString::from(t("AudienceFemale")),
                                        || store::set_rank_audience(AudienceType::Female),
                                    ))
                            },
                        )),
                ),
        )
        .child(
            scroll()
                .element_ref(&scroll_ref)
                .flex_1()
                .on_scroll(|e: &ScrollEvent| store::set_scroll_offset("rank", e.offset.y.0))
                .on_layout(move |b: &Bounds<Points>| {
                    let inner_w = (b.size.width.0 - pad * 2.0).max(0.0);
                    let next = compute_card_width(inner_w);
                    if (card_w.get_untracked() - next).abs() > 1.5 {
                        card_w.set(next);
                    }
                    if !restored.get() {
                        restored.replace(true);
                        let y = store::scroll_offset("rank");
                        if y > 0.5 {
                            scroll_ref.scroll_to(point(px(0.0), px(y)), false);
                        }
                    }
                })
                .child(dynamic(move || {
                    let paged = store::rank_works();
                    let loading = store::rank_loading();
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
                            .items_center()
                            .child(
                                text(move || t("NoResults"))
                                    .text_sm()
                                    .text_color(move || theme().muted_foreground),
                            )
                            .into_element();
                    }
                    let has_more = paged.items.len() < paged.total;
                    let is_list = store::work_view_mode() == WorkViewMode::List;
                    let mut grid = if is_list {
                        view().w_full().px(px(pad)).gap_2p5()
                    } else {
                        view().w_full().px(px(pad)).flex_row().flex_wrap().gap(px(crate::ui::grid_gap()))
                    };
                    for (idx, item) in paged.items.into_iter().enumerate() {
                        grid = grid.child(work_item_view(
                            item,
                            Some(idx + 1),
                            move || card_w.get(),
                        ));
                    }
                    view()
                        .w_full()
                        .gap_4()
                        .pb_6()
                        .child(grid)
                        .child(when(move || has_more, || {
                            view().w_full().items_center().child(action(
                                ButtonKind::Secondary,
                                move || SharedString::from(t("LoadMore")),
                                || store::load_ranks(true),
                            ))
                        }))
                        .into_element()
                })),
        )
}
