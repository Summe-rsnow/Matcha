//! Per-work chapter download detail list with batch & per-chapter controls.

use std::collections::HashSet;

use nsh_base::{button as base_button, theme};
use nsh_core::prelude::*;

use crate::db::models::{ContentType, DownloadStatus};
use crate::store::{self, DownloadFilter};
use crate::ui::{
    action_sm, action_sm_disabled, bottom_scroll_clearance, card, empty_state, focus_ring,
    page_horizontal_padding, progress_bar, status_badge, t, ButtonKind, ValueTone,
};

use super::grouping::matches_filter;
use super::select_check_badge;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_work_download_detail(
    sel_ct: ContentType,
    sel_pw: &str,
    f: DownloadFilter,
    pad: f32,
    is_mobile: bool,
    managing: bool,
    cur_sel: &HashSet<String>,
    selected_keys: Signal<HashSet<String>>,
) -> AnyElement {
    let mut list: Vec<_> = store::downloads()
        .into_iter()
        .filter(|t| {
            t.content_type == sel_ct && t.path_word == sel_pw && matches_filter(t.status, f)
        })
        .collect();
    list.sort_by(|a, b| {
        a.created_at
            .cmp(&b.created_at)
            .then_with(|| a.chapter_name.cmp(&b.chapter_name))
    });

    if list.is_empty() {
        return view()
            .px(px(pad))
            .py_12()
            .child(empty_state(
                move || SharedString::from(t("DownloadsEmpty")),
                move || SharedString::from(t("DownloadsEmptyDesc")),
            ))
            .into_element();
    }

    let (pad_l, pad_r) = page_horizontal_padding();
    let mut col = view()
        .w_full()
        .pl(px(pad_l))
        .pr(px(pad_r))
        .gap_2()
        .pb(move || px(bottom_scroll_clearance()));
    for task in list {
        let tid = task.id.clone();
        let is_checked = cur_sel.contains(&tid);
        let id_cancel = task.id.clone();
        let id_retry = task.id.clone();
        let id_open_dir = task.id.clone();
        let id_del = task.id.clone();
        let task_for_read = task.clone();
        let status = task.status;
        let progress = task.progress;
        let total = task.total;
        let pct = if total > 0 {
            ((progress as f32 / total as f32) * 100.0).clamp(0.0, 100.0)
        } else {
            0.0
        };
        let (status_key, status_tone) = match status {
            DownloadStatus::Queued => ("DownloadStatusQueued", ValueTone::Neutral),
            DownloadStatus::Downloading => ("DownloadStatusDownloading", ValueTone::Info),
            DownloadStatus::Completed => ("DownloadStatusCompleted", ValueTone::Ok),
            DownloadStatus::Failed => ("DownloadStatusFailed", ValueTone::Bad),
            DownloadStatus::Cancelled => ("DownloadStatusCancelled", ValueTone::Warn),
        };

        let mut info = view()
            .flex_1()
            .min_w(px(0.0))
            .gap_1()
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap_1p5()
                    .child(
                        text(if total > 0 {
                            format!("{} · {progress}/{total}", task.chapter_name)
                        } else {
                            task.chapter_name.clone()
                        })
                        .number_of_lines(1)
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || theme().foreground),
                    )
                    .child(status_badge(
                        move || SharedString::from(t(status_key)),
                        status_tone,
                    )),
            );

        if matches!(status, DownloadStatus::Downloading | DownloadStatus::Queued) {
            info = info.child(progress_bar(
                move || pct,
                Some(SharedString::from(task.chapter_name.clone())),
            ));
        }

        if let Some(ref err) = task.error {
            if status == DownloadStatus::Failed {
                info = info.child(
                    text(err.clone())
                        .number_of_lines(1)
                        .text_xs()
                        .text_color(move || theme().destructive),
                );
            }
        }

        if managing {
            col = col.child(
                base_button()
                    .on_press(move || {
                        selected_keys.update(|set| {
                            if !set.remove(&tid) {
                                set.insert(tid.clone());
                            }
                        });
                    })
                    .w_full()
                    .p_3()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .rounded_xl()
                    .border_1()
                    .border_color(move || if is_checked { theme().primary } else { theme().border })
                    .bg(move || if is_checked { theme().accent } else { theme().card })
                    .focus_visible(focus_ring)
                    .child(select_check_badge(is_checked))
                    .child(info),
            );
            continue;
        }

        let mut actions = view()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_1p5()
            .flex_shrink_0();
        match status {
            DownloadStatus::Queued | DownloadStatus::Downloading => {
                actions = actions.child(action_sm(
                    ButtonKind::Secondary,
                    move || SharedString::from(t("DownloadCancel")),
                    move || store::cancel_download(id_cancel.clone()),
                ));
            }
            DownloadStatus::Completed => {
                let id_export = task.id.clone();
                actions = actions
                    .child(action_sm(
                        ButtonKind::Primary,
                        move || SharedString::from(t("DownloadReadOffline")),
                        move || store::open_downloaded_task(task_for_read.clone()),
                    ))
                    .child(action_sm_disabled(
                        ButtonKind::Secondary,
                        move || {
                            SharedString::from(if store::exporting_downloads() {
                                t("DownloadExporting")
                            } else {
                                t("DownloadSaveLocal")
                            })
                        },
                        store::exporting_downloads,
                        move || store::export_downloads_to_local(vec![id_export.clone()]),
                    ))
                    .child(when(
                        || !bento::shell::is_mobile_platform(),
                        move || {
                            let id_open = id_open_dir.clone();
                            action_sm(
                                ButtonKind::Secondary,
                                move || SharedString::from(t("DownloadOpenFolder")),
                                move || store::open_download_task_dir(id_open.clone()),
                            )
                        },
                    ))
                    .child(action_sm(
                        ButtonKind::Ghost,
                        move || SharedString::from(t("DownloadDeleteFiles")),
                        move || store::delete_download(id_del.clone(), true),
                    ));
            }
            DownloadStatus::Failed | DownloadStatus::Cancelled => {
                actions = actions
                    .child(action_sm(
                        ButtonKind::Primary,
                        move || SharedString::from(t("Retry")),
                        move || store::retry_download(id_retry.clone()),
                    ))
                    .child(action_sm(
                        ButtonKind::Ghost,
                        move || SharedString::from(t("DownloadRemoveTask")),
                        move || store::delete_download(id_del.clone(), false),
                    ));
            }
        }

        if is_mobile {
            info = info.child(view().pt_1().child(actions));
            col = col.child(card().p_3().child(info));
        } else {
            col = col.child(
                card()
                    .p_3()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(info)
                    .child(actions),
            );
        }
    }

    col.into_element()
}