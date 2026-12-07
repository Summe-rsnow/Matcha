//! Matcha's styled UI layer re-exporting Bento controls plus online cover card helpers.

pub mod icons;

pub use bento::ui::{
    action, action_busy, action_disabled, action_sm, action_sm_disabled, action_with_icon, button,
    card, checkbox, checkbox_labeled, color, confirm_dialog, divider, empty_state, external_link,
    external_link_button, filter_chip, focus_ring, hint_tooltip, icon_action, icon_action_disabled,
    icon_action_spinning_with_tip, icon_action_with_tip, meta_row, modal_dialog, mono_font,
    notice_toast, progress_bar, progress_modal_dialog, radio_option, radio_option_labeled, radius,
    search_input, search_input_reactive, section_header, segmented_icon, segmented_icon_reactive,
    segmented_text_group, segmented_text_item, sidebar_nav_item, sidebar_nav_item_reactive,
    status_badge, styled_context_menu, styled_menu, styled_menu_item, styled_menu_item_checked,
    styled_menu_separator, styled_popover, tag_input, text_field, textarea, toggle_switch,
    toggle_switch_labeled, toolbar_separator, ButtonKind, IconKind, ValueTone, MOTION_BASE_MS,
    MOTION_FAST_MS, MOTION_INSTANT_MS, MOTION_SLOW_MS,
};

use nsh_base::{button as base_button, theme};
use nsh_core::prelude::*;

use crate::db::models::{ContentType, WorkSummary};
use crate::i18n;
use crate::store;

pub fn t(key: &'static str) -> &'static str {
    i18n::t(store::locale(), key)
}

/// Renders an asynchronously fetched remote cover image with a clean semantic placeholder.
pub fn remote_cover_image(url: String, fit: ResizeMode) -> impl IntoElement {
    if !url.is_empty() {
        store::request_image(&url);
    }
    let u = url;
    view().w_full().h_full().bg(move || theme().muted).child(dynamic(move || {
        if let Some(src) = store::image_src_for(&u) {
            image(src)
                .w_full()
                .h_full()
                .object_fit(fit)
                .into_element()
        } else {
            view()
                .w_full()
                .h_full()
                .items_center()
                .justify_center()
                .child(icons::svg_icon(icons::BOOK_OPEN, 24.0, move || {
                    theme().muted_foreground
                }))
                .into_element()
        }
    }))
}

/// Reusable 168×256 work card used across Discover, Category, Rank, and Search grids.
pub fn work_card(work: WorkSummary, rank_badge: Option<usize>) -> impl IntoElement {
    let ct = work.content_type;
    let pw = work.path_word.clone();
    let title = work.title.clone();
    let cover = work.cover.clone();
    let subtitle = if !work.authors.is_empty() {
        work.authors.join(" / ")
    } else if !work.status_display.is_empty() {
        work.status_display.clone()
    } else {
        work.last_chapter_name.clone().unwrap_or_default()
    };

    base_button()
        .on_press(move || store::open_detail(ct, pw.clone()))
        .w(px(164.0))
        .flex_shrink_0()
        .rounded_xl()
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .overflow_hidden()
        .hover(|s| s.border_color(move || theme().primary))
        .transition_colors()
        .duration(move || if reduce_motion() { 0.0 } else { MOTION_INSTANT_MS })
        .focus_visible(focus_ring)
        .child(
            view()
                .w_full()
                .child(
                    view()
                        .w_full()
                        .h(px(212.0))
                        .relative()
                        .overflow_hidden()
                        .child(remote_cover_image(cover, ResizeMode::Cover))
                        .child(when(
                            move || rank_badge.is_some(),
                            move || {
                                let n = rank_badge.unwrap_or(1);
                                view()
                                    .absolute()
                                    .top(px(6.0))
                                    .left(px(6.0))
                                    .px_2()
                                    .py_0p5()
                                    .rounded_full()
                                    .bg(move || {
                                        if n <= 3 {
                                            theme().primary
                                        } else {
                                            color("reader-overlay")
                                        }
                                    })
                                    .child(
                                        text(format!("#{n}"))
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .tabular_nums()
                                            .text_color(move || {
                                                if n <= 3 {
                                                    theme().primary_foreground
                                                } else {
                                                    color("reader-overlay-foreground")
                                                }
                                            }),
                                    )
                            },
                        ))
                        .child(
                            view()
                                .absolute()
                                .bottom(px(6.0))
                                .right(px(6.0))
                                .px_1p5()
                                .py_0p5()
                                .rounded(px(4.0))
                                .bg(move || color("reader-overlay"))
                                .child(
                                    text(move || {
                                        if ct == ContentType::Novel {
                                            t("TypeNovel")
                                        } else {
                                            t("TypeManga")
                                        }
                                    })
                                    .text_xs()
                                    .text_color(move || color("reader-overlay-foreground")),
                                ),
                        ),
                )
                .child(
                    view()
                        .p_2p5()
                        .gap_0p5()
                        .child(
                            text(title)
                                .number_of_lines(1)
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || theme().foreground),
                        )
                        .child(
                            text(subtitle)
                                .number_of_lines(1)
                                .text_xs()
                                .text_color(move || theme().muted_foreground),
                        ),
                ),
        )
}
