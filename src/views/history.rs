//! Reading History screen (virtualized `list()` with zero per-row signals and Bento 2.0 roles).

use nsh_base::{button as base_button, theme};
use nsh_core::prelude::*;

use crate::db::models::{ContentType, HistoryItem, WorkSummary};
use crate::store;
use crate::ui::{
    ActionSheetItem, ActionSheetTone, BorderRole, ButtonKind, ControlRole, MotionToken,
    PRESS_ICON_SCALE, RadiusTier, SurfaceRole, TextRole, border_color, bottom_scroll_clearance,
    card_long_press_region, content_type_badge_icon_only_sm_reactive, control_color,
    effective_duration_for, effective_scale, empty_state, focus_ring, hint_tooltip, icons, metrics,
    page_horizontal_padding, radius_tier, remote_cover_image_reactive, screen_toolbar,
    styled_context_menu, styled_menu_item, styled_menu_separator, surface_color, t,
    text_color_role, tf,
};

fn confirm_clear_history() {
    store::open_confirm_dialog(
        t("HistoryClearConfirmTitle"),
        t("HistoryClearConfirmDesc"),
        t("HistoryClear"),
        ButtonKind::Destructive,
        true,
        store::clear_all_history,
    );
}

fn confirm_delete_history_entry(ct: ContentType, path_word: String, title: String) {
    store::open_confirm_dialog(
        t("HistoryDeleteConfirmTitle"),
        tf("HistoryDeleteConfirmDesc", &[("title", &title)]),
        t("HistoryDeleteEntry"),
        ButtonKind::Destructive,
        true,
        move || store::remove_history_entry(ct, &path_word),
    );
}

fn open_history_detail(it: HistoryItem) {
    let preview = WorkSummary {
        content_type: it.content_type,
        path_word: it.path_word,
        title: it.title,
        cover: it.cover,
        last_chapter_id: Some(it.chapter_id),
        last_chapter_name: Some(it.chapter_name),
        ..Default::default()
    };
    store::open_detail_with_preview(preview);
}

fn open_history_action_sheet(it: HistoryItem) {
    let title = it.title.clone();
    let sub = if it.chapter_name.is_empty() {
        None
    } else {
        Some(SharedString::from(it.chapter_name.clone()))
    };
    store::open_action_sheet(title, sub, move || {
        let it_detail = it.clone();
        let ct = it.content_type;
        let pw = it.path_word.clone();
        let title_del = it.title.clone();
        vec![
            ActionSheetItem::new(t("ContextOpenDetail"), move || {
                open_history_detail(it_detail.clone());
            })
            .with_icon(icons::BOOK_OPEN),
            ActionSheetItem::new(t("HistoryDeleteEntry"), move || {
                confirm_delete_history_entry(ct, pw.clone(), title_del.clone());
            })
            .with_icon(icons::TRASH)
            .with_tone(ActionSheetTone::Destructive),
        ]
    });
}

fn clear_history_icon_button(is_mobile: bool) -> impl IntoElement {
    let sz = if is_mobile { 48.0 } else { 32.0 };
    let icon_sz = if is_mobile { 19.0 } else { 15.0 };
    base_button()
        .test_id("history-clear-button")
        .on_press(confirm_clear_history)
        .accessibility_label(move || Some(SharedString::from(t("HistoryClear"))))
        .tooltip(hint_tooltip(move || SharedString::from(t("HistoryClear"))))
        .w(px(sz))
        .h(px(sz))
        .flex_shrink_0()
        .rounded(move || radius_tier(RadiusTier::Full))
        .items_center()
        .justify_center()
        .hover(|s| s.bg(move || control_color(ControlRole::Hover)))
        .active(|s| {
            s.bg(move || control_color(ControlRole::Pressed))
                .scale(move || effective_scale(PRESS_ICON_SCALE))
        })
        .transition()
        .ease_out()
        .duration(move || effective_duration_for(MotionToken::Hover))
        .focus_visible(focus_ring)
        .child(icons::svg_icon(icons::TRASH, icon_sz, move || {
            theme().destructive
        }))
}

