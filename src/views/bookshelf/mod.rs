//! Local Bookshelf screen with Comic/Novel filter, update checker,
//! virtualized grid/list rendering (`virtual_list`), and platform-tuned quick actions.

mod banner;
mod cards;
mod sheets;

use bento::shell::horizontal_fading_scroll;
use nsh_core::prelude::*;

use crate::db::models::{ContentType, WorkViewMode};
use crate::store::{self, Route, ShelfFilter};
use crate::ui::{
    ButtonKind, TextRole, ValueTone, action, action_busy, empty_state, filter_chip,
    grid_columns_and_width, metrics, page_horizontal_padding, screen_toolbar, status_badge, t,
    text_color_role, work_scroll_container_with_header,
};

use banner::last_read_banner;
use cards::{shelf_virtual_grid, shelf_virtual_list};

fn bookshelf_empty() -> impl IntoElement {
    view()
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
}

pub fn bookshelf_screen() -> impl IntoElement {
    let m = metrics();
    let is_mobile = m.is_mobile;
    let card_w = signal(if is_mobile { 112.0_f32 } else { 168.0_f32 });
    let container_w = signal(if is_mobile { 360.0_f32 } else { 900.0_f32 });
    let (pad_l, pad_r) = page_horizontal_padding();

    let shelf_items = computed(move || {
        let f = store::shelf_filter();
        store::bookshelf()
            .into_iter()
            .filter(|x| match f {
                ShelfFilter::All => true,
                ShelfFilter::Manga => x.content_type == ContentType::Manga,
                ShelfFilter::Novel => x.content_type == ContentType::Novel,
            })
            .collect::<Vec<_>>()
    });

    let cols = computed(move || {
        if is_mobile {
            store::bookshelf_mobile_cols()
        } else {
            grid_columns_and_width(container_w.get()).0 as u32
        }
    });

    if is_mobile {
        effect(move || {
            let c = store::bookshelf_mobile_cols() as f32;
            let cw = container_w.get();
            let gap = crate::ui::grid_gap();
            if cw > 100.0 {
                let next = ((cw - gap * (c - 1.0) - 4.0) / c).clamp(80.0, 220.0);
                if (card_w.get_untracked() - next).abs() > 1.5 {
                    card_w.set(next);
                }
            }
        });
    }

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
                        .text_color(move || text_color_role(TextRole::Primary)),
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
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                horizontal_fading_scroll(12.0)
                    .flex_1()
                    .min_w(px(0.0))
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
                            ))
                            .child(when(
                                move || is_mobile && store::work_view_mode() == WorkViewMode::Grid,
                                move || {
                                    filter_chip(
                                        || store::bookshelf_mobile_cols() == 2,
                                        move || {
                                            SharedString::from(
                                                if store::bookshelf_mobile_cols() == 2 {
                                                    t("BookshelfCols2")
                                                } else {
                                                    t("BookshelfCols3")
                                                },
                                            )
                                        },
                                        move || {
                                            let next = if store::bookshelf_mobile_cols() == 2 {
                                                3
                                            } else {
                                                2
                                            };
                                            store::set_bookshelf_mobile_cols(next);
                                        },
                                    )
                                },
                            )),
                    ),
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
    .child(work_scroll_container_with_header(
        "bookshelf",
        Some(last_read_banner(is_mobile).into_element()),
        card_w,
        Some(container_w),
        when(move || shelf_items.with(Vec::is_empty), bookshelf_empty).otherwise(move || {
            dynamic(move || {
                let is_list = store::work_view_mode() == WorkViewMode::List;
                let c = if is_list { 1 } else { cols.get() };
                untracked(move || {
                    if is_list {
                        shelf_virtual_list(shelf_items, is_mobile).into_element()
                    } else {
                        shelf_virtual_grid(shelf_items, card_w, c, is_mobile).into_element()
                    }
                })
            })
        }),
    ))
}
