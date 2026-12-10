//! Virtualized per-work chapter download detail list (zero per-row local signals).

use std::collections::HashSet;

use nsh_base::{button as base_button, theme};
use nsh_core::prelude::*;

use crate::db::models::{ContentType, DownloadStatus, DownloadTask};
use crate::store;
use crate::ui::{
    action_sm, action_sm_disabled, bottom_scroll_clearance, empty_state, focus_ring,
    page_horizontal_padding, progress_bar, status_badge, t, ButtonKind, ValueTone,
};

use super::grouping::matches_filter;
use super::select_check_badge;

fn task_status_meta(status: DownloadStatus) -> (&'static str, ValueTone) {
    match status {
        DownloadStatus::Queued => ("DownloadStatusQueued", ValueTone::Neutral),
        DownloadStatus::Downloading => ("DownloadStatusDownloading", ValueTone::Info),
        DownloadStatus::Completed => ("DownloadStatusCompleted", ValueTone::Ok),
        DownloadStatus::Failed => ("DownloadStatusFailed", ValueTone::Bad),
        DownloadStatus::Cancelled => ("DownloadStatusCancelled", ValueTone::Warn),
    }
}

fn task_actions(task: Memo<Option<DownloadTask>>) -> impl IntoElement {
    let status = move || {
        task.with(|opt| opt.as_ref().map_or(DownloadStatus::Queued, |t| t.status))
    };

    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_1p5()
        .flex_shrink_0()
        .child(dynamic(move || match status() {
            DownloadStatus::Queued | DownloadStatus::Downloading => action_sm(
                ButtonKind::Secondary,
                move || SharedString::from(t("DownloadCancel")),
                move || {
                    if let Some(t) = task.get_untracked() {
                        store::cancel_download(t.id);
                    }
                },
            )
            .into_element(),
            DownloadStatus::Completed => view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_1p5()
                .child(action_sm(
                    ButtonKind::Primary,
                    move || SharedString::from(t("DownloadReadOffline")),
                    move || {
                        if let Some(t) = task.get_untracked() {
                            store::open_downloaded_task(t);
                        }
                    },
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
                    move || {
                        if let Some(t) = task.get_untracked() {
                            store::export_downloads_to_local(vec![t.id]);
                        }
                    },
                ))
                .child(when(
                    || !bento::shell::is_mobile_platform(),
                    move || {
                        action_sm(
                            ButtonKind::Secondary,
                            move || SharedString::from(t("DownloadOpenFolder")),
                            move || {
                                if let Some(t) = task.get_untracked() {
                                    store::open_download_task_dir(t.id);
                                }
                            },
                        )
                    },
                ))
                .child(action_sm(
                    ButtonKind::Ghost,
                    move || SharedString::from(t("DownloadDeleteFiles")),
                    move || {
                        if let Some(t) = task.get_untracked() {
                            store::delete_download(t.id, true);
                        }
                    },
                ))
                .into_element(),
            DownloadStatus::Failed | DownloadStatus::Cancelled => view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_1p5()
                .child(action_sm(
                    ButtonKind::Primary,
                    move || SharedString::from(t("Retry")),
                    move || {
                        if let Some(t) = task.get_untracked() {
                            store::retry_download(t.id);
                        }
                    },
                ))
                .child(action_sm(
                    ButtonKind::Ghost,
                    move || SharedString::from(t("DownloadRemoveTask")),
                    move || {
                        if let Some(t) = task.get_untracked() {
                            store::delete_download(t.id, false);
                        }
                    },
                ))
                .into_element(),
        }))
}

