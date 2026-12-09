//! Local Bookshelf screen with Comic/Novel filter, update checker, and
//! platform-tuned quick actions (context menu on Desktop, bottom Action Sheet on Mobile).

use nsh_base::{button as base_button, theme};
use nsh_core::prelude::*;

use crate::db::models::{BookshelfItem, ContentType, HistoryItem, WorkSummary, WorkViewMode};
use crate::store::{self, Route, ShelfFilter};
use crate::ui::{
    action, action_busy, action_sm, color, content_type_badge_icon_only,
    content_type_badge_with_text, empty_state, filter_chip, focus_ring, format_short_datetime,
    grid_gap, icons, metrics, page_horizontal_padding, remote_cover_image, screen_toolbar,
    status_badge, styled_context_menu, styled_menu_item, styled_menu_separator, t,
    work_scroll_container, ActionSheetItem, ActionSheetTone, ButtonKind, ValueTone,
    MOTION_INSTANT_MS,
};

fn shelf_preview(item: &BookshelfItem) -> WorkSummary {
    WorkSummary {
        content_type: item.content_type,
        path_word: item.path_word.clone(),
        title: item.title.clone(),
        cover: item.cover.clone(),
        authors: item.authors.clone(),
        status_display: item.status_display.clone(),
        last_chapter_id: item.last_known_chapter_id.clone(),
        last_chapter_name: item.last_known_chapter_name.clone(),
        ..Default::default()
    }
}

fn open_bookshelf_sheet(item: BookshelfItem) {
    let ct = item.content_type;
    let preview = shelf_preview(&item);
    let pw = item.path_word.clone();
    let title = item.title.clone();
    let cover = item.cover.clone();
    let sub = item
        .last_known_chapter_name
        .clone()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            if item.authors.is_empty() {
                None
            } else {
                Some(item.authors.join(" / "))
            }
        })
        .map(SharedString::from);

    store::open_action_sheet(title.clone(), sub, move || {
        let has_hist = store::history_for(ct, &pw).is_some();
        let pw_read = pw.clone();
        let title_read = title.clone();
        let cover_read = cover.clone();
        let preview_detail = preview.clone();
        let pw_remove = pw.clone();
        vec![
            ActionSheetItem::new(
                if has_hist {
                    t("ContinueReading")
                } else {
                    t("StartReading")
                },
                move || {
                    store::quick_continue_reading(
                        ct,
                        pw_read.clone(),
                        title_read.clone(),
                        cover_read.clone(),
                    );
                },
            )
            .with_icon(icons::PLAY)
            .with_tone(ActionSheetTone::Primary),
            ActionSheetItem::new(t("ContextOpenDetail"), move || {
                store::open_detail_with_preview(preview_detail.clone());
            })
            .with_icon(icons::BOOK_OPEN),
            ActionSheetItem::new(t("BookshelfRemove"), move || {
                store::remove_from_bookshelf(ct, pw_remove.clone());
            })
            .with_icon(icons::TRASH)
            .with_tone(ActionSheetTone::Destructive),
        ]
    });
}

