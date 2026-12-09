//! Reading History screen.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::db::models::{ContentType, WorkSummary};
use crate::store;
use crate::ui::{
    action_sm, bottom_scroll_clearance, card, empty_state, metrics, page_horizontal_padding,
    remote_cover_image, screen_toolbar, status_badge, t, ButtonKind, ValueTone,
};

pub fn history_screen() -> impl IntoElement {
    let scroll_ref = element_ref();
    let restored = stored(false);
    let m = metrics();
    let (pad_l, pad_r) = page_horizontal_padding();

    let mut page = view()
        .flex_1()
        .h_full()
        .pt(px(if m.is_mobile { 10.0 } else { m.page_padding }))
        .gap_3();

    if m.is_mobile {
        page = page.child(when(
            || !store::history().is_empty(),
            move || {
                view()
                    .w_full()
                    .pl(px(pad_l))
                    .pr(px(pad_r))
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        text(move || format!("{} ({})", t("HistoryTitle"), store::history().len()))
                            .text_xs()
                            .tabular_nums()
                            .text_color(move || theme().muted_foreground),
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
                .text_color(move || theme().foreground),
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
                .child(dynamic(move || {
                    let list = store::history();
                    if list.is_empty() {
                        return view()
                            .pl(px(pad_l))
                            .pr(px(pad_r))
                            .py_12()
                            .pb(move || px(bottom_scroll_clearance()))
                            .child(empty_state(
                                move || SharedString::from(t("HistoryEmpty")),
                                || SharedString::from(""),
                            ))
                            .into_element();
                    }
                    let mut col = view()
                        .w_full()
                        .pl(px(pad_l))
                        .pr(px(pad_r))
                        .gap_2p5()
                        .pb(move || px(bottom_scroll_clearance()));
                    for item in list {
                        let ct = item.content_type;
                        let preview = WorkSummary {
                            content_type: item.content_type,
                            path_word: item.path_word.clone(),
                            title: item.title.clone(),
                            cover: item.cover.clone(),
                            last_chapter_id: Some(item.chapter_id.clone()),
                            last_chapter_name: Some(item.chapter_name.clone()),
                            ..Default::default()
                        };
                        let ch_name = item.chapter_name.clone();
                        col = col.child(
                            card()
                                .p_3()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap_3()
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
                                                .rounded(px(6.0))
                                                .overflow_hidden()
                                                .child(remote_cover_image(
                                                    item.cover,
                                                    ResizeMode::Cover,
                                                )),
                                        )
                                        .child(
                                            view()
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .overflow_hidden()
                                                .gap_1()
                                                .child(
                                                    view()
                                                        .flex_row()
                                                        .items_center()
                                                        .gap_1p5()
                                                        .min_w(px(0.0))
                                                        .child(
                                                            text(item.title)
                                                                .flex_1()
                                                                .min_w(px(0.0))
                                                                .number_of_lines(1)
                                                                .text_sm()
                                                                .font_weight(FontWeight::SEMIBOLD)
                                                                .text_color(move || {
                                                                    theme().foreground
                                                                }),
                                                        )
                                                        .child(
                                                            view().flex_shrink_0().child(
                                                                status_badge(
                                                                    move || {
                                                                        SharedString::from(
                                                                            if ct
                                                                                == ContentType::Novel
                                                                            {
                                                                                t("TypeNovel")
                                                                            } else {
                                                                                t("TypeManga")
                                                                            },
                                                                        )
                                                                    },
                                                                    ValueTone::Neutral,
                                                                ),
                                                            ),
                                                        ),
                                                )
                                                .child(
                                                    text(ch_name)
                                                        .number_of_lines(1)
                                                        .text_xs()
                                                        .text_color(move || {
                                                            theme().muted_foreground
                                                        }),
                                                ),
                                        ),
                                )
                                .child(view().flex_shrink_0().child(action_sm(
                                    ButtonKind::Primary,
                                    move || SharedString::from(t("ContinueReading")),
                                    move || store::open_detail_with_preview(preview.clone()),
                                ))),
                        );
                    }
                    col.into_element()
                })),
        )
}
