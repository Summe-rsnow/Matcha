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
    ButtonKind, TextRole, ValueTone, action, empty_state, filter_chip, grid_columns_and_width,
    icon_action_spinning_with_tip, icons, metrics, page_horizontal_padding, screen_toolbar,
    status_badge, t, text_color_role, work_scroll_container_with_header,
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

    let cols = computed(move || grid_columns_and_width(container_w.get()).0 as u32);

    effect(move || {
        let cw = container_w.get();
        let _ = store::card_size();
        if cw > 100.0 {
            let next = grid_columns_and_width(cw).1;
            if (card_w.get_untracked() - next).abs() > 1.5 {
                card_w.set(next);
            }
        }
    });

    let check_updates_btn = move || {
        let label = move || {
            SharedString::from(if store::bookshelf_checking() {
                t("BookshelfChecking")
            } else {
                t("BookshelfCheckUpdates")
            })
        };
        if is_mobile {
            nsh_base::button()
                .test_id("bookshelf-check-updates")
                .on_press(store::check_bookshelf_updates)
                .disabled(store::bookshelf_checking)
                .accessibility_label(move || Some(label()))
                .w(px(48.0))
                .h(px(48.0))
                .flex_shrink_0()
                .rounded_full()
                .items_center()
                .justify_center()
                .style_when(store::bookshelf_checking, |s| {
                    s.bg(move || crate::ui::control_color(crate::ui::ControlRole::Selected))
                })
                .hover(|s| s.bg(move || crate::ui::control_color(crate::ui::ControlRole::Hover)))
                .active(|s| {
                    s.bg(move || crate::ui::control_color(crate::ui::ControlRole::Pressed))
                        .scale(move || crate::ui::effective_scale(crate::ui::PRESS_ICON_SCALE))
                })
                .transition()
                .ease_out()
                .duration(move || crate::ui::effective_duration_for(crate::ui::MotionToken::Hover))
                .focus_visible(crate::ui::focus_ring)
                .child(
                    view()
                        .size(px(20.0))
                        .items_center()
                        .justify_center()
                        .style_when(
                            || store::bookshelf_checking() && !crate::ui::is_reduced_motion(),
                            |s| s.animate_spin(),
                        )
                        .child(icons::svg_icon(icons::REFRESH, 19.0, move || {
                            if store::bookshelf_checking() {
                                nsh_base::theme().primary
                            } else {
                                text_color_role(TextRole::Primary)
                            }
                        })),
                )
                .into_element()
        } else {
            view()
                .test_id("bookshelf-check-updates")
                .child(icon_action_spinning_with_tip(
                    crate::ui::IconKind::Subtle,
                    icons::REFRESH,
                    move || Some(label()),
                    label,
                    store::bookshelf_checking,
                    store::bookshelf_checking,
                    store::check_bookshelf_updates,
                ))
                .into_element()
        }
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
            .pl(move || px(page_horizontal_padding().0))
            .pr(move || px(page_horizontal_padding().1))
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
