//! Online Discover Home screen: editorial banners & recommendation sections.

use nsh_base::{button as base_button, theme};
use nsh_core::prelude::*;

use crate::store;
use crate::ui::{
    action, action_sm, color, focus_ring, icons, remote_cover_image, status_badge, t, work_card,
    ButtonKind, ValueTone,
};

pub fn discover_screen() -> impl IntoElement {
    view()
        .flex_1()
        .h_full()
        .p_5()
        .gap_4()
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            text(move || t("NavDiscover"))
                                .role(AccessibilityRole::Header)
                                .text_lg()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(status_badge(
                            move || {
                                SharedString::from(match store::content_type() {
                                    crate::db::models::ContentType::Manga => t("TypeManga"),
                                    crate::db::models::ContentType::Novel => t("TypeNovel"),
                                })
                            },
                            ValueTone::Info,
                        )),
                )
                .child(action_sm(
                    ButtonKind::Secondary,
                    move || SharedString::from(t("Refresh")),
                    store::load_discover,
                )),
        )
        .child(
            when(
                move || store::discover_loading() && store::discover_feed().is_none(),
                || {
                    view()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .child(
                            text(move || t("Loading"))
                                .text_sm()
                                .text_color(move || theme().muted_foreground),
                        )
                },
            )
            .otherwise(|| {
                when(
                    move || store::discover_error().is_some() && store::discover_feed().is_none(),
                    || {
                        view()
                            .flex_1()
                            .items_center()
                            .justify_center()
                            .gap_3()
                            .child(
                                text(move || store::discover_error().unwrap_or_default())
                                    .text_sm()
                                    .text_color(move || theme().destructive),
                            )
                            .child(action(
                                ButtonKind::Primary,
                                move || SharedString::from(t("Retry")),
                                store::load_discover,
                            ))
                    },
                )
                .otherwise(|| {
                    scroll().flex_1().child(dynamic(|| {
                        let Some(feed) = store::discover_feed() else {
                            return view().into_element();
                        };
                        let mut root = view().w_full().gap_5().pb_6();

                        if !feed.banners.is_empty() {
                            let mut row = view().flex_row().gap_3();
                            for b in feed.banners.into_iter().take(6) {
                                let ct = b.content_type;
                                let pw = b.path_word.clone();
                                let title = b.title.clone();
                                let brief = b.brief.clone();
                                row = row.child(
                                    base_button()
                                        .on_press(move || store::open_detail(ct, pw.clone()))
                                        .w(px(300.0))
                                        .h(px(156.0))
                                        .flex_shrink_0()
                                        .rounded_xl()
                                        .overflow_hidden()
                                        .border_1()
                                        .border_color(move || theme().border)
                                        .focus_visible(focus_ring)
                                        .child(
                                            view()
                                                .w_full()
                                                .h_full()
                                                .relative()
                                                .child(remote_cover_image(b.cover, ResizeMode::Cover))
                                                .child(
                                                    view()
                                                        .absolute()
                                                        .left_0()
                                                        .right_0()
                                                        .bottom_0()
                                                        .p_3()
                                                        .bg(move || color("reader-overlay"))
                                                        .gap_0p5()
                                                        .child(
                                                            text(title)
                                                                .number_of_lines(1)
                                                                .text_sm()
                                                                .font_weight(FontWeight::SEMIBOLD)
                                                                .text_color(move || {
                                                                    color("reader-overlay-foreground")
                                                                }),
                                                        )
                                                        .child(
                                                            text(brief)
                                                                .number_of_lines(1)
                                                                .text_xs()
                                                                .text_color(move || {
                                                                    color("reader-overlay-muted")
                                                                }),
                                                        ),
                                                ),
                                        ),
                                );
                            }
                            root = root.child(scroll().horizontal().child(row));
                        }

                        for sec in feed.sections {
                            let mut grid = view().w_full().flex_row().flex_wrap().gap_3();
                            for item in sec.items {
                                grid = grid.child(work_card(item, None));
                            }
                            root = root.child(
                                view()
                                    .w_full()
                                    .gap_2p5()
                                    .child(
                                        view()
                                            .flex_row()
                                            .items_center()
                                            .gap_2()
                                            .child(icons::svg_icon(icons::COMPASS, 15.0, move || {
                                                theme().primary
                                            }))
                                            .child(
                                                text(sec.title)
                                                    .text_base()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(move || theme().foreground),
                                            ),
                                    )
                                    .child(grid),
                            );
                        }

                        root.into_element()
                    }))
                })
            }),
        )
}
