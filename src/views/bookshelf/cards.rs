//! Virtualized grid cards and list rows for the Bookshelf screen (zero per-row local signals).

use nsh_base::{button as base_button, theme};
use nsh_core::prelude::*;

use crate::db::models::{BookshelfItem, ContentType};
use crate::store;
use crate::ui::{
    action_sm, color, content_type_badge_icon_only_reactive, content_type_badge_with_text_reactive,
    focus_ring, format_short_datetime, grid_gap, icons, page_horizontal_padding,
    remote_cover_image_reactive, status_badge, styled_context_menu, styled_menu_item,
    styled_menu_separator, t, ButtonKind, ValueTone, MOTION_INSTANT_MS,
};

use super::sheets::{open_bookshelf_sheet, shelf_preview};

fn shelf_keys(items: Memo<Vec<BookshelfItem>>) -> Vec<String> {
    items.with(|list| {
        list.iter()
            .map(|x| format!("{}:{}", x.content_type.key_prefix(), x.path_word))
            .collect()
    })
}

pub(super) fn shelf_virtual_list(
    items: Memo<Vec<BookshelfItem>>,
    is_mobile: bool,
) -> impl IntoElement {
    let (pl, pr) = page_horizontal_padding();
    view().w_full().pl(px(pl)).pr(px(pr)).child(
        virtual_list(
            move || items.with(Vec::len),
            move |at| {
                // Zero per-row local signals: derive everything from `items` at `at.index()`.
                let item = computed(move || items.with(|list| list.get(at.index()).cloned()));
                let has_upd = move || item.with(|s| s.as_ref().is_some_and(|x| x.has_update));
                let has_authors =
                    move || item.with(|s| s.as_ref().is_some_and(|x| !x.authors.is_empty()));
                let has_status = move || {
                    item.with(|s| s.as_ref().is_some_and(|x| !x.status_display.is_empty()))
                };

                let left_area = base_button()
                    .on_press(move || {
                        if let Some(it) = item.get_untracked() {
                            store::open_detail_with_preview(shelf_preview(&it));
                        }
                    })
                    .accessibility_label(move || {
                        SharedString::from(
                            item.with(|s| s.as_ref().map(|x| x.title.clone()).unwrap_or_default()),
                        )
                    })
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
                            .child(remote_cover_image_reactive(
                                move || {
                                    item.with(|s| {
                                        s.as_ref().map(|x| x.cover.clone()).unwrap_or_default()
                                    })
                                },
                                ResizeMode::Cover,
                            ))
                            .child(when(has_upd, || {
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
                                        text(move || {
                                            item.with(|s| {
                                                s.as_ref()
                                                    .map(|x| x.title.clone())
                                                    .unwrap_or_default()
                                            })
                                        })
                                        .number_of_lines(2)
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(move || theme().foreground),
                                    )
                                    .child(when(has_authors, move || {
                                        text(move || {
                                            item.with(|s| {
                                                s.as_ref()
                                                    .map(|x| x.authors.join(" / "))
                                                    .unwrap_or_default()
                                            })
                                        })
                                        .number_of_lines(1)
                                        .text_xs()
                                        .text_color(move || theme().muted_foreground)
                                    }))
                                    .child(
                                        view()
                                            .flex_row()
                                            .flex_wrap()
                                            .items_center()
                                            .gap_1p5()
                                            .child(content_type_badge_with_text_reactive(
                                                move || {
                                                    item.with(|s| {
                                                        s.as_ref().map_or(
                                                            ContentType::Manga,
                                                            |x| x.content_type,
                                                        )
                                                    })
                                                },
                                            ))
                                            .child(when(has_status, move || {
                                                status_badge(
                                                    move || {
                                                        SharedString::from(item.with(|s| {
                                                            s.as_ref()
                                                                .map(|x| x.status_display.clone())
                                                                .unwrap_or_default()
                                                        }))
                                                    },
                                                    ValueTone::Ok,
                                                )
                                            })),
                                    ),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        text(move || {
                                            item.with(|s| {
                                                s.as_ref()
                                                    .map(|x| {
                                                        x.last_known_chapter_name
                                                            .clone()
                                                            .unwrap_or_else(|| {
                                                                x.status_display.clone()
                                                            })
                                                    })
                                                    .unwrap_or_default()
                                            })
                                        })
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .number_of_lines(1)
                                        .text_xs()
                                        .text_color(move || theme().muted_foreground),
                                    )
                                    .child(
                                        text(move || {
                                            item.with(|s| {
                                                s.as_ref()
                                                    .map(|x| format_short_datetime(&x.added_at))
                                                    .unwrap_or_default()
                                            })
                                        })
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
                            move || {
                                if let Some(it) = item.get_untracked() {
                                    store::open_detail_with_preview(shelf_preview(&it));
                                }
                            },
                        ))
                        .child(styled_menu_separator())
                        .child(styled_menu_item(
                            move || SharedString::from(t("BookshelfRemove")),
                            move || {
                                if let Some(it) = item.get_untracked() {
                                    store::remove_from_bookshelf(it.content_type, it.path_word);
                                }
                            },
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
                                    let has_hist = item.with(|s| {
                                        s.as_ref().is_some_and(|x| {
                                            store::history_for(x.content_type, &x.path_word)
                                                .is_some()
                                        })
                                    });
                                    SharedString::from(if has_hist {
                                        t("ContinueReading")
                                    } else {
                                        t("StartReading")
                                    })
                                },
                                move || {
                                    if let Some(it) = item.get_untracked() {
                                        store::quick_continue_reading(
                                            it.content_type,
                                            it.path_word,
                                            it.title,
                                            it.cover,
                                        );
                                    }
                                },
                            ))
                            .child(when(
                                move || is_mobile,
                                move || {
                                    base_button()
                                        .on_press(move || {
                                            if let Some(it) = item.get_untracked() {
                                                open_bookshelf_sheet(it);
                                            }
                                        })
                                        .accessibility_label(t("MoreActions"))
                                        .w(px(34.0))
                                        .h(px(34.0))
                                        .rounded_full()
                                        .items_center()
                                        .justify_center()
                                        .active(|s| s.bg(move || theme().accent))
                                        .child(icons::svg_icon(
                                            icons::MORE_HORIZONTAL,
                                            16.0,
                                            move || theme().muted_foreground,
                                        ))
                                },
                            )),
                    )
            },
        )
        .key("bookshelf-list")
        .keys(move || shelf_keys(items))
        .row_gap(px(10.0))
        .estimated_item_size(px(124.0))
        .viewport(ListViewport::Parent),
    )
}