pub fn history_screen() -> impl IntoElement {
    let scroll_ref = element_ref();
    let restored = stored(false);
    let m = metrics();
    let is_mobile = m.is_mobile;
    let history_items = computed(store::history);

    let mut page = view()
        .flex_1()
        .h_full()
        .pt(px(if is_mobile { 10.0 } else { m.page_padding }))
        .gap_3();

    if is_mobile {
        page = page.child(when(
            move || history_items.with(|l| !l.is_empty()),
            move || {
                view()
                    .w_full()
                    .pl(move || px(page_horizontal_padding().0))
                    .pr(move || px(page_horizontal_padding().1))
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        text(move || {
                            format!("{} ({})", t("HistoryTitle"), history_items.with(Vec::len))
                        })
                        .text_xs()
                        .tabular_nums()
                        .text_color(move || text_color_role(TextRole::Secondary)),
                    )
                    .child(clear_history_icon_button(true))
            },
        ));
    } else {
        page = page.child(screen_toolbar(
            text(move || t("HistoryTitle"))
                .role(AccessibilityRole::Header)
                .text_lg()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || text_color_role(TextRole::Primary)),
            when(
                move || history_items.with(|l| !l.is_empty()),
                || clear_history_icon_button(false),
            ),
            true,
        ));
    }

    page.child(
        scroll()
            .element_ref(&scroll_ref)
            .flex_1()
            .on_scroll(|e: &ScrollEvent| store::set_scroll_offset("history", e.offset.y.0))
            .on_layout(move |_: &Bounds<Points>| {
                if !restored.get() {
                    restored.replace(true);
                    let y = store::scroll_offset("history");
                    if y > 0.5 {
                        scroll_ref.scroll_to(point(px(0.0), px(y)), false);
                    }
                }
            })
            .child(
                when(
                    move || history_items.with(Vec::is_empty),
                    move || {
                        view()
                            .pl(move || px(page_horizontal_padding().0))
                            .pr(move || px(page_horizontal_padding().1))
                            .py_12()
                            .pb(move || px(bottom_scroll_clearance()))
                            .child(empty_state(
                                move || SharedString::from(t("HistoryEmpty")),
                                || SharedString::from(""),
                            ))
                    },
                )
                .otherwise(move || {
                    view()
                        .w_full()
                        .pl(move || px(page_horizontal_padding().0))
                        .pr(move || px(page_horizontal_padding().1))
                        .pb(move || px(bottom_scroll_clearance()))
                        .child(
                            list(
                                move || history_items.with(Vec::len),
                                move |at| {
                                    // Zero per-row signals: derive everything from `history_items`.
                                    let item = computed(move || {
                                        history_items.with(|l| l.get(at.index()).cloned())
                                    });

                                    let row_body = card_long_press_region(
                                        move || {
                                            item.with(|s| {
                                                s.as_ref()
                                                    .map(|x| x.title.clone())
                                                    .unwrap_or_default()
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
                                        move || {
                                            if let Some(it) = item.get_untracked() {
                                                open_history_action_sheet(it);
                                            }
                                        },
                                        is_mobile,
                                    )
                                    .w_full()
                                    .p_3()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap_3()
                                    .rounded(move || radius_tier(RadiusTier::Lg))
                                    .border_1()
                                    .border_color(move || border_color(BorderRole::Subtle))
                                    .bg(move || surface_color(SurfaceRole::Raised))
                                    .hover(|s| {
                                        s.bg(move || {
                                            control_color(ControlRole::Hover).opacity(0.24)
                                        })
                                        .border_color(move || border_color(BorderRole::Focus))
                                    })
                                    .transition_colors()
                                    .duration(move || effective_duration_for(MotionToken::Hover))
                                    .child(
                                        view()
                                            .w(px(46.0))
                                            .h(px(62.0))
                                            .flex_shrink_0()
                                            .relative()
                                            .rounded(move || radius_tier(RadiusTier::Sm))
                                            .overflow_hidden()
                                            .bg(move || surface_color(SurfaceRole::Inset))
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
                                            .child(
                                                view()
                                                    .test_id("history-type-badge")
                                                    .absolute()
                                                    .bottom(px(3.0))
                                                    .right(px(3.0))
                                                    .child(
                                                        content_type_badge_icon_only_sm_reactive(
                                                            move || {
                                                                item.with(|s| {
                                                                    s.as_ref().map_or(
                                                                        ContentType::Manga,
                                                                        |x| x.content_type,
                                                                    )
                                                                })
                                                            },
                                                        ),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        view()
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .overflow_hidden()
                                            .gap_1()
                                            .child(
                                                text(move || {
                                                    item.with(|s| {
                                                        s.as_ref()
                                                            .map(|x| x.title.clone())
                                                            .unwrap_or_default()
                                                    })
                                                })
                                                .w_full()
                                                .min_w(px(0.0))
                                                .number_of_lines(1)
                                                .truncate()
                                                .text_sm()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(move || {
                                                    text_color_role(TextRole::Primary)
                                                }),
                                            )
                                            .child(
                                                text(move || {
                                                    item.with(|s| {
                                                        s.as_ref()
                                                            .map(|x| x.chapter_name.clone())
                                                            .unwrap_or_default()
                                                    })
                                                })
                                                .w_full()
                                                .min_w(px(0.0))
                                                .number_of_lines(1)
                                                .truncate()
                                                .text_xs()
                                                .text_color(move || {
                                                    text_color_role(TextRole::Secondary)
                                                }),
                                            ),
                                    )
                                    .child(
                                        view()
                                            .flex_shrink_0()
                                            .flex_row()
                                            .items_center()
                                            .gap_1()
                                            .child(icons::svg_icon(icons::PLAY, 14.0, move || {
                                                theme().primary
                                            }))
                                            .child(icons::svg_icon(
                                                icons::CHEVRON_RIGHT,
                                                16.0,
                                                move || text_color_role(TextRole::Secondary),
                                            )),
                                    );

                                    if is_mobile {
                                        row_body.into_element()
                                    } else {
                                        styled_context_menu()
                                            .trigger(row_body)
                                            .child(styled_menu_item(
                                                move || SharedString::from(t("ContextOpenDetail")),
                                                move || {
                                                    if let Some(it) = item.get_untracked() {
                                                        open_history_detail(it);
                                                    }
                                                },
                                            ))
                                            .child(styled_menu_separator())
                                            .child(styled_menu_item(
                                                move || SharedString::from(t("HistoryDeleteEntry")),
                                                move || {
                                                    if let Some(it) = item.get_untracked() {
                                                        confirm_delete_history_entry(
                                                            it.content_type,
                                                            it.path_word,
                                                            it.title,
                                                        );
                                                    }
                                                },
                                            ))
                                            .into_element()
                                    }
                                },
                            )
                            .key("history-list")
                            .keys(move || {
                                history_items.with(|l| {
                                    l.iter()
                                        .map(|x| {
                                            format!(
                                                "{}:{}",
                                                x.content_type.key_prefix(),
                                                x.path_word
                                            )
                                        })
                                        .collect::<Vec<String>>()
                                })
                            })
                            .row_gap(px(10.0))
                            .estimated_item_size(px(86.0))
                            .viewport(ListViewport::Parent),
                        )
                }),
            ),
    )
}
