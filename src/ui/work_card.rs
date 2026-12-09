//! Reusable responsive manga & light-novel work cards (grid and list layouts).

use nsh_base::{button as base_button, theme};
use nsh_core::prelude::*;

use crate::db::models::{WorkSummary, WorkViewMode};
use crate::store;

use super::{
    color, content_type_badge_icon_only, content_type_badge_with_text, focus_ring,
    format_short_datetime, hint_tooltip, icons, open_work_summary_sheet, remote_cover_image,
    status_badge, styled_context_menu, styled_menu_item, styled_menu_separator, t, ValueTone,
    MOTION_INSTANT_MS,
};

/// Reusable responsive work card with bookshelf badge, icon-only content-type marker,
/// and right-click context menu.
pub fn work_card(work: WorkSummary, rank_badge: Option<usize>) -> impl IntoElement {
    work_card_sized(work, rank_badge, || 164.0)
}

/// Responsive variant of [`work_card`] whose width reacts to container layout measurements.
pub fn work_card_sized(
    work: WorkSummary,
    rank_badge: Option<usize>,
    card_w: impl Fn() -> f32 + Copy + 'static,
) -> impl IntoElement {
    let ct = work.content_type;
    let pw_shelf = work.path_word.clone();
    let pw_menu_check = work.path_word.clone();
    let work_for_open = work.clone();
    let work_for_menu_open = work.clone();
    let work_for_menu = work.clone();
    let title = work.title.clone();
    let cover = work.cover.clone();
    let subtitle = if !work.authors.is_empty() {
        work.authors.join(" / ")
    } else if !work.status_display.is_empty() {
        work.status_display.clone()
    } else {
        work.last_chapter_name.clone().unwrap_or_default()
    };

    let is_mobile = bento::shell::is_mobile_platform();
    let work_for_sheet = work.clone();

    let card_body = base_button()
        .on_press(move || store::open_detail_with_preview(work_for_open.clone()))
        .w(move || px(card_w()))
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
                        .h(move || px((card_w() * 1.32).round()))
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
                        .child(when(
                            move || store::is_in_bookshelf(ct, &pw_shelf),
                            || {
                                view()
                                    .absolute()
                                    .top(px(6.0))
                                    .right(px(6.0))
                                    .w(px(22.0))
                                    .h(px(22.0))
                                    .rounded_full()
                                    .items_center()
                                    .justify_center()
                                    .bg(move || theme().primary)
                                    .tooltip(hint_tooltip(move || {
                                        SharedString::from(t("BookshelfAdded"))
                                    }))
                                    .child(icons::svg_icon(icons::BOOKMARK, 12.0, move || {
                                        theme().primary_foreground
                                    }))
                            },
                        ))
                        .child(when(
                            || {
                                !matches!(
                                    store::route(),
                                    store::Route::Discover
                                        | store::Route::Category
                                        | store::Route::Rank
                                )
                            },
                            move || {
                                view()
                                    .absolute()
                                    .bottom(px(6.0))
                                    .right(px(6.0))
                                    .child(content_type_badge_icon_only(ct))
                            },
                        )),
                )
                .child(
                    view()
                        .p(if is_mobile { px(6.0) } else { px(10.0) })
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .child(
                            view()
                                .flex_1()
                                .min_w(px(0.0))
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
                        )
                        .child(when(
                            move || is_mobile,
                            move || {
                                let w_sheet = work_for_sheet.clone();
                                base_button()
                                    .on_press(move || open_work_summary_sheet(w_sheet.clone()))
                                    .accessibility_label(t("MoreActions"))
                                    .w(px(28.0))
                                    .h(px(28.0))
                                    .flex_shrink_0()
                                    .rounded_full()
                                    .items_center()
                                    .justify_center()
                                    .active(|s| s.bg(move || theme().accent))
                                    .child(icons::svg_icon(icons::MORE_HORIZONTAL, 15.0, move || {
                                        theme().muted_foreground
                                    }))
                            },
                        )),
                ),
        );

    if is_mobile {
        card_body.into_element()
    } else {
        styled_context_menu()
            .trigger(card_body)
            .child(styled_menu_item(
                move || SharedString::from(t("ContextOpenDetail")),
                move || store::open_detail_with_preview(work_for_menu_open.clone()),
            ))
            .child(styled_menu_separator())
            .child(styled_menu_item(
                move || {
                    SharedString::from(if store::is_in_bookshelf(ct, &pw_menu_check) {
                        t("BookshelfRemove")
                    } else {
                        t("BookshelfAdd")
                    })
                },
                move || store::toggle_bookshelf_for_summary(work_for_menu.clone()),
            ))
            .into_element()
    }
}