pub(super) fn shelf_virtual_grid(
    items: Memo<Vec<BookshelfItem>>,
    card_w: Signal<f32>,
    cols: u32,
    is_mobile: bool,
) -> impl IntoElement {
    let (pl, pr) = page_horizontal_padding();
    let gap = grid_gap();
    view().w_full().pl(px(pl)).pr(px(pr)).child(
        virtual_list(
            move || items.with(Vec::len),
            move |at| {
                // Zero per-row local signals: derive everything from `items` at `at.index()`.
                let item = computed(move || items.with(|list| list.get(at.index()).cloned()));
                let has_upd = move || item.with(|s| s.as_ref().is_some_and(|x| x.has_update));

                let card_body = view()
                    .w_full()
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
                            .on_press(move || {
                                if let Some(it) = item.get_untracked() {
                                    store::open_detail_with_preview(shelf_preview(&it));
                                }
                            })
                            .accessibility_label(move || {
                                SharedString::from(item.with(|s| {
                                    s.as_ref().map(|x| x.title.clone()).unwrap_or_default()
                                }))
                            })
                            .w_full()
                            .focus_visible(focus_ring)
                            .child(
                                view()
                                    .w_full()
                                    .h(move || px((card_w.get() * 1.32).round()))
                                    .relative()
                                    .child(remote_cover_image_reactive(
                                        move || {
                                            item.with(|s| {
                                                s.as_ref()
                                                    .map(|x| x.cover.clone())
                                                    .unwrap_or_default()
                                            })
                                        },
                                        ResizeMode::Cover,
                                    ))
                                    .child(when(has_upd, || {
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
                                            .child(content_type_badge_icon_only_reactive(
                                                move || {
                                                    item.with(|s| {
                                                        s.as_ref().map_or(
                                                            ContentType::Manga,
                                                            |x| x.content_type,
                                                        )
                                                    })
                                                },
                                            )),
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
                                        text(move || {
                                            item.with(|s| {
                                                s.as_ref()
                                                    .map(|x| x.title.clone())
                                                    .unwrap_or_default()
                                            })
                                        })
                                        .number_of_lines(1)
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(move || theme().foreground),
                                    )
                                    .child(
                                        text(move || {
                                            item.with(|s| {
                                                s.as_ref()
                                                    .map(|x| {
                                                        x.last_known_chapter_name
                                                            .clone()
                                                            .unwrap_or_else(|| {
                                                                x.status_display.clone()
                                                            })
                                                    })
                                                    .unwrap_or_default()
                                            })
                                        })
                                        .number_of_lines(1)
                                        .text_xs()
                                        .text_color(move || theme().muted_foreground),
                                    ),
                            )
                            .child(when(
                                move || is_mobile,
                                move || {
                                    base_button()
                                        .on_press(move || {
                                            if let Some(it) = item.get_untracked() {
                                                open_bookshelf_sheet(it);
                                            }
                                        })
                                        .accessibility_label(t("MoreActions"))
                                        .w(px(28.0))
                                        .h(px(28.0))
                                        .flex_shrink_0()
                                        .rounded_full()
                                        .items_center()
                                        .justify_center()
                                        .active(|s| s.bg(move || theme().accent))
                                        .child(icons::svg_icon(
                                            icons::MORE_HORIZONTAL,
                                            15.0,
                                            move || theme().muted_foreground,
                                        ))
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
                            move || {
                                if let Some(it) = item.get_untracked() {
                                    store::open_detail_with_preview(shelf_preview(&it));
                                }
                            },
                        ))
                        .child(styled_menu_separator())
                        .child(styled_menu_item(
                            move || SharedString::from(t("BookshelfRemove")),
                            move || {
                                if let Some(it) = item.get_untracked() {
                                    store::remove_from_bookshelf(it.content_type, it.path_word);
                                }
                            },
                        ))
                        .into_element()
                }
            },
        )
        .key(format!("bookshelf-grid-{cols}"))
        .keys(move || shelf_keys(items))
        .columns(cols)
        .column_gap(px(gap))
        .row_gap(px(gap))
        .estimated_item_size(px(if is_mobile { 208.0 } else { 286.0 }))
        .viewport(ListViewport::Parent),
    )
}
