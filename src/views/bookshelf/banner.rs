//! Dedicated Last-Read resume banner at the top of the Bookshelf screen.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::store;
use crate::ui::{
    BorderRole, ControlRole, MotionToken, RadiusTier, SurfaceRole, TextRole, border_color,
    card_long_press_region, content_type_badge_icon_only_sm, control_color, effective_duration_for,
    format_short_datetime, icons, page_horizontal_padding, radius_tier, remote_cover_image,
    styled_context_menu, styled_menu_item, surface_color, t, text_color_role,
};

use super::sheets::open_last_read_sheet;

pub(super) fn last_read_banner(is_mobile: bool) -> impl IntoElement {
    dynamic(move || {
        let Some(last) = store::history().into_iter().next() else {
            return view().into_element();
        };
        let ct = last.content_type;
        let pw = last.path_word.clone();
        let pw_card = pw.clone();
        let pw_detail = pw.clone();
        let title = last.title.clone();
        let title_card = title.clone();
        let cover = last.cover.clone();
        let cover_card = cover.clone();
        let ch_name = last.chapter_name.clone();
        let read_time = format_short_datetime(&last.updated_at);
        let sheet_item = last.clone();
        let a11y_title = title.clone();

        let card_inner = card_long_press_region(
            move || a11y_title.clone(),
            move || {
                store::quick_continue_reading(
                    ct,
                    pw_card.clone(),
                    title_card.clone(),
                    cover_card.clone(),
                )
            },
            move || open_last_read_sheet(sheet_item.clone()),
            is_mobile,
        )
        .test_id("bookshelf-last-read")
        .w_full()
        .flex_row()
        .items_center()
        .gap_3()
        .p(px(if is_mobile { 10.0 } else { 12.0 }))
        .rounded(move || radius_tier(RadiusTier::Lg))
        .border_1()
        .border_color(move || theme().primary.opacity(0.35))
        .bg(move || surface_color(SurfaceRole::Raised))
        .hover(|s| {
            s.bg(move || control_color(ControlRole::Hover).opacity(0.24))
                .border_color(move || border_color(BorderRole::Focus))
        })
        .transition_colors()
        .duration(move || effective_duration_for(MotionToken::Hover))
        .child(
            view()
                .w(px(if is_mobile { 48.0 } else { 54.0 }))
                .h(px(if is_mobile { 64.0 } else { 72.0 }))
                .flex_shrink_0()
                .relative()
                .rounded(move || radius_tier(RadiusTier::Md))
                .overflow_hidden()
                .border_1()
                .border_color(move || border_color(BorderRole::Subtle))
                .bg(move || surface_color(SurfaceRole::Inset))
                .child(remote_cover_image(cover, ResizeMode::Cover))
                .child(
                    view()
                        .absolute()
                        .bottom(px(3.0))
                        .right(px(3.0))
                        .child(content_type_badge_icon_only_sm(ct)),
                ),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .overflow_hidden()
                .gap_1()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_1p5()
                        .child(
                            text(move || t("LastReadLabel"))
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().primary),
                        )
                        .child(when(
                            {
                                let rt = read_time.clone();
                                move || !is_mobile && !rt.is_empty()
                            },
                            {
                                let rt = read_time.clone();
                                move || {
                                    text(rt.clone())
                                        .text_xs()
                                        .tabular_nums()
                                        .text_color(move || text_color_role(TextRole::Secondary))
                                }
                            },
                        )),
                )
                .child(
                    text(title)
                        .w_full()
                        .min_w(px(0.0))
                        .number_of_lines(1)
                        .truncate()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || text_color_role(TextRole::Primary)),
                )
                .child(
                    text(ch_name)
                        .w_full()
                        .min_w(px(0.0))
                        .number_of_lines(1)
                        .truncate()
                        .text_xs()
                        .text_color(move || text_color_role(TextRole::Secondary)),
                ),
        )
        .child(
            view()
                .flex_shrink_0()
                .w(px(34.0))
                .h(px(34.0))
                .rounded_full()
                .items_center()
                .justify_center()
                .bg(move || control_color(ControlRole::Selected))
                .child(icons::svg_icon(icons::PLAY, 14.0, move || theme().primary)),
        );

        let wrapped = if is_mobile {
            card_inner.into_element()
        } else {
            styled_context_menu()
                .trigger(card_inner)
                .child(styled_menu_item(
                    move || SharedString::from(t("ContextOpenDetail")),
                    move || store::open_detail(ct, pw_detail.clone()),
                ))
                .into_element()
        };

        view()
            .w_full()
            .pl(move || px(page_horizontal_padding().0))
            .pr(move || px(page_horizontal_padding().1))
            .child(wrapped)
            .into_element()
    })
}
