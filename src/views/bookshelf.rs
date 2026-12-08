//! Local Bookshelf screen with Comic/Novel filter and one-click Update Checker (red dot badges).

use nsh_base::{button as base_button, theme};
use nsh_core::prelude::*;

use crate::db::models::{ContentType, WorkViewMode};
use crate::store::{self, ShelfFilter};
use crate::ui::{
    action_busy, action_sm, color, compute_card_width, content_type_badge_icon_only,
    content_type_badge_with_text, empty_state, filter_chip, focus_ring, format_short_datetime,
    remote_cover_image, status_badge, styled_context_menu, styled_menu_item, styled_menu_separator,
    t, view_mode_toggle_button, ButtonKind, ValueTone, MOTION_INSTANT_MS,
};

pub fn bookshelf_screen() -> impl IntoElement {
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
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            text(move || t("BookshelfTitle"))
                                .role(AccessibilityRole::Header)
                                .text_lg()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(when(
                            || store::bookshelf_update_count() > 0,
                            || {
                                status_badge(
                                    || SharedString::from(format!("{} {}", store::bookshelf_update_count(), t("BadgeNew"))),
                                    ValueTone::Bad,
                                )
                            },
                        )),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(view_mode_toggle_button())
                        .child(action_busy(
                            ButtonKind::Primary,
                            move || {
                                SharedString::from(if store::bookshelf_checking() {
                                    t("BookshelfChecking")
                                } else {
                                    t("BookshelfCheckUpdates")
                                })
                            },
                            store::bookshelf_checking,
                            store::check_bookshelf_updates,
                        )),
                ),
        )
        .child(
            view()
                .px(px(pad))
                .flex_row()
                .items_center()
                .gap_1p5()
                .child(filter_chip(
                    || store::shelf_filter() == ShelfFilter::All,
                    move || SharedString::from(t("BookshelfAll")),
                    || store::set_shelf_filter(ShelfFilter::All),
                ))
                .child(filter_chip(
                    || store::shelf_filter() == ShelfFilter::Manga,
                    move || SharedString::from(t("TypeManga")),
                    || store::set_shelf_filter(ShelfFilter::Manga),
                ))
                .child(filter_chip(
                    || store::shelf_filter() == ShelfFilter::Novel,
                    move || SharedString::from(t("TypeNovel")),
                    || store::set_shelf_filter(ShelfFilter::Novel),
                )),
        )
        .child(
            scroll()
                .element_ref(&scroll_ref)
                .flex_1()
                .on_scroll(|e: &ScrollEvent| store::set_scroll_offset("bookshelf", e.offset.y.0))
                .on_layout(move |b: &Bounds<Points>| {
                    let inner_w = (b.size.width.0 - pad * 2.0).max(0.0);
                    let next = compute_card_width(inner_w);
                    if (card_w.get_untracked() - next).abs() > 1.5 {
                        card_w.set(next);
                    }
                    if !restored.get() {
                        restored.replace(true);
                        let y = store::scroll_offset("bookshelf");
                        if y > 0.5 {
                            scroll_ref.scroll_to(point(px(0.0), px(y)), false);
                        }
                    }
                })
                .child(dynamic(move || {
                    let f = store::shelf_filter();
                    let list: Vec<_> = store::bookshelf()
                        .into_iter()
                        .filter(|x| match f {
                            ShelfFilter::All => true,
                            ShelfFilter::Manga => x.content_type == ContentType::Manga,
                            ShelfFilter::Novel => x.content_type == ContentType::Novel,
                        })
                        .collect();

                    if list.is_empty() {
                        return view()
                            .py_12()
                            .child(empty_state(
                                move || SharedString::from(t("BookshelfEmpty")),
                                move || SharedString::from(t("BookshelfEmptyDesc")),
                            ))
                            .into_element();
                    }

                    let is_list = store::work_view_mode() == WorkViewMode::List;
                    let mut grid = if is_list {
                        view().w_full().px(px(pad)).gap_2p5().pb_6()
                    } else {
                        view().w_full().px(px(pad)).flex_row().flex_wrap().gap(px(crate::ui::grid_gap())).pb_6()
                    };
                    for item in list {
                        let ct = item.content_type;
                        let pw = item.path_word.clone();
                        let pw_open = item.path_word.clone();
                        let pw_rm = item.path_word.clone();
                        let pw_rm_menu = item.path_word.clone();
                        let has_upd = item.has_update;
                        let sub = item
                            .last_known_chapter_name
                            .clone()
                            .unwrap_or_else(|| item.status_display.clone());

                        if is_list {
                            let title = item.title.clone();
                            let authors = item.authors.join(" / ");
                            let status = item.status_display.clone();
                            let added_at = format_short_datetime(&item.added_at);
                            let pw_quick = pw.clone();
                            let pw_hist = pw.clone();
                            let title_quick = title.clone();
                            let cover_quick = item.cover.clone();
                            let left_area = base_button()
                                .on_press(move || store::open_detail(ct, pw.clone()))
                                .flex_1()
                                .min_w(px(0.0))
                                .flex_row()
                                .focus_visible(focus_ring)
                                .child(
                                    view()
                                        .w(px(96.0))
                                        .h(px(130.0))
                                        .flex_shrink_0()
                                        .relative()
                                        .overflow_hidden()
                                        .child(remote_cover_image(item.cover, ResizeMode::Cover))
                                        .child(when(move || has_upd, || {
                                            view()
                                                .absolute()
                                                .top(px(6.0))
                                                .right(px(6.0))
                                                .px_2()
                                                .py_0p5()
                                                .rounded_full()
                                                .bg(move || theme().destructive)
                                                .child(
                                                    text(move || t("BadgeNew"))
                                                        .text_xs()
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(move || theme().primary_foreground),
                                                )
                                        })),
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
                                                        .child(content_type_badge_with_text(ct))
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
                                                ),
                                        )
                                        .child(
                                            view()
                                                .flex_row()
                                                .items_center()
                                                .justify_between()
                                                .gap_2()
                                                .child(
                                                    text(sub)
                                                        .flex_1()
                                                        .min_w(px(0.0))
                                                        .number_of_lines(1)
                                                        .text_xs()
                                                        .text_color(move || theme().muted_foreground),
                                                )
                                                .child(
                                                    text(added_at)
                                                        .flex_shrink_0()
                                                        .text_xs()
                                                        .tabular_nums()
                                                        .text_color(move || theme().muted_foreground),
                                                ),
                                        ),
                                );
                            let row_body = view()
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
                                .child(
                                    view()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .child(
                                            styled_context_menu()
                                                .trigger(left_area)
                                                .child(styled_menu_item(
                                                    move || SharedString::from(t("ContextOpenDetail")),
                                                    move || store::open_detail(ct, pw_open.clone()),
                                                ))
                                                .child(styled_menu_separator())
                                                .child(styled_menu_item(
                                                    move || SharedString::from(t("BookshelfRemove")),
                                                    move || store::remove_from_bookshelf(ct, pw_rm_menu.clone()),
                                                )),
                                        ),
                                )
                                .child(
                                    view()
                                        .flex_shrink_0()
                                        .pr_3()
                                        .items_center()
                                        .justify_center()
                                        .child(action_sm(
                                            ButtonKind::Primary,
                                            move || {
                                                SharedString::from(
                                                    if store::history_for(ct, &pw_hist).is_some() {
                                                        t("ContinueReading")
                                                    } else {
                                                        t("StartReading")
                                                    },
                                                )
                                            },
                                            move || {
                                                store::quick_continue_reading(
                                                    ct,
                                                    pw_quick.clone(),
                                                    title_quick.clone(),
                                                    cover_quick.clone(),
                                                )
                                            },
                                        )),
                                );
                            grid = grid.child(row_body);
                            continue;
                        }

                        let card_body = view()
                            .w(move || px(card_w.get()))
                            .flex_shrink_0()
                            .rounded_xl()
                            .border_1()
                            .border_color(move || theme().border)
                            .bg(move || theme().card)
                            .overflow_hidden()
                            .child(
                                base_button()
                                    .on_press(move || store::open_detail(ct, pw.clone()))
                                    .w_full()
                                    .focus_visible(focus_ring)
                                    .transition_colors()
                                    .duration(move || {
                                        if reduce_motion() {
                                            0.0
                                        } else {
                                            MOTION_INSTANT_MS
                                        }
                                    })
                                    .child(
                                        view()
                                            .w_full()
                                            .h(move || px((card_w.get() * 1.32).round()))
                                            .relative()
                                            .child(remote_cover_image(item.cover, ResizeMode::Cover))
                                            .child(when(move || has_upd, || {
                                                view()
                                                    .absolute()
                                                    .top(px(8.0))
                                                    .right(px(8.0))
                                                    .px_2()
                                                    .py_0p5()
                                                    .rounded_full()
                                                    .bg(move || color("update-dot"))
                                                    .child(
                                                        text(move || t("BadgeNew"))
                                                            .text_xs()
                                                            .font_weight(FontWeight::BOLD)
                                                            .text_color(move || {
                                                                color("destructive-foreground")
                                                            }),
                                                    )
                                            }))
                                            .child(
                                                view()
                                                    .absolute()
                                                    .bottom(px(6.0))
                                                    .right(px(6.0))
                                                    .child(content_type_badge_icon_only(ct)),
                                            ),
                                    ),
                            )
                            .child(
                                view()
                                    .p_2p5()
                                    .gap_1()
                                    .child(
                                        text(item.title)
                                            .number_of_lines(1)
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(move || theme().foreground),
                                    )
                                    .child(
                                        text(sub)
                                            .number_of_lines(1)
                                            .text_xs()
                                            .text_color(move || theme().muted_foreground),
                                    )
                                    .child(view().pt_1().child(action_sm(
                                        ButtonKind::Ghost,
                                        move || SharedString::from(t("BookshelfRemove")),
                                        move || store::remove_from_bookshelf(ct, pw_rm.clone()),
                                    ))),
                            );

                        grid = grid.child(
                            styled_context_menu()
                                .trigger(card_body)
                                .child(styled_menu_item(
                                    move || SharedString::from(t("ContextOpenDetail")),
                                    move || store::open_detail(ct, pw_open.clone()),
                                ))
                                .child(styled_menu_separator())
                                .child(styled_menu_item(
                                    move || SharedString::from(t("BookshelfRemove")),
                                    move || store::remove_from_bookshelf(ct, pw_rm_menu.clone()),
                                )),
                        );
                    }
                    grid.into_element()
                })),
        )
}