/// Horizontal full-width list card for works (cover on left, title/authors/badges/brief/meta on right).
pub fn work_list_card(work: WorkSummary, rank_badge: Option<usize>) -> impl IntoElement {
    let ct = work.content_type;
    let pw_shelf = work.path_word.clone();
    let pw_menu_check = work.path_word.clone();
    let work_for_open = work.clone();
    let work_for_menu_open = work.clone();
    let work_for_menu = work.clone();
    let title = work.title.clone();
    let cover = work.cover.clone();
    let authors = work.authors.join(" / ");
    let status = work.status_display.clone();
    let brief = work.brief.clone();
    let is_mobile = bento::shell::is_mobile_platform();
    let work_for_sheet = work.clone();
    let last_ch = work.last_chapter_name.clone().unwrap_or_default();
    let updated_at = format_short_datetime(&work.updated_at);

    let row_body = base_button()
        .on_press(move || store::open_detail_with_preview(work_for_open.clone()))
        .w_full()
        .flex_row()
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
                .w(px(100.0))
                .h(px(138.0))
                .flex_shrink_0()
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
                .child(when(
                    move || store::is_in_bookshelf(ct, &pw_shelf),
                    || {
                        view()
                            .absolute()
                            .top(px(6.0))
                            .right(px(6.0))
                            .w(px(22.0))
                            .h(px(22.0))
                            .rounded_full()
                            .items_center()
                            .justify_center()
                            .bg(move || theme().primary)
                            .child(icons::svg_icon(icons::BOOKMARK, 12.0, move || {
                                theme().primary_foreground
                            }))
                    },
                )),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .p_3()
                .justify_between()
                .gap_1p5()
                .child(
                    view()
                        .gap_1()
                        .child(
                            text(title)
                                .number_of_lines(2)
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(when(
                            {
                                let a = authors.clone();
                                move || !a.is_empty()
                            },
                            {
                                let a = authors.clone();
                                move || {
                                    text(a.clone())
                                        .number_of_lines(1)
                                        .text_xs()
                                        .text_color(move || theme().muted_foreground)
                                }
                            },
                        ))
                        .child(
                            view()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap_1p5()
                                .child(when(
                                    || {
                                        !matches!(
                                            store::route(),
                                            store::Route::Discover
                                                | store::Route::Category
                                                | store::Route::Rank
                                        )
                                    },
                                    move || content_type_badge_with_text(ct),
                                ))
                                .child(when(
                                    {
                                        let s = status.clone();
                                        move || !s.is_empty()
                                    },
                                    {
                                        let s = status.clone();
                                        move || status_badge(s.clone(), ValueTone::Ok)
                                    },
                                )),
                        )
                        .child(when(
                            {
                                let b = brief.clone();
                                move || !b.trim().is_empty()
                            },
                            {
                                let b = brief.clone();
                                move || {
                                    text(b.clone())
                                        .number_of_lines(2)
                                        .text_xs()
                                        .text_color(move || theme().muted_foreground)
                                }
                            },
                        )),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            text(last_ch)
                                .flex_1()
                                .min_w(px(0.0))
                                .number_of_lines(1)
                                .text_xs()
                                .text_color(move || theme().muted_foreground),
                        )
                        .child(
                            text(updated_at)
                                .flex_shrink_0()
                                .text_xs()
                                .tabular_nums()
                                .text_color(move || theme().muted_foreground),
                        )
                        .child(when(
                            move || is_mobile,
                            move || {
                                let w_sheet = work_for_sheet.clone();
                                base_button()
                                    .on_press(move || open_work_summary_sheet(w_sheet.clone()))
                                    .accessibility_label(t("MoreActions"))
                                    .w(px(34.0))
                                    .h(px(34.0))
                                    .flex_shrink_0()
                                    .rounded_full()
                                    .items_center()
                                    .justify_center()
                                    .active(|s| s.bg(move || theme().accent))
                                    .child(icons::svg_icon(icons::MORE_HORIZONTAL, 16.0, move || {
                                        theme().muted_foreground
                                    }))
                            },
                        )),
                ),
        );

    if is_mobile {
        row_body.into_element()
    } else {
        styled_context_menu()
            .trigger(row_body)
            .child(styled_menu_item(
                move || SharedString::from(t("ContextOpenDetail")),
                move || store::open_detail_with_preview(work_for_menu_open.clone()),
            ))
            .child(styled_menu_separator())
            .child(styled_menu_item(
                move || {
                    SharedString::from(if store::is_in_bookshelf(ct, &pw_menu_check) {
                        t("BookshelfRemove")
                    } else {
                        t("BookshelfAdd")
                    })
                },
                move || store::toggle_bookshelf_for_summary(work_for_menu.clone()),
            ))
            .into_element()
    }
}

/// Renders a work as either a grid card or a full-width list card based on [`store::work_view_mode`].
pub fn work_item_view(
    work: WorkSummary,
    rank_badge: Option<usize>,
    card_w: impl Fn() -> f32 + Copy + 'static,
) -> AnyElement {
    match store::work_view_mode() {
        WorkViewMode::Grid => work_card_sized(work, rank_badge, card_w).into_element(),
        WorkViewMode::List => work_list_card(work, rank_badge).into_element(),
    }
}