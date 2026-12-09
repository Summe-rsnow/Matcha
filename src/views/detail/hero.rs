//! Work Detail hero card (cover, metadata, reading mode, bookshelf & download actions).

use std::collections::HashSet;

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::db::models::{ContentType, ReadingMode, WorkDetail};
use crate::store;
use crate::ui::{
    action, card, content_type_badge_with_text, remote_cover_image, segmented_text_group,
    segmented_text_item, skeleton_bar, skeleton_block, status_badge, t, ButtonKind, ValueTone,
};

pub(super) fn detail_hero_card(
    d: WorkDetail,
    is_mobile: bool,
    select_mode: Signal<bool>,
    selected_ids: Signal<HashSet<String>>,
    range_mode: Signal<bool>,
    range_anchor: Signal<Option<usize>>,
) -> impl IntoElement {
    let ct = d.content_type;
    let pw = d.path_word.clone();
    let title = d.title.clone();
    let cover = d.cover.clone();
    let authors_str = d
        .authors
        .iter()
        .map(|a| a.name.as_str())
        .collect::<Vec<_>>()
        .join(" / ");

    let pw_hist = pw.clone();
    let pw_read = pw.clone();
    let title_read = title.clone();
    let cover_read = cover.clone();
    let pw_shelf = pw.clone();
    let pw_dl = pw.clone();
    let title_dl = title.clone();
    let cover_dl = cover.clone();
    let pw_mode_sig = signal(pw.clone());
    let is_preview = store::detail_preview_only();

    let mut theme_pills = view().flex_row().flex_wrap().gap_1p5();
    if d.themes.is_empty() && is_preview {
        theme_pills = theme_pills
            .child(skeleton_block(52.0, 20.0, 10.0))
            .child(skeleton_block(60.0, 20.0, 10.0))
            .child(skeleton_block(48.0, 20.0, 10.0));
    } else {
        for th in d.themes.iter().take(8) {
            theme_pills = theme_pills.child(status_badge(th.name.clone(), ValueTone::Neutral));
        }
    }

    let reading_mode_row = when(
        move || ct == ContentType::Manga,
        move || {
            view()
                .test_id("detail-reading-mode-row")
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(
                    text(move || t("DetailReadingMode"))
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || theme().muted_foreground),
                )
                .child(
                    segmented_text_group()
                        .child(segmented_text_item(
                            move || {
                                pw_mode_sig
                                    .with(|p| store::manga_reading_mode_pref(p).is_none())
                            },
                            move || SharedString::from(t("DetailReadingModeDefault")),
                            move || {
                                store::set_manga_reading_mode_pref(
                                    pw_mode_sig.get_untracked(),
                                    None,
                                )
                            },
                        ))
                        .child(segmented_text_item(
                            move || {
                                pw_mode_sig.with(|p| {
                                    store::manga_reading_mode_pref(p)
                                        == Some(ReadingMode::Scroll)
                                })
                            },
                            move || SharedString::from(t("ReaderScroll")),
                            move || {
                                store::set_manga_reading_mode_pref(
                                    pw_mode_sig.get_untracked(),
                                    Some(ReadingMode::Scroll),
                                )
                            },
                        ))
                        .child(segmented_text_item(
                            move || {
                                pw_mode_sig.with(|p| {
                                    store::manga_reading_mode_pref(p)
                                        == Some(ReadingMode::PageFlip)
                                })
                            },
                            move || SharedString::from(t("ReaderPageFlip")),
                            move || {
                                store::set_manga_reading_mode_pref(
                                    pw_mode_sig.get_untracked(),
                                    Some(ReadingMode::PageFlip),
                                )
                            },
                        )),
                )
        },
    );

    let action_buttons = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2()
        .pt_1()
        .child(action(
            ButtonKind::Primary,
            move || {
                SharedString::from(if store::history_for(ct, &pw_hist).is_some() {
                    t("ContinueReading")
                } else {
                    t("StartReading")
                })
            },
            move || {
                let hist = untracked(|| store::history_for(ct, &pw_read));
                let chs = untracked(store::detail_chapters);
                let target_id = hist
                    .as_ref()
                    .map(|h| h.chapter_id.clone())
                    .or_else(|| chs.first().map(|c| c.id.clone()));
                let pos = hist.as_ref().map(|h| h.position).unwrap_or(0);
                if let Some(cid) = target_id {
                    match ct {
                        ContentType::Manga => store::open_manga_reader(
                            pw_read.clone(),
                            title_read.clone(),
                            cover_read.clone(),
                            chs,
                            cid,
                            pos,
                        ),
                        ContentType::Novel => store::open_novel_reader(
                            pw_read.clone(),
                            title_read.clone(),
                            cover_read.clone(),
                            chs,
                            cid,
                            pos,
                        ),
                    }
                }
            },
        ))
        .child(dynamic(move || {
            let in_shelf = store::is_in_bookshelf(ct, &pw_shelf);
            action(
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
            )
            .into_element()
        }))
        .child(action(
            ButtonKind::Secondary,
            move || SharedString::from(t("DownloadAll")),
            move || {
                let chs = untracked(store::detail_chapters);
                store::enqueue_download_chapters(
                    ct,
                    pw_dl.clone(),
                    title_dl.clone(),
                    cover_dl.clone(),
                    chs,
                );
            },
        ))
        .child(dynamic(move || {
            let selecting = select_mode.get();
            action(
                if selecting {
                    ButtonKind::Primary
                } else {
                    ButtonKind::Ghost
                },
                move || {
                    SharedString::from(if selecting {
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
                        range_mode.set(false);
                        range_anchor.set(None);
                    }
                },
            )
            .into_element()
        }));

    let meta_row_el = view()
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
        );

    if is_mobile {
        card()
            .p_3()
            .gap_3()
            .child(
                view()
                    .flex_row()
                    .gap_3()
                    .child(
                        view()
                            .w(px(104.0))
                            .h(px(142.0))
                            .flex_shrink_0()
                            .rounded_xl()
                            .overflow_hidden()
                            .border_1()
                            .border_color(move || theme().border)
                            .child(remote_cover_image(d.cover, ResizeMode::Cover)),
                    )
                    .child(
                        view()
                            .flex_1()
                            .min_w(px(0.0))
                            .gap_2()
                            .child(
                                text(d.title)
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || theme().foreground),
                            )
                            .child(meta_row_el)
                            .child(theme_pills),
                    ),
            )
            .child(when(
                {
                    let b = d.brief.clone();
                    move || !b.trim().is_empty()
                },
                {
                    let b = d.brief.clone();
                    move || {
                        text(b.clone())
                            .text_xs()
                            .text_color(move || theme().muted_foreground)
                    }
                },
            ))
            .child(when(
                {
                    let empty = d.brief.trim().is_empty();
                    move || empty && is_preview
                },
                || view().gap_1p5().child(skeleton_bar(12.0, 4.0)).child(skeleton_block(180.0, 12.0, 4.0)),
            ))
            .child(reading_mode_row)
            .child(action_buttons)
    } else {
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
                    .child(remote_cover_image(d.cover, ResizeMode::Cover)),
            )
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .gap_2()
                    .child(
                        text(d.title)
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().foreground),
                    )
                    .child(meta_row_el)
                    .child(theme_pills)
                    .child(when(
                        {
                            let empty = d.brief.trim().is_empty();
                            move || !empty
                        },
                        {
                            let b = d.brief;
                            move || {
                                text(b.clone())
                                    .text_xs()
                                    .text_color(move || theme().muted_foreground)
                            }
                        },
                    ))
                    .child(when(
                        move || is_preview,
                        || view().gap_1p5().child(skeleton_bar(12.0, 4.0)).child(skeleton_block(240.0, 12.0, 4.0)),
                    ))
                    .child(reading_mode_row)
                    .child(action_buttons),
            )
    }
}