//! Work Detail screen (Manga & Light Novel metadata, bookshelf toggle, chapter/volume grid).

use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::db::models::ContentType;
use crate::store;
use crate::ui::{
    action, action_busy, action_sm, card, content_type_badge_with_text, filter_chip, focus_ring,
    icons, radius, remote_cover_image, status_badge, t, ButtonKind, ValueTone,
};

const CHAPTER_BUCKET_SIZE: usize = 200;

pub fn detail_screen() -> impl IntoElement {
    let is_mobile = bento::shell::is_mobile_platform();
    let pad = if is_mobile { 10.0_f32 } else { 20.0_f32 };
    let ch_w = signal(if is_mobile { 150.0_f32 } else { 180.0_f32 });
    let select_mode = signal(false);
    let selected_ids: Signal<HashSet<String>> = signal(HashSet::new());
    let range_mode = signal(false);
    let range_anchor: Signal<Option<usize>> = signal(None);
    let reverse_order = signal(false);
    let active_bucket = signal(0usize);
    let bucket_expanded = signal(false);
    let scroll_ref = element_ref();
    let last_restored_key = stored(String::new());

    // Reset selection/bucket state whenever the active work changes
    let last_work_key = stored(String::new());
    effect(move || {
        let cur_key = store::detail()
            .map(|d| format!("{}:{}", d.content_type.key_prefix(), d.path_word))
            .unwrap_or_default();
        if cur_key != last_work_key.get() {
            last_work_key.replace(cur_key);
            select_mode.set(false);
            selected_ids.set(HashSet::new());
            range_mode.set(false);
            range_anchor.set(None);
            active_bucket.set(0);
            bucket_expanded.set(false);
        }
    });

    view()
        .flex_1()
        .h_full()
        .relative()
        .pt(px(pad))
        .gap_2p5()
        .child(
            view()
                .px(px(pad))
                .flex_row()
                .items_center()
                .justify_between()
                .child(action_sm(
                    ButtonKind::Secondary,
                    move || SharedString::from(t("DetailBack")),
                    store::go_back_from_detail,
                ))
                .child(action_busy(
                    ButtonKind::Secondary,
                    move || {
                        SharedString::from(if store::detail_loading() {
                            t("Loading")
                        } else {
                            t("Refresh")
                        })
                    },
                    store::detail_loading,
                    store::refresh_detail,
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
                    let scroll_ref_lay = scroll_ref.clone();
                    scroll()
                        .element_ref(&scroll_ref)
                        .flex_1()
                        .w_full()
                        .on_scroll(|e: &ScrollEvent| {
                            if let Some(d) = untracked(store::detail) {
                                let k = format!("detail:{}:{}", d.content_type.key_prefix(), d.path_word);
                                store::set_scroll_offset(&k, e.offset.y.0);
                            }
                        })
                        .on_layout(move |b: &Bounds<Points>| {
                            let inner_w = (b.size.width.0 - pad * 2.0).max(0.0);
                            if inner_w > 120.0 {
                                let gap = 8.0_f32;
                                let min_col = if is_mobile { 136.0_f32 } else { 156.0_f32 };
                                let cols = ((inner_w + gap) / (min_col + gap)).floor().max(2.0);
                                let next = (((inner_w - gap * (cols - 1.0) - 2.0) / cols).floor())
                                    .clamp(108.0, 220.0);
                                if (ch_w.get_untracked() - next).abs() > 1.5 {
                                    ch_w.set(next);
                                }
                            }
                            if let Some(d) = untracked(store::detail) {
                                let k = format!("detail:{}:{}", d.content_type.key_prefix(), d.path_word);
                                if last_restored_key.get() != k {
                                    last_restored_key.replace(k.clone());
                                    let y = store::scroll_offset(&k);
                                    if y > 0.5 {
                                        scroll_ref_lay.scroll_to(point(px(0.0), px(y)), false);
                                    }
                                }
                            }
                        })
                        .child(dynamic(move || {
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

                        let mut root = view().w_full().px(px(pad)).gap_5().pb_6();

                        // Hero card
                        let mut theme_pills = view().flex_row().flex_wrap().gap_1p5();
                        for th in d.themes.iter().take(8) {
                            theme_pills = theme_pills.child(status_badge(
                                th.name.clone(),
                                ValueTone::Neutral,
                            ));
                        }

                        let action_buttons = view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .pt_1()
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
                                        .or_else(|| start_chs.first().map(|c| c.id.clone()));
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
                                        range_mode.set(false);
                                        range_anchor.set(None);
                                    }
                                },
                            ));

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
                            root = root.child(
                                card()
                                    .p_3()
                                    .gap_3()
                                    .child(
                                        view()
                                            .flex_row()
                                            .gap_3()
                                            .child(
                                                view()
                                                    .w(px(108.0))
                                                    .h(px(148.0))
                                                    .flex_shrink_0()
                                                    .rounded_xl()
                                                    .overflow_hidden()
                                                    .border_1()
                                                    .border_color(move || theme().border)
                                                    .child(remote_cover_image(
                                                        d.cover.clone(),
                                                        ResizeMode::Cover,
                                                    )),
                                            )
                                            .child(
                                                view()
                                                    .flex_1()
                                                    .min_w(px(0.0))
                                                    .gap_2()
                                                    .child(
                                                        text(d.title.clone())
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
                                    .child(action_buttons),
                            );
                        } else {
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
                                            .child(remote_cover_image(
                                                d.cover.clone(),
                                                ResizeMode::Cover,
                                            )),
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
                                            .child(meta_row_el)
                                            .child(theme_pills)
                                            .child(
                                                text(d.brief.clone())
                                                    .text_xs()
                                                    .text_color(move || theme().muted_foreground),
                                            )
                                            .child(action_buttons),
                                    ),
                            );
                        }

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

                        // Chapters / Volumes ordering & 200-chapter pagination buckets
                        let is_rev = reverse_order.get();
                        let total_chs = chapters.len();
                        let ordered_chapters: Vec<_> = if is_rev {
                            chapters.iter().rev().cloned().collect()
                        } else {
                            chapters.clone()
                        };
                        let bucket_count = total_chs.div_ceil(CHAPTER_BUCKET_SIZE).max(1);
                        let cur_bucket = active_bucket.get().min(bucket_count - 1);
                        let bucket_start = cur_bucket * CHAPTER_BUCKET_SIZE;
                        let bucket_end = (bucket_start + CHAPTER_BUCKET_SIZE).min(total_chs);
                        let visible_slice: Vec<_> = if bucket_start < total_chs {
                            ordered_chapters[bucket_start..bucket_end].to_vec()
                        } else {
                            Vec::new()
                        };
                        let visible_ids: Vec<String> =
                            visible_slice.iter().map(|c| c.id.clone()).collect();
                        let is_range = range_mode.get();
                        let anchor_idx = range_anchor.get();

                        let downloaded_ids: HashSet<String> = store::downloads()
                            .into_iter()
                            .filter(|t| {
                                t.content_type == ct
                                    && t.path_word == pw
                                    && t.status == crate::db::models::DownloadStatus::Completed
                            })
                            .map(|t| t.chapter_id)
                            .collect();

                        let mut ch_grid = view().w_full().flex_row().flex_wrap().gap_2();
                        for (local_i, ch) in visible_slice.iter().enumerate() {
                            let cid = ch.id.clone();
                            let ch_name = ch.name.clone();
                            let pw2 = pw.clone();
                            let title2 = title.clone();
                            let cover2 = cover.clone();
                            let is_last = hist.as_ref().is_some_and(|h| h.chapter_id == cid);
                            let is_dl = downloaded_ids.contains(&cid);
                            let is_checked = cur_selected.contains(&cid);
                            let cid_press = cid.clone();
                            let cid_long = cid.clone();
                            let vis_ids_press = visible_ids.clone();
                            let long_pressed = Rc::new(Cell::new(false));
                            let lp_long = Rc::clone(&long_pressed);
                            let lp_press = Rc::clone(&long_pressed);
                            ch_grid = ch_grid.child(
                                view()
                                    .role(AccessibilityRole::Button)
                                    .focusable(true)
                                    .w(move || px(ch_w.get()))
                                    .flex_shrink_0()
                                    .px_2p5()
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
                                    .on_long_press(move || {
                                        lp_long.set(true);
                                        select_mode.set(true);
                                        selected_ids.update(|set| {
                                            set.insert(cid_long.clone());
                                        });
                                        range_anchor.set(Some(local_i));
                                    })
                                    .on_press(move || {
                                        if lp_press.replace(false) {
                                            return;
                                        }
                                        if select_mode.get_untracked() {
                                            if range_mode.get_untracked() {
                                                if let Some(a) = range_anchor.get_untracked() {
                                                    let (lo, hi) = if a <= local_i {
                                                        (a, local_i)
                                                    } else {
                                                        (local_i, a)
                                                    };
                                                    selected_ids.update(|set| {
                                                        for id in vis_ids_press
                                                            .iter()
                                                            .skip(lo)
                                                            .take(hi - lo + 1)
                                                        {
                                                            set.insert(id.clone());
                                                        }
                                                    });
                                                    range_anchor.set(None);
                                                } else {
                                                    selected_ids.update(|set| {
                                                        set.insert(cid_press.clone());
                                                    });
                                                    range_anchor.set(Some(local_i));
                                                }
                                            } else {
                                                selected_ids.update(|set| {
                                                    if !set.remove(&cid_press) {
                                                        set.insert(cid_press.clone());
                                                    }
                                                });
                                            }
                                            return;
                                        }
                                        let chs2 = untracked(store::detail_chapters);
                                        match ct {
                                            ContentType::Manga => store::open_manga_reader(
                                                pw2.clone(),
                                                title2.clone(),
                                                cover2.clone(),
                                                chs2,
                                                cid_press.clone(),
                                                0,
                                            ),
                                            ContentType::Novel => store::open_novel_reader(
                                                pw2.clone(),
                                                title2.clone(),
                                                cover2.clone(),
                                                chs2,
                                                cid_press.clone(),
                                                0,
                                            ),
                                        }
                                    })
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

                        // Section header with total count + Asc/Desc sort toggle
                        let header_row = view()
                            .w_full()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap_2()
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
                                            let lbl = if ct == ContentType::Novel {
                                                t("DetailVolumes")
                                            } else {
                                                t("DetailChapters")
                                            };
                                            format!("{lbl} ({total_chs})")
                                        })
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(move || theme().foreground),
                                    ),
                            )
                            .child(filter_chip(
                                move || is_rev,
                                move || {
                                    SharedString::from(if is_rev {
                                        format!("↓ {}", t("DetailSortDesc"))
                                    } else {
                                        format!("↑ {}", t("DetailSortAsc"))
                                    })
                                },
                                move || {
                                    reverse_order.update(|v| *v = !*v);
                                    active_bucket.set(0);
                                    range_anchor.set(None);
                                },
                            ));

                        let mut ch_section = view().w_full().gap_2p5().child(header_row);

                        // 200-chapter pagination bucket tabs (shown when > 200 chapters)
                        if bucket_count > 1 {
                            let is_exp = bucket_expanded.get();
                            let build_bucket_chip = |b_idx: usize| {
                                let start = b_idx * CHAPTER_BUCKET_SIZE;
                                let end = (start + CHAPTER_BUCKET_SIZE).min(total_chs);
                                let label = if is_rev {
                                    let hi = total_chs - start;
                                    let lo = total_chs - end + 1;
                                    format!("{hi}-{lo}")
                                } else {
                                    format!("{}-{end}", start + 1)
                                };
                                let active = b_idx == cur_bucket;
                                filter_chip(move || active, label, move || {
                                    active_bucket.set(b_idx);
                                    range_anchor.set(None);
                                })
                            };

                            if is_exp {
                                let mut wrap = view().w_full().flex_row().flex_wrap().gap_1p5();
                                for b in 0..bucket_count {
                                    wrap = wrap.child(build_bucket_chip(b));
                                }
                                wrap = wrap.child(filter_chip(
                                    || true,
                                    "▲",
                                    move || bucket_expanded.set(false),
                                ));
                                ch_section = ch_section.child(wrap);
                            } else {
                                let mut row = view().flex_row().items_center().gap_1p5();
                                for b in 0..bucket_count {
                                    row = row.child(build_bucket_chip(b));
                                }
                                ch_section = ch_section.child(
                                    view()
                                        .w_full()
                                        .flex_row()
                                        .items_center()
                                        .gap_1p5()
                                        .child(
                                            scroll()
                                                .horizontal()
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .child(row),
                                        )
                                        .child(
                                            view().flex_shrink_0().child(filter_chip(
                                                || false,
                                                "▼",
                                                move || bucket_expanded.set(true),
                                            )),
                                        ),
                                );
                            }
                        }

                        if is_selecting && is_range && anchor_idx.is_some() {
                            ch_section = ch_section.child(
                                text(move || t("DownloadRangeHint"))
                                    .text_xs()
                                    .text_color(move || theme().primary),
                            );
                        }

                        ch_section = ch_section.child(ch_grid);

                        // Extra bottom padding when floating selection bar is visible
                        if is_selecting {
                            root = root.pb(px(110.0));
                        }

                        root = root.child(ch_section);
                        root.into_element()
                    }))
                })
            }),
        )
        // Floating multi-select bottom action bar
        .child(when(
            move || select_mode.get(),
            move || {
                view()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .z_index(25)
                    .px(px(pad))
                    .pb(px(10.0))
                    .pt(px(8.0))
                    .bg(move || theme().card)
                    .border_t_1()
                    .border_color(move || theme().border)
                    .child(dynamic(move || {
                        let Some(d) = store::detail() else {
                            return view().into_element();
                        };
                        let ct = d.content_type;
                        let pw = d.path_word.clone();
                        let title = d.title.clone();
                        let cover = d.cover.clone();
                        let chapters = store::detail_chapters();
                        let is_rev = reverse_order.get();
                        let ordered: Vec<_> = if is_rev {
                            chapters.iter().rev().cloned().collect()
                        } else {
                            chapters.clone()
                        };
                        let total_chs = ordered.len();
                        let bucket_count = total_chs.div_ceil(CHAPTER_BUCKET_SIZE).max(1);
                        let cur_bucket = active_bucket.get().min(bucket_count - 1);
                        let b_start = cur_bucket * CHAPTER_BUCKET_SIZE;
                        let b_end = (b_start + CHAPTER_BUCKET_SIZE).min(total_chs);
                        let bucket_chs: Vec<_> = if b_start < total_chs {
                            ordered[b_start..b_end].to_vec()
                        } else {
                            Vec::new()
                        };

                        let cur_sel = selected_ids.get();
                        let chosen_chs: Vec<_> = chapters
                            .iter()
                            .filter(|c| cur_sel.contains(&c.id))
                            .cloned()
                            .collect();
                        let chosen_count = chosen_chs.len();
                        let is_range = range_mode.get();

                        let bucket_ids: Vec<String> =
                            bucket_chs.iter().map(|c| c.id.clone()).collect();
                        let undl_ids: Vec<String> = bucket_chs
                            .iter()
                            .filter(|c| !store::is_chapter_downloaded(ct, &pw, &c.id))
                            .map(|c| c.id.clone())
                            .collect();
                        let invert_ids = bucket_ids.clone();

                        view()
                            .w_full()
                            .gap_2()
                            .child(
                                view()
                                    .w_full()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .gap_2()
                                    .child(
                                        text(move || {
                                            format!("{} ({chosen_count})", t("DownloadSelected"))
                                        })
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(move || theme().foreground),
                                    )
                                    .child(filter_chip(
                                        move || is_range,
                                        move || SharedString::from(t("DownloadRangeMode")),
                                        move || {
                                            let next = !range_mode.get_untracked();
                                            range_mode.set(next);
                                            range_anchor.set(None);
                                        },
                                    )),
                            )
                            .child(
                                view()
                                    .w_full()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .justify_between()
                                    .gap_1p5()
                                    .child(
                                        view()
                                            .flex_row()
                                            .flex_wrap()
                                            .items_center()
                                            .gap_1p5()
                                            .child(action_sm(
                                                ButtonKind::Secondary,
                                                move || SharedString::from(t("DownloadSelectRange")),
                                                move || {
                                                    selected_ids.update(|set| {
                                                        for id in &bucket_ids {
                                                            set.insert(id.clone());
                                                        }
                                                    });
                                                },
                                            ))
                                            .child(action_sm(
                                                ButtonKind::Secondary,
                                                move || {
                                                    SharedString::from(t("DownloadSelectUndownloaded"))
                                                },
                                                move || {
                                                    selected_ids.update(|set| {
                                                        for id in &undl_ids {
                                                            set.insert(id.clone());
                                                        }
                                                    });
                                                },
                                            ))
                                            .child(action_sm(
                                                ButtonKind::Ghost,
                                                move || SharedString::from(t("DownloadInvertSelect")),
                                                move || {
                                                    selected_ids.update(|set| {
                                                        for id in &invert_ids {
                                                            if !set.remove(id) {
                                                                set.insert(id.clone());
                                                            }
                                                        }
                                                    });
                                                },
                                            )),
                                    )
                                    .child(
                                        view()
                                            .flex_row()
                                            .items_center()
                                            .gap_1p5()
                                            .child(action_sm(
                                                ButtonKind::Ghost,
                                                move || SharedString::from(t("DownloadCancel")),
                                                move || {
                                                    select_mode.set(false);
                                                    selected_ids.set(HashSet::new());
                                                    range_mode.set(false);
                                                    range_anchor.set(None);
                                                },
                                            ))
                                            .child(bento::ui::action_sm_disabled(
                                                ButtonKind::Primary,
                                                move || {
                                                    SharedString::from(format!(
                                                        "{} ({chosen_count})",
                                                        t("DownloadSelected")
                                                    ))
                                                },
                                                move || chosen_count == 0,
                                                move || {
                                                    if !chosen_chs.is_empty() {
                                                        store::enqueue_download_chapters(
                                                            ct,
                                                            pw.clone(),
                                                            title.clone(),
                                                            cover.clone(),
                                                            chosen_chs.clone(),
                                                        );
                                                        select_mode.set(false);
                                                        selected_ids.set(HashSet::new());
                                                        range_mode.set(false);
                                                        range_anchor.set(None);
                                                    }
                                                },
                                            )),
                                    ),
                            )
                            .into_element()
                    }))
            },
        ))
}
