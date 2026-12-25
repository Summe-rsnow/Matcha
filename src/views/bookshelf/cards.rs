//! Virtualized grid cards and list rows for the Bookshelf screen (zero per-row local signals,
//! Bento 2.0 semantic roles, and §06 Shared Element `X` cover hooks).

use std::sync::Arc;

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::db::models::{BookshelfItem, ContentType, WorkViewMode};
use crate::store;
use crate::ui::{
    BorderRole, ButtonKind, ControlRole, MotionToken, RadiusTier, SurfaceRole, TextRole, action_sm,
    border_color, card_long_press_region, color, concentric_radius,
    content_type_badge_icon_only_reactive, content_type_badge_with_text_reactive, control_color,
    effective_duration_for, format_short_datetime, grid_gap, page_horizontal_padding, radius_tier,
    remote_cover_image_reactive, shared_element_slot, shared_element_transition,
    styled_context_menu, styled_menu_item, styled_menu_separator, surface_color, t,
    text_color_role, work_status_badge,
};

use super::sheets::{open_bookshelf_sheet, shelf_preview};

const BOOKSHELF_SCOPE: &str = "bookshelf";

fn shelf_keys(items: Memo<Vec<BookshelfItem>>) -> Vec<String> {
    items.with(|list| {
        list.iter()
            .map(|x| format!("{}:{}", x.content_type.key_prefix(), x.path_word))
            .collect()
    })
}

fn shelf_dup_count(items: Memo<Vec<BookshelfItem>>, ct: ContentType, pw: &str) -> usize {
    items.with(|list| {
        list.iter()
            .filter(|x| x.content_type == ct && x.path_word == pw)
            .count()
    })
}

