//! Rankings screen with Day/Week/Month/Total and Male/Female filters.

use nsh_core::prelude::*;

use crate::db::models::{AudienceType, ContentType, RankDateType};
use crate::store;
use crate::ui::{
    TextRole, metrics, paged_work_scroll_container, screen_toolbar, segmented_text_group,
    segmented_text_item, t, text_color_role,
};

pub fn rank_screen() -> impl IntoElement {
    let m = metrics();
    let card_w = signal(if m.is_mobile { 112.0_f32 } else { 168.0_f32 });

    let mut controls = view().flex_row().flex_wrap().items_center().gap_2();
    if m.is_mobile {
        controls = controls.w_full().justify_between();
    }
    let controls = controls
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
        ));

    let header = if m.is_mobile {
        view()
            .w_full()
            .pl(move || px(crate::ui::page_horizontal_padding().0))
            .pr(move || px(crate::ui::page_horizontal_padding().1))
            .child(controls)
            .into_element()
    } else {
        screen_toolbar(
            text(move || t("NavRank"))
                .role(AccessibilityRole::Header)
                .text_lg()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || text_color_role(TextRole::Primary)),
            controls,
            true,
        )
        .into_element()
    };

    view()
        .flex_1()
        .h_full()
        .pt(px(if m.is_mobile { 10.0 } else { m.page_padding }))
        .gap_3()
        .child(header)
        .child(paged_work_scroll_container(
            "rank",
            store::rank_works,
            store::rank_loading,
            store::rank_error,
            || store::load_ranks(false),
            None,
            true,
            card_w,
            || store::load_ranks(true),
        ))
}
