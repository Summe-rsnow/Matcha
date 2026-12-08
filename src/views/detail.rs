//! Work Detail screen with fine-grained reactive sections (zero full-page rebuilds
//! on chapter selection or download progress) and Edge-to-Edge mobile safe areas.

use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::db::models::{ChapterItem, ContentType, DownloadStatus, WorkDetail};
use crate::store;
use crate::ui::{
    action, action_busy, action_sm, action_sm_disabled, async_state_shell, card,
    content_type_badge_with_text, filter_chip, focus_ring, icons, metrics,
    page_horizontal_padding, radius, remote_cover_image, safe_insets, status_badge, t, ButtonKind,
    ValueTone,
};

const CHAPTER_BUCKET_SIZE: usize = 200;

fn ordered_bucket_chapters(
    chapters: &[ChapterItem],
    reverse: bool,
    bucket_idx: usize,
) -> (usize, usize, Vec<ChapterItem>) {
    let total = chapters.len();
    let bucket_count = total.div_ceil(CHAPTER_BUCKET_SIZE).max(1);
    let cur_bucket = bucket_idx.min(bucket_count - 1);
    let start = cur_bucket * CHAPTER_BUCKET_SIZE;
    let end = (start + CHAPTER_BUCKET_SIZE).min(total);
    if start >= total {
        return (bucket_count, cur_bucket, Vec::new());
    }
    let slice = if reverse {
        chapters
            .iter()
            .rev()
            .skip(start)
            .take(end - start)
            .cloned()
            .collect()
    } else {
        chapters[start..end].to_vec()
    };
    (bucket_count, cur_bucket, slice)
}

fn detail_hero_card(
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

    let mut theme_pills = view().flex_row().flex_wrap().gap_1p5();
    for th in d.themes.iter().take(8) {
        theme_pills = theme_pills.child(status_badge(th.name.clone(), ValueTone::Neutral));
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
                    let b = d.brief;
                    move || {
                        text(b.clone())
                            .text_xs()
                            .text_color(move || theme().muted_foreground)
                    }
                },
            ))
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
                    .child(
                        text(d.brief)
                            .text_xs()
                            .text_color(move || theme().muted_foreground),
                    )
                    .child(action_buttons),
            )
    }
}

