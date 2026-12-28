//! Virtualized per-work chapter download detail list (zero per-row local signals).

use std::collections::HashSet;

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::db::models::{ContentType, DownloadStatus, DownloadTask};
use crate::store;
use crate::ui::{
    ActionSheetItem, ActionSheetTone, BorderRole, ButtonKind, ControlRole, MotionToken, RadiusTier,
    SurfaceRole, TextRole, ValueTone, border_color, bottom_scroll_clearance,
    card_long_press_region, control_color, effective_duration_for, empty_state, focus_ring, icons,
    page_horizontal_padding, progress_bar, radius_tier, responsive_action_sm, status_badge,
    styled_menu, styled_menu_item, styled_menu_separator, surface_color, t, text_color_role, tf,
};

use super::grouping::matches_filter;
use super::{
    confirm_delete_tasks, confirm_remove_task, more_trigger_visual, select_check_badge,
    touch_icon_button,
};

fn task_status_meta(status: DownloadStatus) -> (&'static str, ValueTone) {
    match status {
        DownloadStatus::Queued => ("DownloadStatusQueued", ValueTone::Neutral),
        DownloadStatus::Downloading => ("DownloadStatusDownloading", ValueTone::Info),
        DownloadStatus::Completed => ("DownloadStatusCompleted", ValueTone::Ok),
        DownloadStatus::Failed => ("DownloadStatusFailed", ValueTone::Bad),
        DownloadStatus::Cancelled => ("DownloadStatusCancelled", ValueTone::Warn),
    }
}

fn open_task_action_sheet(task: DownloadTask) {
    let title = task.chapter_name.clone();
    let status = task.status;
    let id = task.id.clone();
    let err = task.error.clone().map(SharedString::from);

    store::open_action_sheet(title.clone(), err, move || match status {
        DownloadStatus::Completed => {
            let t_open = task.clone();
            let id_export = id.clone();
            let id_del = id.clone();
            let name_del = title.clone();
            vec![
                ActionSheetItem::new(t("DownloadReadOffline"), move || {
                    store::open_downloaded_task(t_open.clone());
                })
                .with_icon(icons::BOOK_OPEN)
                .with_tone(ActionSheetTone::Primary),
                ActionSheetItem::new(t("DownloadSaveLocal"), move || {
                    store::export_downloads_to_local(vec![id_export.clone()]);
                })
                .with_icon(icons::SAVE),
                ActionSheetItem::new(t("DownloadDeleteFiles"), move || {
                    let desc = tf("DownloadDeleteSingleConfirmDesc", &[("name", &name_del)]);
                    confirm_delete_tasks(vec![id_del.clone()], desc, || {});
                })
                .with_icon(icons::TRASH)
                .with_tone(ActionSheetTone::Destructive),
            ]
        }
        DownloadStatus::Failed | DownloadStatus::Cancelled => {
            let id_retry = id.clone();
            let id_rm = id.clone();
            let name_rm = title.clone();
            vec![
                ActionSheetItem::new(t("Retry"), move || {
                    store::retry_download(id_retry.clone());
                })
                .with_icon(icons::REFRESH)
                .with_tone(ActionSheetTone::Primary),
                ActionSheetItem::new(t("DownloadRemoveTask"), move || {
                    confirm_remove_task(id_rm.clone(), name_rm.clone());
                })
                .with_icon(icons::TRASH)
                .with_tone(ActionSheetTone::Destructive),
            ]
        }
        DownloadStatus::Queued | DownloadStatus::Downloading => {
            let id_cancel = id.clone();
            vec![
                ActionSheetItem::new(t("DownloadCancel"), move || {
                    store::cancel_download(id_cancel.clone());
                })
                .with_icon(icons::CLOSE)
                .with_tone(ActionSheetTone::Destructive),
            ]
        }
    });
}

