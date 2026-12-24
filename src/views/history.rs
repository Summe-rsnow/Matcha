//! Reading History screen (virtualized `list()` with zero per-row signals and Bento 2.0 roles).

use nsh_core::prelude::*;

use crate::db::models::{ContentType, WorkSummary};
use crate::store;
use crate::ui::{
    BorderRole, ButtonKind, ControlRole, MotionToken, RadiusTier, SurfaceRole, TextRole, action_sm,
    border_color, bottom_scroll_clearance, content_type_badge_icon_only_reactive, control_color,
    effective_duration_for, empty_state, metrics, page_horizontal_padding, radius_tier,
    remote_cover_image_reactive, screen_toolbar, surface_color, t, text_color_role,
};

pub fn history_screen() -> impl IntoElement {
    let scroll_ref = element_ref();
    let restored = stored(false);
    let m = metrics();
    let history_items = computed(store::history);

    let mut page = view()
        .flex_1()
        .h_full()
        .pt(px(if m.is_mobile { 10.0 } else { m.page_padding }))
        .gap_3();

    if m.is_mobile {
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
                    .child(action_sm(
                        ButtonKind::Destructive,
                        move || SharedString::from(t("HistoryClear")),
                        store::clear_all_history,
                    ))
            },
        ));
    } else {
        page = page.child(screen_toolbar(
            text(move || t("HistoryTitle"))
                .role(AccessibilityRole::Header)
                .text_lg()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || text_color_role(TextRole::Primary)),
            action_sm(
                ButtonKind::Destructive,
                move || SharedString::from(t("HistoryClear")),
                store::clear_all_history,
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
                when(move || history_items.with(Vec::is_empty), move || {
                    view()
                        .pl(move || px(page_horizontal_padding().0))
                        .pr(move || px(page_horizontal_padding().1))
                        .py_12()
                        .pb(move || px(bottom_scroll_clearance()))
                        .child(empty_state(
                            move || SharedString::from(t("HistoryEmpty")),
                            || SharedString::from(""),
                        ))
                })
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
                                    view()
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
                                        .duration(move || {
                                            effective_duration_for(MotionToken::Hover)
                                        })
                                        .child(
                                            view()
                                                .flex_row()
                                                .items_center()
                                                .gap_3()
                                                .flex_1()
                                                .min_w(px(0.0))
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
                                                                    content_type_badge_icon_only_reactive(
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
                                                            .number_of_lines(1)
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
                                                                        .map(|x| {
                                                                            x.chapter_name.clone()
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
                                        )
                                        .child(view().flex_shrink_0().child(action_sm(
                                            ButtonKind::Primary,
                                            move || SharedString::from(t("ContinueReading")),
                                            move || {
                                                if let Some(it) = item.get_untracked() {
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
                                            },
                                        )))
                                },
                            )
                            .key("history-list")
                            .keys(move || {
                                history_items.with(|l| {
                                    l.iter()
                                        .map(|x| {
                                            format!("{}:{}", x.content_type.key_prefix(), x.path_word)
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
