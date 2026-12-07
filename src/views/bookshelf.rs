//! Local Bookshelf screen with Comic/Novel filter and one-click Update Checker (red dot badges).

use nsh_base::{button as base_button, theme};
use nsh_core::prelude::*;

use crate::db::models::ContentType;
use crate::store::{self, ShelfFilter};
use crate::ui::{
    action_busy, action_sm, color, compute_card_width, content_type_badge_icon_only, empty_state,
    filter_chip, focus_ring, remote_cover_image, status_badge, styled_context_menu,
    styled_menu_item, styled_menu_separator, t, ButtonKind, ValueTone, MOTION_INSTANT_MS,
};

pub fn bookshelf_screen() -> impl IntoElement {
    let card_w = signal(168.0_f32);
    let scroll_ref = element_ref();
    let restored = stored(false);

    view()
        .flex_1()
        .h_full()
        .p_5()
        .gap_3()
        .child(
            view()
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
        )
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
        .child(
            scroll()
                .element_ref(&scroll_ref)
                .flex_1()
                .on_scroll(|e: &ScrollEvent| store::set_scroll_offset("bookshelf", e.offset.y.0))
                .on_layout(move |b: &Bounds<Points>| {
                    let next = compute_card_width(b.size.width.0);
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

                    let mut grid = view().w_full().flex_row().flex_wrap().gap_3().pb_6();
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
