//! Work Detail screen (Manga & Light Novel metadata, bookshelf toggle, chapter/volume grid).

use nsh_base::{button as base_button, theme};
use nsh_core::prelude::*;

use crate::db::models::ContentType;
use crate::store;
use crate::ui::{
    action, action_sm, card, filter_chip, focus_ring, icons, radius, remote_cover_image,
    status_badge, t, ButtonKind, ValueTone,
};

pub fn detail_screen() -> impl IntoElement {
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
                .child(action_sm(
                    ButtonKind::Secondary,
                    move || SharedString::from(t("DetailBack")),
                    store::go_back_from_detail,
                )),
        )
        .child(
            when(
                move || store::detail_loading() && store::detail().is_none(),
                || {
                    view()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .child(text(move || t("Loading")).text_sm().text_color(move || theme().muted_foreground))
                },
            )
            .otherwise(|| {
                when(
                    move || store::detail_error().is_some() && store::detail().is_none(),
                    || {
                        view()
                            .flex_1()
                            .items_center()
                            .justify_center()
                            .child(
                                text(move || store::detail_error().unwrap_or_default())
                                    .text_sm()
                                    .text_color(move || theme().destructive),
                            )
                    },
                )
                .otherwise(|| {
                    scroll().flex_1().child(dynamic(|| {
                        let Some(d) = store::detail() else {
                            return view().into_element();
                        };
                        let ct = d.content_type;
                        let pw = d.path_word.clone();
                        let title = d.title.clone();
                        let cover = d.cover.clone();
                        let chapters = store::detail_chapters();
                        let hist = store::history_for(ct, &pw);
                        let in_shelf = store::is_in_bookshelf(ct, &pw);
                        let authors_str = d
                            .authors
                            .iter()
                            .map(|a| a.name.as_str())
                            .collect::<Vec<_>>()
                            .join(" / ");

                        let start_pw = pw.clone();
                        let start_title = title.clone();
                        let start_cover = cover.clone();
                        let start_chs = chapters.clone();
                        let has_hist = hist.is_some();
                        let start_hist = hist.clone();

                        let mut root = view().w_full().gap_5().pb_6();

                        // Hero card
                        let mut theme_pills = view().flex_row().flex_wrap().gap_1p5();
                        for th in d.themes.iter().take(8) {
                            theme_pills = theme_pills.child(status_badge(
                                th.name.clone(),
                                ValueTone::Neutral,
                            ));
                        }

                        root = root.child(
                            card()
                                .p_4()
                                .flex_row()
                                .gap_5()
                                .child(
                                    view()
                                        .w(px(164.0))
                                        .h(px(228.0))
                                        .flex_shrink_0()
                                        .rounded_xl()
                                        .overflow_hidden()
                                        .border_1()
                                        .border_color(move || theme().border)
                                        .child(remote_cover_image(d.cover.clone(), ResizeMode::Cover)),
                                )
                                .child(
                                    view()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .gap_2()
                                        .child(
                                            text(d.title.clone())
                                                .text_lg()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(move || theme().foreground),
                                        )
                                        .child(
                                            view()
                                                .flex_row()
                                                .items_center()
                                                .flex_wrap()
                                                .gap_2()
                                                .child(status_badge(
                                                    move || {
                                                        SharedString::from(if ct == ContentType::Novel {
                                                            t("TypeNovel")
                                                        } else {
                                                            t("TypeManga")
                                                        })
                                                    },
                                                    ValueTone::Info,
                                                ))
                                                .child(when(
                                                    {
                                                        let st = d.status_display.clone();
                                                        move || !st.is_empty()
                                                    },
                                                    {
                                                        let st = d.status_display.clone();
                                                        move || status_badge(st.clone(), ValueTone::Ok)
                                                    },
                                                ))
                                                .child(
                                                    text(authors_str)
                                                        .text_xs()
                                                        .text_color(move || theme().muted_foreground),
                                                ),
                                        )
                                        .child(theme_pills)
                                        .child(
                                            text(d.brief.clone())
                                                .text_xs()
                                                .text_color(move || theme().muted_foreground),
                                        )
                                        .child(
                                            view()
                                                .flex_row()
                                                .items_center()
                                                .gap_2()
                                                .pt_2()
                                                .child(action(
                                                    ButtonKind::Primary,
                                                    move || {
                                                        SharedString::from(if has_hist {
                                                            t("ContinueReading")
                                                        } else {
                                                            t("StartReading")
                                                        })
                                                    },
                                                    move || {
                                                        let target_id = start_hist
                                                            .as_ref()
                                                            .map(|h| h.chapter_id.clone())
                                                            .or_else(|| {
                                                                start_chs.first().map(|c| c.id.clone())
                                                            });
                                                        let pos = start_hist
                                                            .as_ref()
                                                            .map(|h| h.position)
                                                            .unwrap_or(0);
                                                        if let Some(cid) = target_id {
                                                            match ct {
                                                                ContentType::Manga => {
                                                                    store::open_manga_reader(
                                                                        start_pw.clone(),
                                                                        start_title.clone(),
                                                                        start_cover.clone(),
                                                                        start_chs.clone(),
                                                                        cid,
                                                                        pos,
                                                                    )
                                                                }
                                                                ContentType::Novel => {
                                                                    store::open_novel_reader(
                                                                        start_pw.clone(),
                                                                        start_title.clone(),
                                                                        start_cover.clone(),
                                                                        start_chs.clone(),
                                                                        cid,
                                                                        pos,
                                                                    )
                                                                }
                                                            }
                                                        }
                                                    },
                                                ))
                                                .child(action(
                                                    if in_shelf {
                                                        ButtonKind::Secondary
                                                    } else {
                                                        ButtonKind::Ghost
                                                    },
                                                    move || {
                                                        SharedString::from(if in_shelf {
                                                            t("BookshelfAdded")
                                                        } else {
                                                            t("BookshelfAdd")
                                                        })
                                                    },
                                                    store::toggle_bookshelf_for_detail,
                                                )),
                                        ),
                                ),
                        );

                        // Chapter groups
                        if d.groups.len() > 1 {
                            let cur_grp = store::detail_group();
                            let mut grp_row = view().flex_row().flex_wrap().gap_1p5();
                            for g in &d.groups {
                                let g_pw = g.path_word.clone();
                                let active = cur_grp == g_pw;
                                grp_row = grp_row.child(filter_chip(
                                    move || active,
                                    g.name.clone(),
                                    move || store::switch_detail_group(g_pw.clone()),
                                ));
                            }
                            root = root.child(grp_row);
                        }

                        // Chapters / Volumes grid
                        let mut ch_grid = view().w_full().flex_row().flex_wrap().gap_2();
                        for ch in &chapters {
                            let cid = ch.id.clone();
                            let ch_name = ch.name.clone();
                            let pw2 = pw.clone();
                            let title2 = title.clone();
                            let cover2 = cover.clone();
                            let chs2 = chapters.clone();
                            let is_last = hist.as_ref().is_some_and(|h| h.chapter_id == cid);
                            ch_grid = ch_grid.child(
                                base_button()
                                    .on_press(move || match ct {
                                        ContentType::Manga => store::open_manga_reader(
                                            pw2.clone(),
                                            title2.clone(),
                                            cover2.clone(),
                                            chs2.clone(),
                                            cid.clone(),
                                            0,
                                        ),
                                        ContentType::Novel => store::open_novel_reader(
                                            pw2.clone(),
                                            title2.clone(),
                                            cover2.clone(),
                                            chs2.clone(),
                                            cid.clone(),
                                            0,
                                        ),
                                    })
                                    .w(px(180.0))
                                    .px_3()
                                    .py_2()
                                    .rounded(radius)
                                    .border_1()
                                    .border_color(move || {
                                        if is_last {
                                            theme().primary
                                        } else {
                                            theme().border
                                        }
                                    })
                                    .bg(move || {
                                        if is_last {
                                            theme().accent
                                        } else {
                                            theme().card
                                        }
                                    })
                                    .hover(|s| s.border_color(move || theme().primary))
                                    .focus_visible(focus_ring)
                                    .child(
                                        text(ch_name)
                                            .number_of_lines(1)
                                            .text_xs()
                                            .text_color(move || theme().foreground),
                                    ),
                            );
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
                                        .child(icons::svg_icon(icons::LIST, 15.0, move || {
                                            theme().primary
                                        }))
                                        .child(
                                            text(move || {
                                                if ct == ContentType::Novel {
                                                    t("DetailVolumes")
                                                } else {
                                                    t("DetailChapters")
                                                }
                                            })
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(move || theme().foreground),
                                        ),
                                )
                                .child(ch_grid),
                        );

                        root.into_element()
                    }))
                })
            }),
        )
}