fn shelf_list_item(item: BookshelfItem, is_mobile: bool) -> impl IntoElement {
    let ct = item.content_type;
    let preview_click = shelf_preview(&item);
    let preview_menu = preview_click.clone();
    let pw_rm = item.path_word.clone();
    let pw_quick = item.path_word.clone();
    let pw_hist = item.path_word.clone();
    let has_upd = item.has_update;
    let title = item.title.clone();
    let title_quick = item.title.clone();
    let cover = item.cover.clone();
    let cover_quick = item.cover.clone();
    let authors = item.authors.join(" / ");
    let status = item.status_display.clone();
    let sub = item
        .last_known_chapter_name
        .clone()
        .unwrap_or_else(|| item.status_display.clone());
    let added_at = format_short_datetime(&item.added_at);
    let sheet_item = item.clone();

    let left_area = base_button()
        .on_press(move || store::open_detail_with_preview(preview_click.clone()))
        .flex_1()
        .min_w(px(0.0))
        .flex_row()
        .focus_visible(focus_ring)
        .child(
            view()
                .w(px(90.0))
                .h(px(122.0))
                .flex_shrink_0()
                .relative()
                .overflow_hidden()
                .child(remote_cover_image(cover, ResizeMode::Cover))
                .child(when(move || has_upd, || {
                    view()
                        .absolute()
                        .top(px(6.0))
                        .right(px(6.0))
                        .px_2()
                        .py_0p5()
                        .rounded_full()
                        .bg(move || color("update-dot"))
                        .child(
                            text(move || t("BadgeNew"))
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(move || color("destructive-foreground")),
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

    let main_slot = if is_mobile {
        left_area.into_element()
    } else {
        styled_context_menu()
            .trigger(left_area)
            .child(styled_menu_item(
                move || SharedString::from(t("ContextOpenDetail")),
                move || store::open_detail_with_preview(preview_menu.clone()),
            ))
            .child(styled_menu_separator())
            .child(styled_menu_item(
                move || SharedString::from(t("BookshelfRemove")),
                move || store::remove_from_bookshelf(ct, pw_rm.clone()),
            ))
            .into_element()
    };

    view()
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
        .child(view().flex_1().min_w(px(0.0)).child(main_slot))
        .child(
            view()
                .flex_shrink_0()
                .pr_2p5()
                .flex_row()
                .items_center()
                .gap_1()
                .child(action_sm(
                    ButtonKind::Primary,
                    move || {
                        SharedString::from(if store::history_for(ct, &pw_hist).is_some() {
                            t("ContinueReading")
                        } else {
                            t("StartReading")
                        })
                    },
                    move || {
                        store::quick_continue_reading(
                            ct,
                            pw_quick.clone(),
                            title_quick.clone(),
                            cover_quick.clone(),
                        )
                    },
                ))
                .child(when(
                    move || is_mobile,
                    move || {
                        let it = sheet_item.clone();
                        base_button()
                            .on_press(move || open_bookshelf_sheet(it.clone()))
                            .accessibility_label(t("MoreActions"))
                            .w(px(34.0))
                            .h(px(34.0))
                            .rounded_full()
                            .items_center()
                            .justify_center()
                            .active(|s| s.bg(move || theme().accent))
                            .child(icons::svg_icon(icons::MORE_HORIZONTAL, 16.0, move || {
                                theme().muted_foreground
                            }))
                    },
                )),
        )
}

fn shelf_grid_card(item: BookshelfItem, card_w: Signal<f32>, is_mobile: bool) -> AnyElement {
    let ct = item.content_type;
    let preview_click = shelf_preview(&item);
    let preview_menu = preview_click.clone();
    let pw_rm = item.path_word.clone();
    let has_upd = item.has_update;
    let sub = item
        .last_known_chapter_name
        .clone()
        .unwrap_or_else(|| item.status_display.clone());
    let sheet_item = item.clone();

    let card_body = view()
        .w(move || px(card_w.get()))
        .flex_shrink_0()
        .rounded_xl()
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .overflow_hidden()
        .hover(|s| s.border_color(move || theme().primary))
        .transition_colors()
        .duration(move || if reduce_motion() { 0.0 } else { MOTION_INSTANT_MS })
        .child(
            base_button()
                .on_press(move || store::open_detail_with_preview(preview_click.clone()))
                .w_full()
                .focus_visible(focus_ring)
                .child(
                    view()
                        .w_full()
                        .h(move || px((card_w.get() * 1.32).round()))
                        .relative()
                        .child(remote_cover_image(item.cover, ResizeMode::Cover))
                        .child(when(move || has_upd, || {
                            view()
                                .absolute()
                                .top(px(6.0))
                                .right(px(6.0))
                                .px_2()
                                .py_0p5()
                                .rounded_full()
                                .bg(move || color("update-dot"))
                                .child(
                                    text(move || t("BadgeNew"))
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(move || color("destructive-foreground")),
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
                .p(px(if is_mobile { 6.0 } else { 10.0 }))
                .flex_row()
                .items_center()
                .gap_1()
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap_0p5()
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
                        ),
                )
                .child(when(
                    move || is_mobile,
                    move || {
                        let it = sheet_item.clone();
                        base_button()
                            .on_press(move || open_bookshelf_sheet(it.clone()))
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
        );

    if is_mobile {
        card_body.into_element()
    } else {
        styled_context_menu()
            .trigger(card_body)
            .child(styled_menu_item(
                move || SharedString::from(t("ContextOpenDetail")),
                move || store::open_detail_with_preview(preview_menu.clone()),
            ))
            .child(styled_menu_separator())
            .child(styled_menu_item(
                move || SharedString::from(t("BookshelfRemove")),
                move || store::remove_from_bookshelf(ct, pw_rm.clone()),
            ))
            .into_element()
    }
}

fn open_last_read_sheet(item: HistoryItem) {
    let ct = item.content_type;
    let pw = item.path_word.clone();
    let title = item.title.clone();
    let cover = item.cover.clone();
    let sub = if item.chapter_name.is_empty() {
        None
    } else {
        Some(SharedString::from(item.chapter_name.clone()))
    };
    store::open_action_sheet(title.clone(), sub, move || {
        let pw_r = pw.clone();
        let t_r = title.clone();
        let c_r = cover.clone();
        let pw_d = pw.clone();
        vec![
            ActionSheetItem::new(t("ContinueReading"), move || {
                store::quick_continue_reading(ct, pw_r.clone(), t_r.clone(), c_r.clone());
            })
            .with_icon(icons::PLAY)
            .with_tone(ActionSheetTone::Primary),
            ActionSheetItem::new(t("ContextOpenDetail"), move || {
                store::open_detail(ct, pw_d.clone());
            })
            .with_icon(icons::BOOK_OPEN),
        ]
    });
}

fn last_read_banner(is_mobile: bool) -> impl IntoElement {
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

pub fn bookshelf_screen() -> impl IntoElement {
    let m = metrics();
    let is_mobile = m.is_mobile;
    let card_w = signal(if is_mobile { 112.0_f32 } else { 168.0_f32 });
    let (pad_l, pad_r) = page_horizontal_padding();

    let check_updates_btn = || {
        action_busy(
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
        )
    };

    let mut page = view()
        .flex_1()
        .h_full()
        .pt(px(if is_mobile { 10.0 } else { m.page_padding }))
        .gap_3();

    if !is_mobile {
        page = page.child(screen_toolbar(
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
                            || {
                                SharedString::from(format!(
                                    "{} {}",
                                    store::bookshelf_update_count(),
                                    t("BadgeNew")
                                ))
                            },
                            ValueTone::Bad,
                        )
                    },
                )),
            check_updates_btn(),
            true,
        ));
    }

    page.child(
        view()
            .pl(px(pad_l))
            .pr(px(pad_r))
            .flex_row()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                view()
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
            .child(when(
                move || is_mobile,
                move || {
                    view()
                        .flex_row()
                        .items_center()
                        .gap_1p5()
                        .child(when(
                            || store::bookshelf_update_count() > 0,
                            || {
                                status_badge(
                                    || {
                                        SharedString::from(format!(
                                            "{} {}",
                                            store::bookshelf_update_count(),
                                            t("BadgeNew")
                                        ))
                                    },
                                    ValueTone::Bad,
                                )
                            },
                        ))
                        .child(check_updates_btn())
                },
            )),
    )
        .child(work_scroll_container(
            "bookshelf",
            card_w,
            None,
            view()
                .w_full()
                .gap_3()
                .child(last_read_banner(is_mobile))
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
                            .items_center()
                            .gap_4()
                            .child(empty_state(
                                move || SharedString::from(t("BookshelfEmpty")),
                                move || SharedString::from(t("BookshelfEmptyDesc")),
                            ))
                            .child(action(
                                ButtonKind::Primary,
                                move || SharedString::from(t("BookshelfExploreCta")),
                                || store::navigate(Route::Discover),
                            ))
                            .into_element();
                    }

                    let is_list = store::work_view_mode() == WorkViewMode::List;
                    let (pl, pr) = page_horizontal_padding();
                    let mut grid = if is_list {
                        view().w_full().pl(px(pl)).pr(px(pr)).gap_2p5()
                    } else {
                        view()
                            .w_full()
                            .pl(px(pl))
                            .pr(px(pr))
                            .flex_row()
                            .flex_wrap()
                            .gap(px(grid_gap()))
                    };
                    for item in list {
                        if is_list {
                            grid = grid.child(shelf_list_item(item, is_mobile));
                        } else {
                            grid = grid.child(shelf_grid_card(item, card_w, is_mobile));
                        }
                    }
                    grid.into_element()
                })),
        ))
}