#[allow(clippy::too_many_arguments)]
fn chapter_tile(
    ct: ContentType,
    pw: String,
    title: String,
    cover: String,
    ch: ChapterItem,
    local_i: usize,
    visible_ids: Rc<Vec<String>>,
    ch_w: Signal<f32>,
    select_mode: Signal<bool>,
    selected_ids: Signal<HashSet<String>>,
    range_mode: Signal<bool>,
    range_anchor: Signal<Option<usize>>,
    downloaded_set: Memo<HashSet<String>>,
    last_read_cid: Memo<Option<String>>,
) -> impl IntoElement {
    let cid = ch.id.clone();
    let cid_border = cid.clone();
    let cid_bg = cid.clone();
    let cid_icon_vis = cid.clone();
    let cid_long = cid.clone();
    let cid_press = cid.clone();
    let long_pressed = Rc::new(Cell::new(false));
    let lp_long = Rc::clone(&long_pressed);
    let lp_press = Rc::clone(&long_pressed);

    let is_highlighted = move |id: &str| {
        if select_mode.get() {
            selected_ids.with(|s| s.contains(id))
        } else {
            last_read_cid.with(|last| last.as_deref() == Some(id))
        }
    };

    view()
        .role(AccessibilityRole::Button)
        .focusable(true)
        .w(move || px(ch_w.get()))
        .min_h(px(if metrics().is_mobile { 40.0 } else { 34.0 }))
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
            if is_highlighted(&cid_border) {
                theme().primary
            } else {
                theme().border
            }
        })
        .bg(move || {
            if is_highlighted(&cid_bg) {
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
                        let (lo, hi) = if a <= local_i { (a, local_i) } else { (local_i, a) };
                        selected_ids.update(|set| {
                            for id in visible_ids.iter().skip(lo).take(hi - lo + 1) {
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
                    pw.clone(),
                    title.clone(),
                    cover.clone(),
                    chs2,
                    cid_press.clone(),
                    0,
                ),
                ContentType::Novel => store::open_novel_reader(
                    pw.clone(),
                    title.clone(),
                    cover.clone(),
                    chs2,
                    cid_press.clone(),
                    0,
                ),
            }
        })
        .child(
            text(ch.name)
                .flex_1()
                .min_w(px(0.0))
                .number_of_lines(1)
                .text_xs()
                .text_color(move || theme().foreground),
        )
        .child(when(
            move || {
                if select_mode.get() {
                    selected_ids.with(|s| s.contains(&cid_icon_vis))
                } else {
                    downloaded_set.with(|s| s.contains(&cid_icon_vis))
                }
            },
            move || {
                dynamic(move || {
                    let icon = if select_mode.get() {
                        icons::CHECK_SQUARE
                    } else {
                        icons::CHECK
                    };
                    icons::svg_icon(icon, 12.0, move || theme().primary).into_element()
                })
            },
        ))
}

fn floating_select_bar(
    select_mode: Signal<bool>,
    selected_ids: Signal<HashSet<String>>,
    range_mode: Signal<bool>,
    range_anchor: Signal<Option<usize>>,
    reverse_order: Signal<bool>,
    active_bucket: Signal<usize>,
) -> impl IntoElement {
    when(
        move || select_mode.get(),
        move || {
            let (pad_l, pad_r) = safe_insets().bottom_corner_horizontal();
            let (page_l, page_r) = page_horizontal_padding();
            view()
                .absolute()
                .bottom_0()
                .left_0()
                .right_0()
                .z_index(25)
                .pl(px(pad_l.max(page_l)))
                .pr(px(pad_r.max(page_r)))
                .pb(move || px(safe_insets().bottom + 12.0))
                .pt_2p5()
                .bg(move || theme().card)
                .border_t_1()
                .border_color(move || theme().border)
                .shadow_lg()
                .child(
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
                                        let count = selected_ids.with(HashSet::len);
                                        format!("{} ({count})", t("DownloadSelected"))
                                    })
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || theme().foreground),
                                )
                                .child(filter_chip(
                                    move || range_mode.get(),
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
                                                let chs = untracked(store::detail_chapters);
                                                let (_, _, bucket) = ordered_bucket_chapters(
                                                    &chs,
                                                    reverse_order.get_untracked(),
                                                    active_bucket.get_untracked(),
                                                );
                                                selected_ids.update(|set| {
                                                    for c in bucket {
                                                        set.insert(c.id);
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
                                                let Some(d) = untracked(store::detail) else {
                                                    return;
                                                };
                                                let chs = untracked(store::detail_chapters);
                                                let (_, _, bucket) = ordered_bucket_chapters(
                                                    &chs,
                                                    reverse_order.get_untracked(),
                                                    active_bucket.get_untracked(),
                                                );
                                                selected_ids.update(|set| {
                                                    for c in bucket {
                                                        if !store::is_chapter_downloaded(
                                                            d.content_type,
                                                            &d.path_word,
                                                            &c.id,
                                                        ) {
                                                            set.insert(c.id);
                                                        }
                                                    }
                                                });
                                            },
                                        ))
                                        .child(action_sm(
                                            ButtonKind::Ghost,
                                            move || SharedString::from(t("DownloadInvertSelect")),
                                            move || {
                                                let chs = untracked(store::detail_chapters);
                                                let (_, _, bucket) = ordered_bucket_chapters(
                                                    &chs,
                                                    reverse_order.get_untracked(),
                                                    active_bucket.get_untracked(),
                                                );
                                                selected_ids.update(|set| {
                                                    for c in bucket {
                                                        if !set.remove(&c.id) {
                                                            set.insert(c.id);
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
                                        .child(action_sm_disabled(
                                            ButtonKind::Primary,
                                            move || {
                                                let count = selected_ids.with(HashSet::len);
                                                SharedString::from(format!(
                                                    "{} ({count})",
                                                    t("DownloadSelected")
                                                ))
                                            },
                                            move || selected_ids.with(HashSet::is_empty),
                                            move || {
                                                let Some(d) = untracked(store::detail) else {
                                                    return;
                                                };
                                                let sel = selected_ids.get_untracked();
                                                let chosen: Vec<_> =
                                                    untracked(store::detail_chapters)
                                                        .into_iter()
                                                        .filter(|c| sel.contains(&c.id))
                                                        .collect();
                                                if !chosen.is_empty() {
                                                    store::enqueue_download_chapters(
                                                        d.content_type,
                                                        d.path_word,
                                                        d.title,
                                                        d.cover,
                                                        chosen,
                                                    );
                                                    select_mode.set(false);
                                                    selected_ids.set(HashSet::new());
                                                    range_mode.set(false);
                                                    range_anchor.set(None);
                                                }
                                            },
                                        )),
                                ),
                        ),
                )
        },
    )
}

pub fn detail_screen() -> impl IntoElement {
    let m = metrics();
    let is_mobile = m.is_mobile;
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

    // Reset local selection/bucket state whenever the active work changes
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

    // Derived memos for fine-grained chapter status badges
    let downloaded_set = computed(|| {
        let Some(d) = store::detail() else {
            return HashSet::new();
        };
        store::downloads()
            .into_iter()
            .filter(|t| {
                t.content_type == d.content_type
                    && t.path_word == d.path_word
                    && t.status == DownloadStatus::Completed
            })
            .map(|t| t.chapter_id)
            .collect::<HashSet<_>>()
    });

    let last_read_cid = computed(|| {
        let d = store::detail()?;
        store::history_for(d.content_type, &d.path_word).map(|h| h.chapter_id)
    });

    let (pad_l, pad_r) = page_horizontal_padding();

    view()
        .flex_1()
        .h_full()
        .relative()
        // Edge-to-Edge Detail top bar extending behind the status bar/notch on mobile
        .child(
            view()
                .w_full()
                .bg(move || theme().sidebar)
                .border_b_1()
                .border_color(move || theme().border)
                .pt(move || {
                    if is_mobile {
                        px(safe_insets().top + 6.0)
                    } else {
                        px(12.0)
                    }
                })
                .pb_2p5()
                .pl(px(pad_l))
                .pr(px(pad_r))
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(action_sm(
                    ButtonKind::Secondary,
                    move || SharedString::from(t("DetailBack")),
                    store::go_back_from_detail,
                ))
                .child(
                    text(move || store::detail().map(|d| d.title).unwrap_or_default())
                        .flex_1()
                        .min_w(px(0.0))
                        .number_of_lines(1)
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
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
        .child(async_state_shell(
            || store::detail_loading() && store::detail().is_none(),
            || {
                if store::detail().is_none() {
                    store::detail_error()
                } else {
                    None
                }
            },
            store::refresh_detail,
            move || {
                let scroll_ref_lay = scroll_ref.clone();
                scroll()
                    .element_ref(&scroll_ref)
                    .flex_1()
                    .w_full()
                    .on_scroll(|e: &ScrollEvent| {
                        if let Some(d) = untracked(store::detail) {
                            let k =
                                format!("detail:{}:{}", d.content_type.key_prefix(), d.path_word);
                            store::set_scroll_offset(&k, e.offset.y.0);
                        }
                    })
                    .on_layout(move |b: &Bounds<Points>| {
                        let (pl, pr) = page_horizontal_padding();
                        let inner_w = (b.size.width.0 - pl - pr).max(0.0);
                        if inner_w > 120.0 {
                            let next = m.compute_tile_width(inner_w, 8.0);
                            if (ch_w.get_untracked() - next).abs() > 1.5 {
                                ch_w.set(next);
                            }
                        }
                        if let Some(d) = untracked(store::detail) {
                            let k =
                                format!("detail:{}:{}", d.content_type.key_prefix(), d.path_word);
                            if last_restored_key.get() != k {
                                last_restored_key.replace(k.clone());
                                let y = store::scroll_offset(&k);
                                if y > 0.5 {
                                    scroll_ref_lay.scroll_to(point(px(0.0), px(y)), false);
                                }
                            }
                        }
                    })
                    .child(
                        view()
                            .w_full()
                            .pt(px(if is_mobile { 12.0 } else { 16.0 }))
                            .pl(px(pad_l))
                            .pr(px(pad_r))
                            .gap_5()
                            .pb(move || {
                                let base = safe_insets().bottom + 24.0;
                                if select_mode.get() {
                                    px(base + 120.0)
                                } else {
                                    px(base)
                                }
                            })
                            // 1) Hero card — rebuilds ONLY when the active WorkDetail changes
                            .child(dynamic(move || {
                                let Some(d) = store::detail() else {
                                    return view().into_element();
                                };
                                detail_hero_card(
                                    d,
                                    is_mobile,
                                    select_mode,
                                    selected_ids,
                                    range_mode,
                                    range_anchor,
                                )
                                .into_element()
                            }))
                            // 2) Chapter groups — rebuilds ONLY when work or active group changes
                            .child(dynamic(move || {
                                let Some(d) = store::detail() else {
                                    return view().into_element();
                                };
                                if d.groups.len() <= 1 {
                                    return view().into_element();
                                }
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
                                grp_row.into_element()
                            }))
                            // 3) Chapters section — rebuilds ONLY on chapter list, sort, or bucket change
                            .child(dynamic(move || {
                                let Some(d) = store::detail() else {
                                    return view().into_element();
                                };
                                let ct = d.content_type;
                                let pw = d.path_word;
                                let title = d.title;
                                let cover = d.cover;
                                let chapters = store::detail_chapters();
                                let total_chs = chapters.len();
                                let is_rev = reverse_order.get();
                                let (bucket_count, cur_bucket, visible_slice) =
                                    ordered_bucket_chapters(
                                        &chapters,
                                        is_rev,
                                        active_bucket.get(),
                                    );
                                let visible_ids = Rc::new(
                                    visible_slice
                                        .iter()
                                        .map(|c| c.id.clone())
                                        .collect::<Vec<_>>(),
                                );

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
                                        let mut wrap =
                                            view().w_full().flex_row().flex_wrap().gap_1p5();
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

                                ch_section = ch_section.child(when(
                                    move || {
                                        select_mode.get()
                                            && range_mode.get()
                                            && range_anchor.get().is_some()
                                    },
                                    || {
                                        text(move || t("DownloadRangeHint"))
                                            .text_xs()
                                            .text_color(move || theme().primary)
                                    },
                                ));

                                let mut ch_grid = view().w_full().flex_row().flex_wrap().gap_2();
                                for (local_i, ch) in visible_slice.into_iter().enumerate() {
                                    ch_grid = ch_grid.child(chapter_tile(
                                        ct,
                                        pw.clone(),
                                        title.clone(),
                                        cover.clone(),
                                        ch,
                                        local_i,
                                        Rc::clone(&visible_ids),
                                        ch_w,
                                        select_mode,
                                        selected_ids,
                                        range_mode,
                                        range_anchor,
                                        downloaded_set,
                                        last_read_cid,
                                    ));
                                }

                                ch_section.child(ch_grid).into_element()
                            })),
                    )
            },
        ))
        .child(floating_select_bar(
            select_mode,
            selected_ids,
            range_mode,
            range_anchor,
            reverse_order,
            active_bucket,
        ))
}