pub(super) fn render_work_download_detail(
    sel_ct: ContentType,
    sel_pw: String,
    pad: f32,
    is_mobile: bool,
    manage_mode: Signal<bool>,
    selected_keys: Signal<HashSet<String>>,
) -> impl IntoElement {
    let tasks = computed(move || {
        let f = store::download_filter();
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
        list
    });

    let (pad_l, pad_r) = page_horizontal_padding();

    when(move || tasks.with(Vec::is_empty), move || {
        view()
            .px(px(pad))
            .py_12()
            .child(empty_state(
                move || SharedString::from(t("DownloadsEmpty")),
                move || SharedString::from(t("DownloadsEmptyDesc")),
            ))
    })
    .otherwise(move || {
        view()
            .w_full()
            .pl(px(pad_l))
            .pr(px(pad_r))
            .pb(move || px(bottom_scroll_clearance()))
            .child(
                virtual_list(
                    move || tasks.with(Vec::len),
                    move |at| {
                        // Zero per-row local signals: derive everything from `tasks` at `at.index()`.
                        let task =
                            computed(move || tasks.with(|list| list.get(at.index()).cloned()));
                        let is_checked = move || {
                            manage_mode.get()
                                && task.with(|opt| {
                                    opt.as_ref().is_some_and(|t| {
                                        selected_keys.with(|set| set.contains(&t.id))
                                    })
                                })
                        };
                        let is_active = move || {
                            task.with(|opt| {
                                opt.as_ref().is_some_and(|t| {
                                    matches!(
                                        t.status,
                                        DownloadStatus::Downloading | DownloadStatus::Queued
                                    )
                                })
                            })
                        };
                        let has_err = move || {
                            task.with(|opt| {
                                opt.as_ref().is_some_and(|t| {
                                    t.status == DownloadStatus::Failed && t.error.is_some()
                                })
                            })
                        };

                        let make_row = move || {
                            let mut info_col = view()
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
                                            text(move || {
                                                task.with(|opt| {
                                                    opt.as_ref()
                                                        .map(|t| {
                                                            if t.total > 0 {
                                                                format!(
                                                                    "{} · {}/{}",
                                                                    t.chapter_name,
                                                                    t.progress,
                                                                    t.total
                                                                )
                                                            } else {
                                                                t.chapter_name.clone()
                                                            }
                                                        })
                                                        .unwrap_or_default()
                                                })
                                            })
                                            .number_of_lines(1)
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(move || theme().foreground),
                                        )
                                        .child(status_badge(
                                            move || {
                                                let key = task.with(|opt| {
                                                    opt.as_ref().map_or(
                                                        "DownloadStatusQueued",
                                                        |t| task_status_meta(t.status).0,
                                                    )
                                                });
                                                SharedString::from(t(key))
                                            },
                                            move || {
                                                task.with(|opt| {
                                                    opt.as_ref().map_or(ValueTone::Neutral, |t| {
                                                        task_status_meta(t.status).1
                                                    })
                                                })
                                            },
                                        )),
                                )
                                .child(when(is_active, move || {
                                    progress_bar(
                                        move || {
                                            task.with(|opt| {
                                                opt.as_ref().map_or(0.0, |t| {
                                                    if t.total > 0 {
                                                        ((t.progress as f32 / t.total as f32)
                                                            * 100.0)
                                                            .clamp(0.0, 100.0)
                                                    } else {
                                                        0.0
                                                    }
                                                })
                                            })
                                        },
                                        None,
                                    )
                                }))
                                .child(when(has_err, move || {
                                    text(move || {
                                        task.with(|opt| {
                                            opt.as_ref()
                                                .and_then(|t| t.error.clone())
                                                .unwrap_or_default()
                                        })
                                    })
                                    .number_of_lines(1)
                                    .text_xs()
                                    .text_color(move || theme().destructive)
                                }));

                            if is_mobile {
                                info_col = info_col.child(when(
                                    move || !manage_mode.get(),
                                    move || view().pt_1().child(task_actions(task)),
                                ));
                            }

                            view()
                                .w_full()
                                .p_3()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap_3()
                                .rounded_xl()
                                .border_1()
                                .border_color(move || {
                                    if is_checked() {
                                        theme().primary
                                    } else {
                                        theme().border
                                    }
                                })
                                .bg(move || {
                                    if is_checked() {
                                        theme().accent
                                    } else {
                                        theme().card
                                    }
                                })
                                .child(
                                    view()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .flex_row()
                                        .items_center()
                                        .gap_3()
                                        .child(when(
                                            move || manage_mode.get(),
                                            move || select_check_badge(is_checked),
                                        ))
                                        .child(info_col),
                                )
                                .child(when(
                                    move || !is_mobile && !manage_mode.get(),
                                    move || task_actions(task),
                                ))
                        };

                        when(
                            move || manage_mode.get(),
                            move || {
                                base_button()
                                    .on_press(move || {
                                        if let Some(t) = task.get_untracked() {
                                            selected_keys.update(|set| {
                                                if !set.remove(&t.id) {
                                                    set.insert(t.id);
                                                }
                                            });
                                        }
                                    })
                                    .accessibility_label(move || {
                                        SharedString::from(task.with(|opt| {
                                            opt.as_ref()
                                                .map(|t| t.chapter_name.clone())
                                                .unwrap_or_default()
                                        }))
                                    })
                                    .w_full()
                                    .focus_visible(focus_ring)
                                    .child(make_row())
                            },
                        )
                        .otherwise(make_row)
                    },
                )
                .key("downloads-detail-list")
                .keys(move || {
                    tasks.with(|list| list.iter().map(|t| t.id.clone()).collect::<Vec<_>>())
                })
                .row_gap(px(8.0))
                .estimated_item_size(px(if is_mobile { 92.0 } else { 68.0 }))
                .viewport(ListViewport::Parent),
            )
    })
}
