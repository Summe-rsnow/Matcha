//! Top-level grouped work list for the Downloads screen.

use std::collections::HashSet;

use bento::format::format_bytes;
use nsh_base::{button as base_button, theme};
use nsh_core::prelude::*;

use crate::db::models::{ContentType, DownloadStatus};
use crate::store::{self, DownloadFilter};
use crate::ui::{
    action_sm_disabled, bottom_scroll_clearance, content_type_badge_with_text, empty_state,
    focus_ring, icons, page_horizontal_padding, progress_bar, remote_cover_image, status_badge, t,
    ButtonKind, ValueTone, MOTION_INSTANT_MS,
};

use super::grouping::{group_downloads, matches_filter};
use super::select_check_badge;

pub(super) fn render_grouped_work_list(
    f: DownloadFilter,
    pad: f32,
    selected_work: Signal<Option<(ContentType, String)>>,
    managing: bool,
    cur_sel: &HashSet<String>,
    selected_keys: Signal<HashSet<String>>,
) -> AnyElement {
    let groups: Vec<_> = group_downloads(store::downloads())
        .into_iter()
        .filter(|g| g.tasks.iter().any(|t| matches_filter(t.status, f)))
        .collect();

    if groups.is_empty() {
        return view()
            .px(px(pad))
            .py_12()
            .child(empty_state(
                move || SharedString::from(t("DownloadsEmpty")),
                move || SharedString::from(t("DownloadsEmptyDesc")),
            ))
            .into_element();
    }

    let loc = store::locale();
    let paused = store::downloads_paused();
    let (pad_l, pad_r) = page_horizontal_padding();
    let mut col = view()
        .w_full()
        .pl(px(pad_l))
        .pr(px(pad_r))
        .gap_2p5()
        .pb(move || px(bottom_scroll_clearance()));

    for g in groups {
        let ct = g.content_type;
        let pw = g.path_word.clone();
        let g_key = g.key.clone();
        let is_checked = cur_sel.contains(&g_key);
        let total = g.tasks.len();
        let pct = g.overall_pct;
        let completed_s = g.completed.to_string();
        let total_s = total.to_string();
        let failed_s = g.failed.to_string();
        let (status_txt, status_tone) = if g.active > 0 {
            if paused {
                (
                    crate::i18n::tf(
                        loc,
                        "DownloadGroupPaused",
                        &[("completed", &completed_s), ("total", &total_s)],
                    ),
                    ValueTone::Warn,
                )
            } else {
                (
                    crate::i18n::tf(
                        loc,
                        "DownloadGroupDownloading",
                        &[("completed", &completed_s), ("total", &total_s)],
                    ),
                    ValueTone::Info,
                )
            }
        } else if g.failed > 0 && g.completed == 0 {
            (t("DownloadStatusFailed").to_owned(), ValueTone::Bad)
        } else if g.failed > 0 {
            (
                crate::i18n::tf(
                    loc,
                    "DownloadGroupPartialFailed",
                    &[
                        ("completed", &completed_s),
                        ("total", &total_s),
                        ("failed", &failed_s),
                    ],
                ),
                ValueTone::Warn,
            )
        } else {
            (
                crate::i18n::tf(loc, "DownloadGroupCompleted", &[("total", &total_s)]),
                ValueTone::Ok,
            )
        };

        let meta_line = if g.total_bytes > 0 {
            let size_s = format_bytes(g.total_bytes);
            crate::i18n::tf(
                loc,
                "DownloadGroupMetaWithBytes",
                &[("total", &total_s), ("size", &size_s)],
            )
        } else {
            crate::i18n::tf(loc, "DownloadGroupMetaTap", &[("total", &total_s)])
        };

        let mut info = view()
            .flex_1()
            .min_w(px(0.0))
            .gap_1p5()
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap_1p5()
                    .child(
                        text(g.work_title.clone())
                            .number_of_lines(1)
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().foreground),
                    )
                    .child(content_type_badge_with_text(ct))
                    .child(status_badge(status_txt, status_tone)),
            )
            .child(
                text(meta_line)
                    .number_of_lines(1)
                    .text_xs()
                    .text_color(move || theme().muted_foreground),
            );

        if g.active > 0 || g.completed < total {
            info = info.child(progress_bar(
                move || pct,
                Some(SharedString::from(g.work_title.clone())),
            ));
        }

        let g_key_cover = g_key.clone();
        let pw_detail = pw.clone();

        let cover_btn = base_button()
            .on_press(move || {
                if managing {
                    selected_keys.update(|set| {
                        if !set.remove(&g_key_cover) {
                            set.insert(g_key_cover.clone());
                        }
                    });
                } else {
                    store::open_detail(ct, pw_detail.clone());
                }
            })
            .accessibility_label(move || Some(SharedString::from(t("ContextOpenDetail"))))
            .w(px(56.0))
            .h(px(76.0))
            .flex_shrink_0()
            .rounded_md()
            .overflow_hidden()
            .border_1()
            .border_color(move || theme().border)
            .hover(|s| s.border_color(move || theme().primary))
            .focus_visible(focus_ring)
            .child(remote_cover_image(g.work_cover, ResizeMode::Cover));

        let mut right_btn = base_button()
            .on_press(move || {
                if managing {
                    selected_keys.update(|set| {
                        if !set.remove(&g_key) {
                            set.insert(g_key.clone());
                        }
                    });
                } else {
                    selected_keys.set(HashSet::new());
                    selected_work.set(Some((ct, pw.clone())));
                }
            })
            .flex_1()
            .min_w(px(0.0))
            .flex_row()
            .items_center()
            .gap_3()
            .focus_visible(focus_ring)
            .child(info);

        if !managing {
            right_btn = right_btn.child(
                view()
                    .flex_shrink_0()
                    .child(icons::svg_icon(icons::CHEVRON_RIGHT, 16.0, move || {
                        theme().muted_foreground
                    })),
            );
        }

        let mut row = view()
            .w_full()
            .p_3()
            .flex_row()
            .items_center()
            .gap_3()
            .rounded_xl()
            .border_1()
            .border_color(move || {
                if managing && is_checked {
                    theme().primary
                } else {
                    theme().border
                }
            })
            .bg(move || {
                if managing && is_checked {
                    theme().accent
                } else {
                    theme().card
                }
            })
            .hover(|s| s.border_color(move || theme().primary))
            .transition_colors()
            .duration(move || if reduce_motion() { 0.0 } else { MOTION_INSTANT_MS });

        if managing {
            row = row.child(select_check_badge(is_checked));
        }

        let completed_task_ids: Vec<String> = g
            .tasks
            .iter()
            .filter(|t| t.status == DownloadStatus::Completed)
            .map(|t| t.id.clone())
            .collect();
        let has_completed = !completed_task_ids.is_empty();

        row = row.child(cover_btn).child(right_btn);
        if !managing && has_completed {
            row = row.child(
                view().flex_shrink_0().child(action_sm_disabled(
                    ButtonKind::Secondary,
                    move || {
                        SharedString::from(if store::exporting_downloads() {
                            t("DownloadExporting")
                        } else {
                            t("DownloadSaveAllLocal")
                        })
                    },
                    store::exporting_downloads,
                    move || store::export_downloads_to_local(completed_task_ids.clone()),
                )),
            );
        }

        col = col.child(row);
    }

    col.into_element()
}