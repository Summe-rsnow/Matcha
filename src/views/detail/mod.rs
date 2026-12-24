//! Work Detail screen with fine-grained reactive sections, Bento 2.0 semantic roles,
//! Motion 2.0 `N`/`O`/`I` transitions, and §06 Shared Element (`X`) cover handoff.

use std::collections::HashSet;
use std::rc::Rc;

use bento::shell::{horizontal_fading_scroll, mobile_touch_icon};
use nsh_base::theme;
use nsh_core::prelude::*;

use crate::db::models::{ChapterItem, ContentType, DownloadStatus};
use crate::store::{self, DetailTransitionKind};
use crate::ui::{
    BorderRole, ButtonKind, NAVIGATION_MS, NAVIGATION_SHIFT_PT, TextRole, action, action_busy,
    action_sm, border_color, card, chapter_tiles_skeleton, detail_hero_skeleton, filter_chip,
    icons, is_reduced_motion, metrics, mobile_refresh_button, page_horizontal_padding, safe_insets,
    t, text_color_role,
};

const CHAPTER_BUCKET_SIZE: usize = 200;

pub(super) fn ordered_bucket_chapters(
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

mod chapters;
mod hero;

use chapters::{chapter_tile, floating_select_bar};
use hero::detail_hero_card;

pub fn detail_screen() -> impl IntoElement {
    let m = metrics();
    let is_mobile = m.is_mobile;
    let ch_w = signal(if is_mobile { 150.0_f32 } else { 180.0_f32 });
    let ch_cols = signal(if is_mobile { 2u32 } else { 4u32 });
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

    // `N` (260ms fade + <=8pt shift) runs ONLY when `X` shared-element is not active
    // and `is_reduced_motion()` is false.
    let enter_opacity = animated_value(1.0);
    let enter_y = animated_value(0.0);
    if untracked(store::detail_transition_kind) == DetailTransitionKind::Navigation
        && !untracked(is_reduced_motion)
    {
        enter_opacity.set(0.0);
        enter_y.set(NAVIGATION_SHIFT_PT);
        enter_opacity.timing(1.0, NAVIGATION_MS, Easing::EaseOut);
        enter_y.timing(0.0, NAVIGATION_MS, Easing::EaseOut);
    }
    effect(move || {
        if is_reduced_motion() {
            enter_opacity.set(1.0);
            enter_y.set(0.0);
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

    view()
        .test_id("detail-screen")
        .flex_1()
        .h_full()
        .relative()
        .bind_opacity(&enter_opacity)
        .bind_translate_y(&enter_y)
        // Edge-to-Edge Detail top bar extending behind the status bar/notch on mobile
        .child(
            view()
                .w_full()
                .bg(move || theme().sidebar)
                .border_b_1()
                .border_color(move || border_color(BorderRole::Subtle))
                .pt(move || {
                    if is_mobile {
                        px(safe_insets().top + 4.0)
                    } else {
                        px(12.0)
                    }
                })
                .pb_2()
                .pl(move || px(page_horizontal_padding().0))
                .pr(move || px(page_horizontal_padding().1))
                .flex_row()
                .items_center()
                .justify_between()
                .gap_2()
                .child(if is_mobile {
                    mobile_touch_icon(
                        icons::ARROW_LEFT,
                        move || SharedString::from(t("DetailBack")),
                        || false,
                        store::go_back_from_detail,
                    )
                    .into_element()
                } else {
                    action_sm(
                        ButtonKind::Secondary,
                        move || SharedString::from(t("DetailBack")),
                        store::go_back_from_detail,
                    )
                    .into_element()
                })
                .child(
                    text(move || store::detail().map(|d| d.title).unwrap_or_default())
                        .flex_1()
                        .min_w(px(0.0))
                        .number_of_lines(1)
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || text_color_role(TextRole::Primary)),
                )
                .child(if is_mobile {
                    mobile_refresh_button(store::detail_loading, store::refresh_detail)
                        .into_element()
                } else {
                    action_busy(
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
                    )
                    .into_element()
                }),
        )
        .child(
            when(
                || store::detail_loading() && store::detail().is_none(),
                move || {
                    scroll().flex_1().w_full().child(
                        view()
                            .w_full()
                            .pt(px(if is_mobile { 12.0 } else { 16.0 }))
                            .pl(move || px(page_horizontal_padding().0))
                            .pr(move || px(page_horizontal_padding().1))
                            .pb(move || px(safe_insets().bottom + 24.0))
                            .gap_5()
                            .child(detail_hero_skeleton(is_mobile))
                            .child(chapter_tiles_skeleton(ch_w.get(), 12)),
                    )
                },
            )
            .otherwise(move || {
                let scroll_ref_lay = scroll_ref;
                when(
                    || store::detail().is_none() && store::detail_error().is_some(),
                    || {
                        view()
                            .flex_1()
                            .items_center()
                            .justify_center()
                            .gap_3()
                            .px_6()
                            .child(
                                text(move || store::detail_error().unwrap_or_default())
                                    .text_sm()
                                    .text_color(move || theme().destructive),
                            )
                            .child(action(
                                ButtonKind::Primary,
                                move || SharedString::from(t("Retry")),
                                store::refresh_detail,
                            ))
                    },
                )
                .otherwise(move || {
                    let scroll_ref_lay = scroll_ref_lay;
                    scroll()
                        .element_ref(&scroll_ref)
                        .flex_1()
                        .w_full()
                        .on_scroll(|e: &ScrollEvent| {
                            if let Some(d) = untracked(store::detail) {
                                let k = format!(
                                    "detail:{}:{}",
                                    d.content_type.key_prefix(),
                                    d.path_word
                                );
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
                                let next_cols = (((inner_w + 8.0) / (next + 8.0)).floor() as u32)
                                    .max(1);
                                if ch_cols.get_untracked() != next_cols {
                                    ch_cols.set(next_cols);
                                }
                            }
                            if let Some(d) = untracked(store::detail) {
                                let k = format!(
                                    "detail:{}:{}",
                                    d.content_type.key_prefix(),
                                    d.path_word
                                );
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
                                .pl(move || px(page_horizontal_padding().0))
                                .pr(move || px(page_horizontal_padding().1))
                                .gap_5()
                                .pb(move || {
                                    let base = safe_insets().bottom + 24.0;
                                    if select_mode.get() {
                                        px(base + 120.0)
                                    } else {
                                        px(base)
                                    }
                                })
                                // 1) Hero card stays mounted continuously (preserving `X` cover node across preview -> full detail hydration)
                                .child(when(
                                    || store::detail().is_some(),
                                    move || {
                                        detail_hero_card(
                                            is_mobile,
                                            select_mode,
                                            selected_ids,
                                            range_mode,
                                            range_anchor,
                                        )
                                    },
                                ))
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
                                // 3) Chapters section — decoupled loading skeleton & error retry
                                .child(dynamic(move || {
                                    let Some(d) = store::detail() else {
                                        return view().into_element();
                                    };
                                    let ct = d.content_type;
                                    let pw = d.path_word;
                                    let title = d.title;
                                    let cover = d.cover;
                                    let chapters = store::detail_chapters();
                                    let ch_loading = store::detail_chapters_loading();
                                    let ch_error = store::detail_chapters_error();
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
                                                .child(icons::svg_icon(
                                                    icons::LIST,
                                                    15.0,
                                                    move || theme().primary,
                                                ))
                                                .child(
                                                    text(move || {
                                                        let lbl = if ct == ContentType::Novel {
                                                            t("DetailVolumes")
                                                        } else {
                                                            t("DetailChapters")
                                                        };
                                                        if ch_loading && total_chs == 0 {
                                                            lbl.to_owned()
                                                        } else {
                                                            format!("{lbl} ({total_chs})")
                                                        }
                                                    })
                                                    .text_sm()
                                                    .tabular_nums()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(move || {
                                                        text_color_role(TextRole::Primary)
                                                    }),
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

                                    let mut ch_section =
                                        view().w_full().gap_2p5().child(header_row);

                                    if ch_loading {
                                        return ch_section
                                            .child(chapter_tiles_skeleton(ch_w.get(), 12))
                                            .into_element();
                                    }

                                    if chapters.is_empty() {
                                        if let Some(err_msg) = ch_error {
                                            return ch_section
                                                .child(
                                                    card()
                                                        .test_id("detail-chapters-error")
                                                        .p_3()
                                                        .flex_row()
                                                        .flex_wrap()
                                                        .items_center()
                                                        .justify_between()
                                                        .gap_2()
                                                        .child(
                                                            text(err_msg)
                                                                .flex_1()
                                                                .min_w(px(120.0))
                                                                .text_xs()
                                                                .text_color(move || {
                                                                    theme().destructive
                                                                }),
                                                        )
                                                        .child(action_sm(
                                                            ButtonKind::Primary,
                                                            move || SharedString::from(t("Retry")),
                                                            store::retry_detail_chapters,
                                                        )),
                                                )
                                                .into_element();
                                        }
                                        return ch_section
                                            .child(
                                                text(move || t("DetailEmptyChapters"))
                                                    .text_xs()
                                                    .text_color(move || {
                                                        text_color_role(TextRole::Secondary)
                                                    }),
                                            )
                                            .into_element();
                                    }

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
                                            filter_chip(
                                                move || active,
                                                label,
                                                move || {
                                                    active_bucket.set(b_idx);
                                                    range_anchor.set(None);
                                                },
                                            )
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
                                            let mut row =
                                                view().flex_row().items_center().gap_1p5();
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
                                                        horizontal_fading_scroll(14.0)
                                                            .flex_1()
                                                            .min_w(px(0.0))
                                                            .child(row),
                                                    )
                                                    .child(view().flex_shrink_0().child(
                                                        filter_chip(
                                                            || false,
                                                            "▼",
                                                            move || bucket_expanded.set(true),
                                                        ),
                                                    )),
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

                                    let visible_slice = Rc::new(visible_slice);
                                    let visible_ids_list = Rc::clone(&visible_ids);
                                    let ch_grid = dynamic(move || {
                                        let cols = ch_cols.get().max(1);
                                        let slice_len = visible_slice.len();
                                        let slice_keys = Rc::clone(&visible_slice);
                                        let slice_row = Rc::clone(&visible_slice);
                                        let ids_row = Rc::clone(&visible_ids_list);
                                        let pw_row = pw.clone();
                                        let title_row = title.clone();
                                        let cover_row = cover.clone();
                                        list(
                                            move || slice_len,
                                            move |at| {
                                                let sr = Rc::clone(&slice_row);
                                                let ir = Rc::clone(&ids_row);
                                                let pwr = pw_row.clone();
                                                let tr = title_row.clone();
                                                let cr = cover_row.clone();
                                                view().w_full().pb_2().child(dynamic(move || {
                                                    let idx = at.index();
                                                    let Some(ch) = sr.get(idx).cloned() else {
                                                        return view().into_element();
                                                    };
                                                    chapter_tile(
                                                        ct,
                                                        pwr.clone(),
                                                        tr.clone(),
                                                        cr.clone(),
                                                        ch,
                                                        idx,
                                                        Rc::clone(&ir),
                                                        ch_w,
                                                        select_mode,
                                                        selected_ids,
                                                        range_mode,
                                                        range_anchor,
                                                        downloaded_set,
                                                        last_read_cid,
                                                    )
                                                    .into_element()
                                                }))
                                            },
                                        )
                                        .key(format!("detail-ch-grid-{cols}"))
                                        .keys(move || {
                                            slice_keys
                                                .iter()
                                                .map(|c| c.id.clone())
                                                .collect::<Vec<_>>()
                                        })
                                        .columns(cols)
                                        .column_gap(px(8.0))
                                        .viewport(ListViewport::Parent)
                                    });

                                    ch_section.child(ch_grid).into_element()
                                })),
                        )
                })
            }),
        )
        .child(floating_select_bar(
            select_mode,
            selected_ids,
            range_mode,
            range_anchor,
            reverse_order,
            active_bucket,
        ))
}