fn task_more_control(task: Memo<Option<DownloadTask>>, is_mobile: bool) -> impl IntoElement {
    let status = move || task.with(|opt| opt.as_ref().map_or(DownloadStatus::Queued, |t| t.status));

    if is_mobile {
        touch_icon_button(
            "download-task-more",
            icons::MORE_HORIZONTAL,
            move || SharedString::from(t("DownloadMoreActions")),
            48.0,
            18.0,
            move || {
                if let Some(t) = task.get_untracked() {
                    open_task_action_sheet(t);
                }
            },
        )
        .into_element()
    } else {
        styled_menu()
            .trigger(
                more_trigger_visual(false, 28.0)
                    .test_id("download-task-more")
                    .role(AccessibilityRole::Button)
                    .focusable(true)
                    .label(move || SharedString::from(t("DownloadMoreActions")))
                    .focus_visible(focus_ring),
            )
            .child(when(
                move || status() == DownloadStatus::Completed,
                move || {
                    styled_menu_item(
                        move || SharedString::from(t("DownloadReadOffline")),
                        move || {
                            if let Some(t) = task.get_untracked() {
                                store::open_downloaded_task(t);
                            }
                        },
                    )
                },
            ))
            .child(when(
                move || status() == DownloadStatus::Completed,
                move || {
                    styled_menu_item(
                        move || {
                            SharedString::from(if store::exporting_downloads() {
                                t("DownloadExporting")
                            } else {
                                t("DownloadSaveLocal")
                            })
                        },
                        move || {
                            if let Some(t) = task.get_untracked() {
                                store::export_downloads_to_local(vec![t.id]);
                            }
                        },
                    )
                },
            ))
            .child(when(
                move || status() == DownloadStatus::Completed,
                move || {
                    styled_menu_item(
                        move || SharedString::from(t("DownloadOpenFolder")),
                        move || {
                            if let Some(t) = task.get_untracked() {
                                store::open_download_task_dir(t.id);
                            }
                        },
                    )
                },
            ))
            .child(when(
                move || status() == DownloadStatus::Completed,
                styled_menu_separator,
            ))
            .child(when(
                move || status() == DownloadStatus::Completed,
                move || {
                    styled_menu_item(
                        move || SharedString::from(t("DownloadDeleteFiles")),
                        move || {
                            if let Some(t) = task.get_untracked() {
                                let desc = tf(
                                    "DownloadDeleteSingleConfirmDesc",
                                    &[("name", &t.chapter_name)],
                                );
                                confirm_delete_tasks(vec![t.id], desc, || {});
                            }
                        },
                    )
                },
            ))
            .child(when(
                move || matches!(status(), DownloadStatus::Failed | DownloadStatus::Cancelled),
                move || {
                    styled_menu_item(
                        move || SharedString::from(t("DownloadRemoveTask")),
                        move || {
                            if let Some(t) = task.get_untracked() {
                                confirm_remove_task(t.id, t.chapter_name);
                            }
                        },
                    )
                },
            ))
            .into_element()
    }
}

