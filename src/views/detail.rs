//! Work Detail screen (Manga & Light Novel metadata, bookshelf toggle, chapter/volume grid).

use std::collections::HashSet;

use nsh_base::{button as base_button, theme};
use nsh_core::prelude::*;

use crate::db::models::ContentType;
use crate::store;
use crate::ui::{
    action, action_sm, card, content_type_badge_with_text, filter_chip, focus_ring, icons, radius,
    remote_cover_image, status_badge, t, ButtonKind, ValueTone,
};

pub fn detail_screen() -> impl IntoElement {
    let select_mode = signal(false);
    let selected_ids: Signal<HashSet<String>> = signal(HashSet::new());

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
            .otherwise(move || {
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
                .otherwise(move || {
                    scroll().flex_1().child(dynamic(move || {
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
                        let is_selecting = select_mode.get();
                        let cur_selected = selected_ids.get();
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

                        let dl_all_pw = pw.clone();
                        let dl_all_title = title.clone();
                        let dl_all_cover = cover.clone();
                        let dl_all_chs = chapters.clone();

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
                                                .child(content_type_badge_with_text(ct))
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
                                                ))
                                                .child(action(
                                                    ButtonKind::Secondary,
                                                    move || SharedString::from(t("DownloadAll")),
                                                    move || {
                                                        store::enqueue_download_chapters(
                                                            ct,
                                                            dl_all_pw.clone(),
                                                            dl_all_title.clone(),
                                                            dl_all_cover.clone(),
                                                            dl_all_chs.clone(),
                                                        );
                                                    },
                                                ))
                                                .child(action(
                                                    if is_selecting {
                                                        ButtonKind::Primary
                                                    } else {
                                                        ButtonKind::Ghost
                                                    },
                                                    move || {
                                                        SharedString::from(if is_selecting {
                                                            t("DownloadExitSelect")
                                                        } else {
                                                            t("DownloadSelectChapters")
                                                        })
                                                    },
                                                    move || {
                                                        let next = !select_mode.get_untracked();
                                                        select_mode.set(next);
                                                        if !next {
                                                            selected_ids.set(HashSet::new());
                                                        }
                                                    },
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

                        // Batch download selection toolbar
                        if is_selecting {
                            let all_ids: HashSet<String> =
                                chapters.iter().map(|c| c.id.clone()).collect();
                            let chosen_chs: Vec<_> = chapters
                                .iter()
                                .filter(|c| cur_selected.contains(&c.id))
                                .cloned()
                                .collect();
                            let chosen_count = chosen_chs.len();
                            let dl_sel_pw = pw.clone();
                            let dl_sel_title = title.clone();
                            let dl_sel_cover = cover.clone();
                            root = root.child(
                                card()
                                    .p_3()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        view()
                                            .flex_row()
                                            .items_center()
                                            .gap_2()
                                            .child(action_sm(
                                                ButtonKind::Secondary,
                                                move || SharedString::from(t("DownloadSelectAll")),
                                                move || selected_ids.set(all_ids.clone()),
                                            ))
                                            .child(action_sm(
                                                ButtonKind::Ghost,
                                                move || SharedString::from(t("DownloadClearSelect")),
                                                move || selected_ids.set(HashSet::new()),
                                            )),
                                    )
                                    .child(action_sm(
                                        ButtonKind::Primary,
                                        move || {
                                            SharedString::from(format!(
                                                "{} ({chosen_count})",
                                                t("DownloadSelected")
                                            ))
                                        },
                                        move || {
                                            if !chosen_chs.is_empty() {
                                                store::enqueue_download_chapters(
                                                    ct,
                                                    dl_sel_pw.clone(),
                                                    dl_sel_title.clone(),
                                                    dl_sel_cover.clone(),
                                                    chosen_chs.clone(),
                                                );
                                                select_mode.set(false);
                                                selected_ids.set(HashSet::new());
                                            }
                                        },
                                    )),
                            );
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
                            let is_dl = store::is_chapter_downloaded(ct, &pw, &cid);
                            let is_checked = cur_selected.contains(&cid);
                            let cid_press = cid.clone();
                            ch_grid = ch_grid.child(
                                base_button()
                                    .on_press(move || {
                                        if select_mode.get_untracked() {
                                            selected_ids.update(|set| {
                                                if !set.remove(&cid_press) {
                                                    set.insert(cid_press.clone());
                                                }
                                            });
                                            return;
                                        }
                                        match ct {
                                            ContentType::Manga => store::open_manga_reader(
                                                pw2.clone(),
                                                title2.clone(),
                                                cover2.clone(),
                                                chs2.clone(),
                                                cid_press.clone(),
                                                0,
                                            ),
                                            ContentType::Novel => store::open_novel_reader(
                                                pw2.clone(),
                                                title2.clone(),
                                                cover2.clone(),
                                                chs2.clone(),
                                                cid_press.clone(),
                                                0,
                                            ),
                                        }
                                    })
                                    .w(px(180.0))
                                    .px_3()
                                    .py_2()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap_1p5()
                                    .rounded(radius)
                                    .border_1()
                                    .border_color(move || {
                                        if (is_selecting && is_checked) || (!is_selecting && is_last) {
                                            theme().primary
                                        } else {
                                            theme().border
                                        }
                                    })
                                    .bg(move || {
                                        if (is_selecting && is_checked) || (!is_selecting && is_last) {
                                            theme().accent
                                        } else {
                                            theme().card
                                        }
                                    })
                                    .hover(|s| s.border_color(move || theme().primary))
                                    .focus_visible(focus_ring)
                                    .child(
                                        text(ch_name)
                                            .flex_1()
                                            .min_w(px(0.0))
                                            .number_of_lines(1)
                                            .text_xs()
                                            .text_color(move || theme().foreground),
                                    )
                                    .child(when(
                                        move || (is_selecting && is_checked) || (!is_selecting && is_dl),
                                        move || {
                                            icons::svg_icon(
                                                if is_selecting {
                                                    icons::CHECK_SQUARE
                                                } else {
                                                    icons::CHECK
                                                },
                                                12.0,
                                                move || theme().primary,
                                            )
                                        },
                                    )),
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