pub(super) fn shelf_virtual_list(
    items: Memo<Vec<BookshelfItem>>,
    is_mobile: bool,
) -> impl IntoElement {
    view()
        .w_full()
        .pl(move || px(page_horizontal_padding().0))
        .pr(move || px(page_horizontal_padding().1))
        .child(
            list(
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
                    let is_lifted = move || {
                        item.with(|s| {
                            s.as_ref().is_some_and(|x| {
                                store::is_shared_cover_lifted(
                                    BOOKSHELF_SCOPE,
                                    x.content_type,
                                    &x.path_word,
                                )
                            })
                        })
                    };
                    let shared_key = move || -> Option<Arc<str>> {
                        let (ct, pw, cover) = item.with(|s| {
                            s.as_ref()
                                .map(|x| (x.content_type, x.path_word.clone(), x.cover.clone()))
                                .unwrap_or((ContentType::Manga, String::new(), String::new()))
                        });
                        if pw.is_empty() {
                            return None;
                        }
                        let dup = shelf_dup_count(items, ct, &pw);
                        store::card_shared_element_key_for_mode(
                            BOOKSHELF_SCOPE,
                            WorkViewMode::List,
                            ct,
                            &pw,
                            &cover,
                            dup,
                        )
                    };

                    let cover_w = if is_mobile { 84.0 } else { 90.0 };
                    let cover_min_h = if is_mobile { 116.0 } else { 122.0 };

                    let row_inner = card_long_press_region(
                        move || {
                            item.with(|s| s.as_ref().map(|x| x.title.clone()).unwrap_or_default())
                        },
                        move || {
                            if let Some(it) = item.get_untracked() {
                                let dup = shelf_dup_count(items, it.content_type, &it.path_word);
                                store::open_detail_from_card(
                                    shelf_preview(&it),
                                    BOOKSHELF_SCOPE,
                                    at.index(),
                                    dup,
                                );
                            }
                        },
                        move || {
                            if let Some(it) = item.get_untracked() {
                                open_bookshelf_sheet(it);
                            }
                        },
                        is_mobile,
                    )
                    .flex_1()
                    .min_w(px(0.0))
                    .flex_row()
                    .child(
                        view()
                            .w(px(cover_w))
                            .min_h(px(cover_min_h))
                            .flex_shrink_0()
                            .relative()
                            .overflow_hidden()
                            .bg(move || surface_color(SurfaceRole::Inset))
                            .child(view().absolute().inset_0().child(shared_element_slot(when(
                                move || !is_lifted(),
                                move || {
                                    view()
                                        .w_full()
                                        .h_full()
                                        .shared_element(shared_key)
                                        .shared_resize(nsh_core::SharedResize::Scale)
                                        .shared_transition(shared_element_transition)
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
                                },
                            ))))
                            .child(when(has_upd, || {
                                view()
                                    .absolute()
                                    .top(px(6.0))
                                    .right(px(6.0))
                                    .px_2()
                                    .py_0p5()
                                    .rounded(move || radius_tier(RadiusTier::Full))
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
                            .py_2p5()
                            .pl_3()
                            .pr_2p5()
                            .justify_between()
                            .gap_1p5()
                            .child(
                                view()
                                    .w_full()
                                    .flex_row()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        view()
                                            .flex_1()
                                            .min_w(px(0.0))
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
                                                .text_color(move || {
                                                    text_color_role(TextRole::Primary)
                                                }),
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
                                                .text_color(move || {
                                                    text_color_role(TextRole::Secondary)
                                                })
                                            }))
                                            .child(
                                                view()
                                                    .flex_row()
                                                    .flex_wrap()
                                                    .items_center()
                                                    .gap_1()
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
                                                        work_status_badge(move || {
                                                            SharedString::from(item.with(|s| {
                                                                s.as_ref()
                                                                    .map(|x| {
                                                                        x.status_display.clone()
                                                                    })
                                                                    .unwrap_or_default()
                                                            }))
                                                        })
                                                    })),
                                            ),
                                    )
                                    .child(view().flex_shrink_0().child(action_sm(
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
                                    ))),
                            )
                            .child(
                                view()
                                    .w_full()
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
                                        .text_color(move || text_color_role(TextRole::Secondary)),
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
                                        .text_color(move || text_color_role(TextRole::Secondary)),
                                    ),
                            ),
                    );

                    let main_slot = if is_mobile {
                        row_inner.into_element()
                    } else {
                        styled_context_menu()
                            .trigger(row_inner)
                            .child(styled_menu_item(
                                move || SharedString::from(t("ContextOpenDetail")),
                                move || {
                                    if let Some(it) = item.get_untracked() {
                                        let dup =
                                            shelf_dup_count(items, it.content_type, &it.path_word);
                                        store::open_detail_from_card(
                                            shelf_preview(&it),
                                            BOOKSHELF_SCOPE,
                                            at.index(),
                                            dup,
                                        );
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
                        .rounded(move || radius_tier(RadiusTier::Lg))
                        .border_1()
                        .border_color(move || border_color(BorderRole::Subtle))
                        .bg(move || surface_color(SurfaceRole::Raised))
                        .overflow_hidden()
                        .hover(|s| {
                            s.bg(move || control_color(ControlRole::Hover).opacity(0.24))
                                .border_color(move || border_color(BorderRole::Focus))
                        })
                        .transition_colors()
                        .duration(move || effective_duration_for(MotionToken::Hover))
                        .child(view().flex_1().min_w(px(0.0)).child(main_slot))
                },
            )
            .key("bookshelf-list")
            .keys(move || shelf_keys(items))
            .row_gap(px(10.0))
            .estimated_item_size(px(126.0))
            .on_viewable_items_change(|v: &ViewableItems| {
                store::set_scope_viewable_range(BOOKSHELF_SCOPE, v.viewable);
            })
            .viewport(ListViewport::Parent),
        )
}

pub(super) fn shelf_virtual_grid(
    items: Memo<Vec<BookshelfItem>>,
    card_w: Signal<f32>,
    cols: u32,
    is_mobile: bool,
) -> impl IntoElement {
    let gap = grid_gap();
    view()
        .w_full()
        .pl(move || px(page_horizontal_padding().0))
        .pr(move || px(page_horizontal_padding().1))
        .child(
            list(
                move || items.with(Vec::len),
                move |at| {
                    // Zero per-row local signals: derive everything from `items` at `at.index()`.
                    let item = computed(move || items.with(|list| list.get(at.index()).cloned()));
                    let has_upd = move || item.with(|s| s.as_ref().is_some_and(|x| x.has_update));
                    let is_lifted = move || {
                        item.with(|s| {
                            s.as_ref().is_some_and(|x| {
                                store::is_shared_cover_lifted(
                                    BOOKSHELF_SCOPE,
                                    x.content_type,
                                    &x.path_word,
                                )
                            })
                        })
                    };
                    let shared_key = move || -> Option<Arc<str>> {
                        let (ct, pw, cover) = item.with(|s| {
                            s.as_ref()
                                .map(|x| (x.content_type, x.path_word.clone(), x.cover.clone()))
                                .unwrap_or((ContentType::Manga, String::new(), String::new()))
                        });
                        if pw.is_empty() {
                            return None;
                        }
                        let dup = shelf_dup_count(items, ct, &pw);
                        store::card_shared_element_key_for_mode(
                            BOOKSHELF_SCOPE,
                            WorkViewMode::Grid,
                            ct,
                            &pw,
                            &cover,
                            dup,
                        )
                    };
                    let cover_radius =
                        move || px(concentric_radius(theme().radius.0 * 1.5, 1.0).max(4.0));

                    let card_body = view()
                        .w_full()
                        .rounded(move || radius_tier(RadiusTier::Lg))
                        .border_1()
                        .border_color(move || border_color(BorderRole::Subtle))
                        .bg(move || surface_color(SurfaceRole::Raised))
                        .overflow_hidden()
                        .hover(|s| {
                            s.bg(move || control_color(ControlRole::Hover).opacity(0.28))
                                .border_color(move || border_color(BorderRole::Focus))
                        })
                        .transition_colors()
                        .duration(move || effective_duration_for(MotionToken::Hover))
                        .child(
                            card_long_press_region(
                                move || {
                                    item.with(|s| {
                                        s.as_ref().map(|x| x.title.clone()).unwrap_or_default()
                                    })
                                },
                                move || {
                                    if let Some(it) = item.get_untracked() {
                                        let dup =
                                            shelf_dup_count(items, it.content_type, &it.path_word);
                                        store::open_detail_from_card(
                                            shelf_preview(&it),
                                            BOOKSHELF_SCOPE,
                                            at.index(),
                                            dup,
                                        );
                                    }
                                },
                                move || {
                                    if let Some(it) = item.get_untracked() {
                                        open_bookshelf_sheet(it);
                                    }
                                },
                                is_mobile,
                            )
                            .w_full()
                            .child(
                                view()
                                    .w_full()
                                    .h(move || px((card_w.get() * 1.32).round()))
                                    .relative()
                                    .bg(move || surface_color(SurfaceRole::Inset))
                                    .child(shared_element_slot(when(
                                        move || !is_lifted(),
                                        move || {
                                            view()
                                                .w_full()
                                                .h_full()
                                                .rounded_t(cover_radius)
                                                .overflow_hidden()
                                                .shared_element(shared_key)
                                                .shared_resize(nsh_core::SharedResize::Scale)
                                                .shared_transition(shared_element_transition)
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
                                        },
                                    )))
                                    .child(when(has_upd, || {
                                        view()
                                            .absolute()
                                            .top(px(6.0))
                                            .right(px(6.0))
                                            .px_2()
                                            .py_0p5()
                                            .rounded(move || radius_tier(RadiusTier::Full))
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
                                    .child(view().absolute().bottom(px(6.0)).right(px(6.0)).child(
                                        content_type_badge_icon_only_reactive(move || {
                                            item.with(|s| {
                                                s.as_ref()
                                                    .map_or(ContentType::Manga, |x| x.content_type)
                                            })
                                        }),
                                    )),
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
                                            .text_color(move || text_color_role(TextRole::Primary)),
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
                                            .text_color(move || {
                                                text_color_role(TextRole::Secondary)
                                            }),
                                        ),
                                ),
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
                                        let dup =
                                            shelf_dup_count(items, it.content_type, &it.path_word);
                                        store::open_detail_from_card(
                                            shelf_preview(&it),
                                            BOOKSHELF_SCOPE,
                                            at.index(),
                                            dup,
                                        );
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
            .on_viewable_items_change(|v: &ViewableItems| {
                store::set_scope_viewable_range(BOOKSHELF_SCOPE, v.viewable);
            })
            .viewport(ListViewport::Parent),
        )
}