pub(super) fn render_work_download_detail(
    sel_ct: ContentType,
    sel_pw: String,
    pad: f32,
    is_mobile: bool,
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

    when(
        move || tasks.with(Vec::is_empty),
        move || {
            view().px(px(pad)).py_12().child(empty_state(
                move || SharedString::from(t("DownloadsEmpty")),
                move || SharedString::from(t("DownloadsEmptyDesc")),
            ))
        },
    )
    .otherwise(move || {
        view()
            .w_full()
            .pl(move || px(page_horizontal_padding().0))
            .pr(move || px(page_horizontal_padding().1))
            .pb(move || {
                let extra = if store::downloads_manage_mode() {
                    96.0
                } else {
                    0.0
                };
                px(bottom_scroll_clearance() + extra)
            })
            .child(
                list(
                    move || tasks.with(Vec::len),
                    move |at| {
                        // Zero per-row local signals: derive everything from `tasks` at `at.index()`.
                        let task =
                            computed(move || tasks.with(|list| list.get(at.index()).cloned()));
                        let status = move || {
                            task.with(|opt| {
                                opt.as_ref().map_or(DownloadStatus::Queued, |t| t.status)
                            })
                        };
                        let is_checked = move || {
                            store::downloads_manage_mode()
                                && task.with(|opt| {
                                    opt.as_ref().is_some_and(|t| {
                                        selected_keys.with(|set| set.contains(&t.id))
                                    })
                                })
                        };
                        let is_active = move || {
                            matches!(
                                status(),
                                DownloadStatus::Downloading | DownloadStatus::Queued
                            )
                        };
                        let is_failed_or_cancelled = move || {
                            matches!(status(), DownloadStatus::Failed | DownloadStatus::Cancelled)
                        };
                        let has_err = move || {
                            task.with(|opt| {
                                opt.as_ref().is_some_and(|t| {
                                    t.status == DownloadStatus::Failed && t.error.is_some()
                                })
                            })
                        };

                        // Chapter title strictly full-width single-line truncated (never in flex_wrap).
                        let info_col = view()
                            .flex_1()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .gap_1()
                            .child(
                                text(move || {
                                    task.with(|opt| {
                                        opt.as_ref()
                                            .map(|t| {
                                                if t.total > 0 {
                                                    format!(
                                                        "{} · {}/{}",
                                                        t.chapter_name, t.progress, t.total
                                                    )
                                                } else {
                                                    t.chapter_name.clone()
                                                }
                                            })
                                            .unwrap_or_default()
                                    })
                                })
                                .w_full()
                                .min_w(px(0.0))
                                .number_of_lines(1)
                                .truncate()
                                .text_sm()
                                .tabular_nums()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || text_color_role(TextRole::Primary)),
                            )
                            // Show status badge only for non-completed chapters (quiet completed rows).
                            .child(when(
                                move || status() != DownloadStatus::Completed,
                                move || {
                                    view()
                                        .flex_row()
                                        .items_center()
                                        .gap_1p5()
                                        .child(status_badge(
                                            move || {
                                                SharedString::from(t(task_status_meta(status()).0))
                                            },
                                            move || task_status_meta(status()).1,
                                        ))
                                },
                            ))
                            .child(when(is_active, move || {
                                progress_bar(
                                    move || {
                                        task.with(|opt| {
                                            opt.as_ref().map_or(0.0, |t| {
                                                if t.total > 0 {
                                                    ((t.progress as f32 / t.total as f32) * 100.0)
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
                                .w_full()
                                .min_w(px(0.0))
                                .number_of_lines(1)
                                .truncate()
                                .text_xs()
                                .text_color(move || theme().destructive)
                            }));

                        let press_area = card_long_press_region(
                            move || {
                                task.with(|opt| {
                                    opt.as_ref()
                                        .map(|t| t.chapter_name.clone())
                                        .unwrap_or_default()
                                })
                            },
                            move || {
                                if let Some(t) = task.get_untracked() {
                                    if store::downloads_manage_mode() {
                                        selected_keys.update(|set| {
                                            if !set.remove(&t.id) {
                                                set.insert(t.id);
                                            }
                                        });
                                    } else if t.status == DownloadStatus::Completed {
                                        store::open_downloaded_task(t);
                                    }
                                }
                            },
                            move || {
                                if !store::downloads_manage_mode()
                                    && let Some(t) = task.get_untracked()
                                {
                                    open_task_action_sheet(t);
                                }
                            },
                            is_mobile,
                        )
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .rounded(move || radius_tier(RadiusTier::Md))
                        .child(when(store::downloads_manage_mode, move || {
                            select_check_badge(is_checked)
                        }))
                        .child(info_col);

                        let trailing = when(
                            move || !store::downloads_manage_mode(),
                            move || {
                                dynamic(move || match status() {
                                    DownloadStatus::Queued | DownloadStatus::Downloading => {
                                        touch_icon_button(
                                            "download-task-cancel",
                                            icons::CLOSE,
                                            move || SharedString::from(t("DownloadCancel")),
                                            if is_mobile { 48.0 } else { 28.0 },
                                            if is_mobile { 18.0 } else { 14.0 },
                                            move || {
                                                if let Some(t) = task.get_untracked() {
                                                    store::cancel_download(t.id);
                                                }
                                            },
                                        )
                                        .into_element()
                                    }
                                    DownloadStatus::Completed => {
                                        task_more_control(task, is_mobile).into_element()
                                    }
                                    DownloadStatus::Failed | DownloadStatus::Cancelled => view()
                                        .flex_shrink_0()
                                        .flex_row()
                                        .items_center()
                                        .gap_1()
                                        .child(responsive_action_sm(
                                            ButtonKind::Primary,
                                            move || SharedString::from(t("Retry")),
                                            move || {
                                                if let Some(t) = task.get_untracked() {
                                                    store::retry_download(t.id);
                                                }
                                            },
                                        ))
                                        .child(when(is_failed_or_cancelled, move || {
                                            task_more_control(task, is_mobile)
                                        }))
                                        .into_element(),
                                })
                            },
                        );

                        view()
                            .w_full()
                            .p_3()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .rounded(move || radius_tier(RadiusTier::Lg))
                            .border_1()
                            .border_color(move || {
                                if is_checked() {
                                    theme().primary
                                } else {
                                    border_color(BorderRole::Subtle)
                                }
                            })
                            .bg(move || {
                                if is_checked() {
                                    control_color(ControlRole::Selected)
                                } else {
                                    surface_color(SurfaceRole::Raised)
                                }
                            })
                            .hover(|s| {
                                s.bg(move || control_color(ControlRole::Hover).opacity(0.24))
                                    .border_color(move || border_color(BorderRole::Focus))
                            })
                            .transition_colors()
                            .duration(move || effective_duration_for(MotionToken::Hover))
                            .child(press_area)
                            .child(trailing)
                    },
                )
                .key("downloads-detail-list")
                .keys(move || {
                    tasks.with(|list| list.iter().map(|t| t.id.clone()).collect::<Vec<String>>())
                })
                .row_gap(px(8.0))
                .estimated_item_size(px(68.0))
                .viewport(ListViewport::Parent),
            )
    })
}
