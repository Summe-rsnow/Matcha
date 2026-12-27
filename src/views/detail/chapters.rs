//! Chapter tile cards and slim floating multi-select download action bar (Bento 2.0 & Motion 2.0).

use std::collections::HashSet;
use std::rc::Rc;

use nsh_base::{button as base_button, theme};
use nsh_core::prelude::*;

use crate::db::models::{ChapterItem, ContentType};
use crate::store;
use crate::ui::{
    ActionSheetItem, BorderRole, ButtonKind, ControlRole, MotionToken, OVERLAY_ENTER_MS,
    OVERLAY_SHIFT_PT, PRESS_ICON_SCALE, RadiusTier, SurfaceRole, TextRole, border_color,
    control_color, effective_duration_for, effective_scale, filter_chip, focus_ring, icons,
    is_reduced_motion, metrics, page_horizontal_padding, radius_tier,
    responsive_action_sm_disabled, safe_insets, styled_menu, styled_menu_item, surface_color, t,
    text_color_role, tf,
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
        .min_h(px(if metrics().is_mobile { 48.0 } else { 34.0 }))
        .flex_shrink_0()
        .px_2p5()
        .py_2()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_1p5()
        .rounded(move || radius_tier(RadiusTier::Md))
        .border_1()
        .border_color(move || {
            if is_highlighted(&cid_border) {
                theme().primary
            } else {
                border_color(BorderRole::Subtle)
            }
        })
        .bg(move || {
            if is_highlighted(&cid_bg) {
                control_color(ControlRole::Selected)
            } else {
                surface_color(SurfaceRole::Raised)
            }
        })
        .hover(|s| {
            s.bg(move || control_color(ControlRole::Hover).opacity(0.45))
                .border_color(move || border_color(BorderRole::Focus))
        })
        .active(|s| s.bg(move || control_color(ControlRole::Pressed)))
        .transition_colors()
        .duration(move || effective_duration_for(MotionToken::Hover))
        .focus_visible(focus_ring)
        .on_long_press(move || {
            select_mode.set(true);
            selected_ids.update(|set| {
                set.insert(cid_long.clone());
            });
            range_anchor.set(Some(local_i));
        })
        .on_press(move || {
            if select_mode.get_untracked() {
                if range_mode.get_untracked() {
                    if let Some(a) = range_anchor.get_untracked() {
                        let (lo, hi) = if a <= local_i {
                            (a, local_i)
                        } else {
                            (local_i, a)
                        };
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
                .text_color(move || text_color_role(TextRole::Primary)),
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
            let enter_y = animated_value(0.0);
            let enter_opacity = animated_value(1.0);
            if !untracked(is_reduced_motion) {
                enter_y.set(OVERLAY_SHIFT_PT * 2.0);
                enter_opacity.set(0.0);
                enter_y.timing(0.0, OVERLAY_ENTER_MS, Easing::EaseOut);
                enter_opacity.timing(1.0, OVERLAY_ENTER_MS, Easing::EaseOut);
            }
            let ey_r = enter_y;
            let eo_r = enter_opacity;
            effect(move || {
                if is_reduced_motion() {
                    ey_r.set(0.0);
                    eo_r.set(1.0);
                }
            });

            let is_mobile = metrics().is_mobile;
            let select_bucket_all = move || {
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
            };
            let select_undownloaded = move || {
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
                        if !store::is_chapter_downloaded(d.content_type, &d.path_word, &c.id) {
                            set.insert(c.id);
                        }
                    }
                });
            };
            let invert_bucket = move || {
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
            };

            let more_tools = if is_mobile {
                base_button()
                    .on_press(move || {
                        store::open_action_sheet(t("DetailMoreActions"), None, move || {
                            vec![
                                ActionSheetItem::new(t("DownloadSelectRange"), select_bucket_all)
                                    .with_icon(icons::CHECK_SQUARE),
                                ActionSheetItem::new(
                                    t("DownloadSelectUndownloaded"),
                                    select_undownloaded,
                                )
                                .with_icon(icons::DOWNLOAD),
                                ActionSheetItem::new(t("DownloadInvertSelect"), invert_bucket)
                                    .with_icon(icons::REFRESH),
                            ]
                        });
                    })
                    .accessibility_label(move || Some(SharedString::from(t("DetailMoreActions"))))
                    .w(px(48.0))
                    .h(px(48.0))
                    .flex_shrink_0()
                    .rounded(move || radius_tier(RadiusTier::Full))
                    .items_center()
                    .justify_center()
                    .hover(|s| s.bg(move || control_color(ControlRole::Hover)))
                    .active(|s| {
                        s.bg(move || control_color(ControlRole::Pressed))
                            .scale(move || effective_scale(PRESS_ICON_SCALE))
                    })
                    .transition()
                    .ease_out()
                    .duration(move || effective_duration_for(MotionToken::Hover))
                    .focus_visible(focus_ring)
                    .child(icons::svg_icon(icons::MORE_HORIZONTAL, 18.0, move || {
                        text_color_role(TextRole::Primary)
                    }))
                    .into_element()
            } else {
                styled_menu()
                    .trigger(
                        view()
                            .role(AccessibilityRole::Button)
                            .focusable(true)
                            .label(move || SharedString::from(t("DetailMoreActions")))
                            .w(px(32.0))
                            .h(px(32.0))
                            .flex_shrink_0()
                            .rounded(move || radius_tier(RadiusTier::Full))
                            .items_center()
                            .justify_center()
                            .hover(|s| s.bg(move || control_color(ControlRole::Hover)))
                            .focus_visible(focus_ring)
                            .child(icons::svg_icon(icons::MORE_HORIZONTAL, 16.0, move || {
                                text_color_role(TextRole::Secondary)
                            })),
                    )
                    .child(styled_menu_item(
                        move || SharedString::from(t("DownloadSelectRange")),
                        select_bucket_all,
                    ))
                    .child(styled_menu_item(
                        move || SharedString::from(t("DownloadSelectUndownloaded")),
                        select_undownloaded,
                    ))
                    .child(styled_menu_item(
                        move || SharedString::from(t("DownloadInvertSelect")),
                        invert_bucket,
                    ))
                    .into_element()
            };

            let cancel_btn = base_button()
                .on_press(move || {
                    select_mode.set(false);
                    selected_ids.set(HashSet::new());
                    range_mode.set(false);
                    range_anchor.set(None);
                })
                .accessibility_label(move || Some(SharedString::from(t("DownloadCancel"))))
                .w(px(if is_mobile { 48.0 } else { 32.0 }))
                .h(px(if is_mobile { 48.0 } else { 32.0 }))
                .flex_shrink_0()
                .rounded(move || radius_tier(RadiusTier::Full))
                .items_center()
                .justify_center()
                .hover(|s| s.bg(move || control_color(ControlRole::Hover)))
                .active(|s| {
                    s.bg(move || control_color(ControlRole::Pressed))
                        .scale(move || effective_scale(PRESS_ICON_SCALE))
                })
                .transition()
                .ease_out()
                .duration(move || effective_duration_for(MotionToken::Hover))
                .focus_visible(focus_ring)
                .child(icons::svg_icon(
                    icons::CLOSE,
                    if is_mobile { 18.0 } else { 15.0 },
                    move || text_color_role(TextRole::Secondary),
                ));

            view()
                .test_id("detail-floating-select-bar")
                .absolute()
                .bottom_0()
                .left_0()
                .right_0()
                .z_index(25)
                .pl(move || {
                    px(safe_insets()
                        .bottom_corner_horizontal()
                        .0
                        .max(page_horizontal_padding().0))
                })
                .pr(move || {
                    px(safe_insets()
                        .bottom_corner_horizontal()
                        .1
                        .max(page_horizontal_padding().1))
                })
                .pb(move || px(safe_insets().bottom + 12.0))
                .pt_2()
                .bg(move || surface_color(SurfaceRole::Overlay))
                .border_t_1()
                .border_color(move || border_color(BorderRole::Subtle))
                .shadow_lg()
                .bind_translate_y(&enter_y)
                .bind_opacity(&enter_opacity)
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap_1p5()
                                .min_w(px(0.0))
                                .child(
                                    text(move || {
                                        let count_s = selected_ids.with(HashSet::len).to_string();
                                        tf("DownloadSelectedCount", &[("count", &count_s)])
                                    })
                                    .number_of_lines(1)
                                    .text_xs()
                                    .tabular_nums()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || text_color_role(TextRole::Primary)),
                                )
                                .child(filter_chip(
                                    move || range_mode.get(),
                                    move || SharedString::from(t("DownloadRangeMode")),
                                    move || {
                                        let next = !range_mode.get_untracked();
                                        range_mode.set(next);
                                        range_anchor.set(None);
                                    },
                                ))
                                .child(more_tools),
                        )
                        .child(
                            view()
                                .flex_shrink_0()
                                .flex_row()
                                .items_center()
                                .gap_1p5()
                                .child(responsive_action_sm_disabled(
                                    ButtonKind::Primary,
                                    move || SharedString::from(t("DownloadSelected")),
                                    move || selected_ids.with(HashSet::is_empty),
                                    move || {
                                        let Some(d) = untracked(store::detail) else {
                                            return;
                                        };
                                        let sel = selected_ids.get_untracked();
                                        let chosen: Vec<_> = untracked(store::detail_chapters)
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
                                ))
                                .child(cancel_btn),
                        ),
                )
        },
    )
}
