//! Reading History screen.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::store;
use crate::ui::{
    action_sm, card, empty_state, remote_cover_image, status_badge, t, ButtonKind, ValueTone,
};

pub fn history_screen() -> impl IntoElement {
    let scroll_ref = element_ref();
    let restored = stored(false);

    let is_mobile = bento::shell::is_mobile_platform();
    let pad = if is_mobile { 12.0_f32 } else { 20.0_f32 };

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
                .child(
                    text(move || t("HistoryTitle"))
                        .role(AccessibilityRole::Header)
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
                .child(action_sm(
                    ButtonKind::Destructive,
                    move || SharedString::from(t("HistoryClear")),
                    store::clear_all_history,
                )),
        )
        .child(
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
                    .px(px(pad))
                    .py_12()
                    .child(empty_state(
                        move || SharedString::from(t("HistoryEmpty")),
                        || SharedString::from(""),
                    ))
                    .into_element();
            }
            let mut col = view().w_full().px(px(pad)).gap_2p5().pb_6();
            for item in list {
                let ct = item.content_type;
                let pw = item.path_word.clone();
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
                                        .child(remote_cover_image(item.cover, ResizeMode::Cover)),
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
                                                        .text_color(move || theme().foreground),
                                                )
                                                .child(
                                                    view().flex_shrink_0().child(status_badge(
                                                        move || {
                                                            SharedString::from(
                                                                if ct == crate::db::models::ContentType::Novel {
                                                                    t("TypeNovel")
                                                                } else {
                                                                    t("TypeManga")
                                                                },
                                                            )
                                                        },
                                                        ValueTone::Neutral,
                                                    )),
                                                ),
                                        )
                                        .child(
                                            text(ch_name)
                                                .number_of_lines(1)
                                                .text_xs()
                                                .text_color(move || theme().muted_foreground),
                                        ),
                                ),
                        )
                        .child(view().flex_shrink_0().child(action_sm(
                            ButtonKind::Primary,
                            move || SharedString::from(t("ContinueReading")),
                            move || store::open_detail(ct, pw.clone()),
                        ))),
                );
            }
            col.into_element()
        })))
}
