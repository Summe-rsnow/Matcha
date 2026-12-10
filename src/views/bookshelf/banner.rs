//! Dedicated Last-Read resume banner at the top of the Bookshelf screen.

use nsh_base::{button as base_button, theme};
use nsh_core::prelude::*;

use crate::store;
use crate::ui::{
    action_sm, content_type_badge_with_text, focus_ring, format_short_datetime, icons,
    page_horizontal_padding, remote_cover_image, styled_context_menu, styled_menu_item, t,
    ButtonKind, MOTION_INSTANT_MS,
};

use super::sheets::open_last_read_sheet;

pub(super) fn last_read_banner(is_mobile: bool) -> impl IntoElement {
    dynamic(move || {
        let Some(last) = store::history().into_iter().next() else {
            return view().into_element();
        };
        let (pad_l, pad_r) = page_horizontal_padding();
        let ct = last.content_type;
        let pw = last.path_word.clone();
        let pw_card = pw.clone();
        let pw_btn = pw.clone();
        let pw_detail = pw.clone();
        let title = last.title.clone();
        let title_card = title.clone();
        let title_btn = title.clone();
        let cover = last.cover.clone();
        let cover_card = cover.clone();
        let cover_btn = cover.clone();
        let ch_name = last.chapter_name.clone();
        let read_time = format_short_datetime(&last.updated_at);
        let sheet_item = last.clone();

        let card_inner = view()
            .test_id("bookshelf-last-read")
            .w_full()
            .flex_row()
            .items_center()
            .gap_3()
            .p(px(if is_mobile { 10.0 } else { 12.0 }))
            .rounded_xl()
            .border_1()
            .border_color(move || theme().primary.opacity(0.35))
            .bg(move || theme().card)
            .hover(|s| s.border_color(move || theme().primary))
            .transition_colors()
            .duration(move || if reduce_motion() { 0.0 } else { MOTION_INSTANT_MS })
            .child(
                base_button()
                    .on_press(move || {
                        store::quick_continue_reading(
                            ct,
                            pw_card.clone(),
                            title_card.clone(),
                            cover_card.clone(),
                        )
                    })
                    .flex_1()
                    .min_w(px(0.0))
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .focus_visible(focus_ring)
                    .child(
                        view()
                            .w(px(if is_mobile { 48.0 } else { 54.0 }))
                            .h(px(if is_mobile { 64.0 } else { 72.0 }))
                            .flex_shrink_0()
                            .rounded(px(8.0))
                            .overflow_hidden()
                            .border_1()
                            .border_color(move || theme().border)
                            .child(remote_cover_image(cover, ResizeMode::Cover)),
                    )
                    .child(
                        view()
                            .flex_1()
                            .min_w(px(0.0))
                            .gap_1()
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap_1p5()
                                    .child(icons::svg_icon(icons::PLAY, 12.0, move || {
                                        theme().primary
                                    }))
                                    .child(
                                        text(move || t("LastReadLabel"))
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(move || theme().primary),
                                    )
                                    .child(content_type_badge_with_text(ct))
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
                                                    .text_color(move || theme().muted_foreground)
                                            }
                                        },
                                    )),
                            )
                            .child(
                                text(title)
                                    .number_of_lines(1)
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || theme().foreground),
                            )
                            .child(
                                text(ch_name)
                                    .number_of_lines(1)
                                    .text_xs()
                                    .text_color(move || theme().muted_foreground),
                            ),
                    ),
            )
            .child(
                view()
                    .flex_shrink_0()
                    .flex_row()
                    .items_center()
                    .gap_1()
                    .child(action_sm(
                        ButtonKind::Primary,
                        move || SharedString::from(t("ContinueReading")),
                        move || {
                            store::quick_continue_reading(
                                ct,
                                pw_btn.clone(),
                                title_btn.clone(),
                                cover_btn.clone(),
                            )
                        },
                    ))
                    .child(when(
                        move || is_mobile,
                        move || {
                            let it = sheet_item.clone();
                            base_button()
                                .on_press(move || open_last_read_sheet(it.clone()))
                                .accessibility_label(t("MoreActions"))
                                .w(px(32.0))
                                .h(px(32.0))
                                .rounded_full()
                                .items_center()
                                .justify_center()
                                .active(|s| s.bg(move || theme().accent))
                                .child(icons::svg_icon(icons::MORE_HORIZONTAL, 16.0, move || {
                                    theme().muted_foreground
                                }))
                        },
                    )),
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
            .pl(px(pad_l))
            .pr(px(pad_r))
            .child(wrapped)
            .into_element()
    })
}
