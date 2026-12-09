//! Chapter tile cards and floating multi-select download action bar.

use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::db::models::{ChapterItem, ContentType};
use crate::store;
use crate::ui::{
    action_sm, action_sm_disabled, filter_chip, focus_ring, icons, metrics,
    page_horizontal_padding, radius, safe_insets, t, ButtonKind,
};

use super::ordered_bucket_chapters;

#[allow(clippy::too_many_arguments)]
pub(super) fn chapter_tile(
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

pub(super) fn floating_select_bar(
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