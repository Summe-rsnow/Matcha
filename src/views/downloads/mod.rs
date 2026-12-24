//! Local Downloads management screen:
//! - Top-level view groups all chapter tasks by work `(content_type, path_word)` with an overall
//!   progress bar, status summary, offline size, one-click Pause/Resume/Retry-Failed, and batch
//!   selection (Select All / Invert / Clear / Retry / Cancel / Delete).
//! - Clicking a work card drills into that work's chapter download detail list with full batch
//!   selection and per-chapter offline reading / retry / cancel / delete controls.

use std::collections::HashSet;

use bento::format::format_bytes;
use bento::shell::horizontal_fading_scroll;
use nsh_base::theme;
use nsh_core::prelude::*;

use crate::db::models::{ContentType, DownloadStatus};
use crate::store::{self, DownloadFilter};
use crate::ui::{
    BorderRole, ButtonKind, SurfaceRole, TextRole, ValueTone, action_sm, action_sm_disabled,
    border_color, card, filter_chip, metrics, page_horizontal_padding, status_badge, surface_color,
    t, text_color_role,
};

mod detail;
mod grouping;
mod list;

use detail::render_work_download_detail;
use grouping::{compute_offline_download_bytes, group_downloads, matches_filter};
use list::render_grouped_work_list;

pub(super) fn select_check_badge(checked: impl Fn() -> bool + Copy + 'static) -> impl IntoElement {
    view()
        .w(px(20.0))
        .h(px(20.0))
        .flex_shrink_0()
        .rounded(px(5.0))
        .border_1()
        .border_color(move || {
            if checked() {
                theme().primary
            } else {
                border_color(BorderRole::Strong)
            }
        })
        .bg(move || {
            if checked() {
                theme().primary
            } else {
                surface_color(SurfaceRole::Base)
            }
        })
        .items_center()
        .justify_center()
        .child(when(checked, || {
            text("✓")
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(move || theme().primary_foreground)
        }))
}

pub fn downloads_screen() -> impl IntoElement {
    let m = metrics();
    let is_mobile = m.is_mobile;
    let pad = m.page_padding;
    let scroll_ref = element_ref();
    let restored = stored(false);
    let selected_work: Signal<Option<(ContentType, String)>> = signal(None);
    let manage_mode = signal(false);
    let selected_keys: Signal<HashSet<String>> = signal(HashSet::new());

    let header_key = computed(move || (selected_work.get(), manage_mode.get()));

    view()
        .flex_1()
        .h_full()
        .pt(px(if is_mobile { 8.0 } else { pad }))
        .gap_3()
        .child(dynamic(move || {
            let (sel_opt, managing) = header_key.get();

            if let Some((sel_ct, sel_pw)) = sel_opt {
                let sel_pw_title = sel_pw.clone();
                let sel_pw_active = sel_pw.clone();
                let sel_pw_comp = sel_pw.clone();
                let sel_pw_comp_act = sel_pw.clone();
                let sel_pw_fail = sel_pw.clone();
                let sel_pw_fail_act = sel_pw.clone();
                let active_count = computed(move || {
                    store::downloads()
                        .iter()
                        .filter(|t| {
                            t.content_type == sel_ct
                                && t.path_word == sel_pw_active
                                && matches!(
                                    t.status,
                                    DownloadStatus::Queued | DownloadStatus::Downloading
                                )
                        })
                        .count()
                });
                let has_completed = computed(move || {
                    store::downloads().iter().any(|t| {
                        t.content_type == sel_ct
                            && t.path_word == sel_pw_comp
                            && t.status == DownloadStatus::Completed
                    })
                });
                let has_failed = computed(move || {
                    store::downloads().iter().any(|t| {
                        t.content_type == sel_ct
                            && t.path_word == sel_pw_fail
                            && matches!(
                                t.status,
                                DownloadStatus::Failed | DownloadStatus::Cancelled
                            )
                    })
                });

                view()
                    .px(px(pad))
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .flex_1()
                            .min_w(px(160.0))
                            .child(action_sm(
                                ButtonKind::Secondary,
                                move || SharedString::from(t("DetailBack")),
                                move || {
                                    manage_mode.set(false);
                                    selected_keys.set(HashSet::new());
                                    selected_work.set(None);
                                },
                            ))
                            .child(
                                text(move || {
                                    store::downloads()
                                        .into_iter()
                                        .find(|t| {
                                            t.content_type == sel_ct && t.path_word == sel_pw_title
                                        })
                                        .map(|t| t.work_title)
                                        .unwrap_or_else(|| sel_pw_title.clone())
                                })
                                .flex_1()
                                .min_w(px(0.0))
                                .number_of_lines(1)
                                .text_base()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || text_color_role(TextRole::Primary)),
                            ),
                    )
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap_1p5()
                            .child(when(
                                move || active_count.get() > 0,
                                move || {
                                    when(
                                        store::downloads_paused,
                                        || {
                                            action_sm(
                                                ButtonKind::Primary,
                                                move || SharedString::from(t("DownloadResumeAll")),
                                                store::resume_all_downloads,
                                            )
                                        },
                                    )
                                    .otherwise(|| {
                                        action_sm(
                                            ButtonKind::Secondary,
                                            move || SharedString::from(t("DownloadPauseAll")),
                                            store::pause_all_downloads,
                                        )
                                    })
                                },
                            ))
                            .child(when(
                                move || has_completed.get(),
                                move || {
                                    let pw = sel_pw_comp_act.clone();
                                    action_sm_disabled(
                                        ButtonKind::Secondary,
                                        move || {
                                            SharedString::from(if store::exporting_downloads() {
                                                t("DownloadExporting")
                                            } else {
                                                t("DownloadSaveAllLocal")
                                            })
                                        },
                                        store::exporting_downloads,
                                        move || {
                                            let ids: Vec<String> = untracked(store::downloads)
                                                .into_iter()
                                                .filter(|t| {
                                                    t.content_type == sel_ct
                                                        && t.path_word == pw
                                                        && t.status == DownloadStatus::Completed
                                                })
                                                .map(|t| t.id)
                                                .collect();
                                            store::export_downloads_to_local(ids);
                                        },
                                    )
                                },
                            ))
                            .child(when(
                                move || has_failed.get(),
                                move || {
                                    let pw = sel_pw_fail_act.clone();
                                    action_sm(
                                        ButtonKind::Secondary,
                                        move || SharedString::from(t("DownloadRetryFailed")),
                                        move || {
                                            let ids: Vec<String> = untracked(store::downloads)
                                                .into_iter()
                                                .filter(|t| {
                                                    t.content_type == sel_ct
                                                        && t.path_word == pw
                                                        && matches!(
                                                            t.status,
                                                            DownloadStatus::Failed
                                                                | DownloadStatus::Cancelled
                                                        )
                                                })
                                                .map(|t| t.id)
                                                .collect();
                                            store::retry_downloads_batch(ids);
                                        },
                                    )
                                },
                            ))
                            .child(action_sm(
                                if managing {
                                    ButtonKind::Primary
                                } else {
                                    ButtonKind::Ghost
                                },
                                move || {
                                    SharedString::from(if managing {
                                        t("DownloadDoneManage")
                                    } else {
                                        t("DownloadManage")
                                    })
                                },
                                move || {
                                    let next = !manage_mode.get_untracked();
                                    manage_mode.set(next);
                                    selected_keys.set(HashSet::new());
                                },
                            )),
                    )
                    .into_element()
            } else {
                let active_total = computed(|| {
                    store::downloads()
                        .iter()
                        .filter(|t| {
                            matches!(
                                t.status,
                                DownloadStatus::Queued | DownloadStatus::Downloading
                            )
                        })
                        .count()
                });
                let failed_total = computed(|| {
                    store::downloads()
                        .iter()
                        .filter(|t| {
                            matches!(t.status, DownloadStatus::Failed | DownloadStatus::Cancelled)
                        })
                        .count()
                });
                let has_any = computed(|| !store::downloads().is_empty());
                let offline_bytes = computed(compute_offline_download_bytes);

                when(
                    move || !is_mobile || has_any.get(),
                    move || {
                        let mut top_row = view()
                            .pl(move || px(page_horizontal_padding().0))
                            .pr(move || px(page_horizontal_padding().1))
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap_2();
                        if !is_mobile {
                            top_row = top_row.justify_between();
                        }
                        top_row
                            .child(
                                view()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_2()
                                    .child(when(
                                        move || !is_mobile,
                                        || {
                                            text(move || t("DownloadsTitle"))
                                                .role(AccessibilityRole::Header)
                                                .text_lg()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(move || {
                                                    text_color_role(TextRole::Primary)
                                                })
                                        },
                                    ))
                                    .child(when(
                                        move || active_total.get() > 0,
                                        move || {
                                            when(
                                                store::downloads_paused,
                                                move || {
                                                    status_badge(
                                                        move || {
                                                            SharedString::from(format!(
                                                                "{} {}",
                                                                active_total.get(),
                                                                t("DownloadPausedBadge")
                                                            ))
                                                        },
                                                        ValueTone::Warn,
                                                    )
                                                },
                                            )
                                            .otherwise(move || {
                                                status_badge(
                                                    move || {
                                                        SharedString::from(format!(
                                                            "{} {}",
                                                            active_total.get(),
                                                            t("DownloadStatusDownloading")
                                                        ))
                                                    },
                                                    ValueTone::Info,
                                                )
                                            })
                                        },
                                    ))
                                    .child(when(
                                        move || offline_bytes.get() > 0,
                                        move || {
                                            status_badge(
                                                move || {
                                                    SharedString::from(format_bytes(
                                                        offline_bytes.get(),
                                                    ))
                                                },
                                                ValueTone::Neutral,
                                            )
                                        },
                                    )),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_1p5()
                                    .child(when(
                                        move || active_total.get() > 0,
                                        move || {
                                            when(
                                                store::downloads_paused,
                                                || {
                                                    action_sm(
                                                        ButtonKind::Primary,
                                                        move || {
                                                            SharedString::from(t(
                                                                "DownloadResumeAll",
                                                            ))
                                                        },
                                                        store::resume_all_downloads,
                                                    )
                                                },
                                            )
                                            .otherwise(|| {
                                                action_sm(
                                                    ButtonKind::Secondary,
                                                    move || {
                                                        SharedString::from(t("DownloadPauseAll"))
                                                    },
                                                    store::pause_all_downloads,
                                                )
                                            })
                                        },
                                    ))
                                    .child(when(
                                        move || failed_total.get() > 0,
                                        || {
                                            action_sm(
                                                ButtonKind::Secondary,
                                                move || {
                                                    SharedString::from(t("DownloadRetryFailed"))
                                                },
                                                store::retry_all_failed_downloads,
                                            )
                                        },
                                    ))
                                    .child(when(
                                        move || has_any.get(),
                                        move || {
                                            action_sm(
                                                if managing {
                                                    ButtonKind::Primary
                                                } else {
                                                    ButtonKind::Secondary
                                                },
                                                move || {
                                                    SharedString::from(if managing {
                                                        t("DownloadDoneManage")
                                                    } else {
                                                        t("DownloadManage")
                                                    })
                                                },
                                                move || {
                                                    let next = !manage_mode.get_untracked();
                                                    manage_mode.set(next);
                                                    selected_keys.set(HashSet::new());
                                                },
                                            )
                                        },
                                    ))
                                    .child(when(
                                        || !bento::shell::is_mobile_platform(),
                                        || {
                                            action_sm(
                                                ButtonKind::Ghost,
                                                move || {
                                                    SharedString::from(t("DownloadOpenFolder"))
                                                },
                                                store::open_download_root,
                                            )
                                        },
                                    ))
                                    .child(when(
                                        move || has_any.get(),
                                        || {
                                            action_sm(
                                                ButtonKind::Ghost,
                                                move || {
                                                    SharedString::from(t("DownloadClearRecords"))
                                                },
                                                store::clear_finished_downloads,
                                            )
                                        },
                                    )),
                            )
                    },
                )
                .into_element()
            }
        }))
        .child(
            horizontal_fading_scroll(14.0).w_full().child(
                view()
                    .px(px(pad))
                    .flex_row()
                    .items_center()
                    .gap_1p5()
                    .child(filter_chip(
                        || store::download_filter() == DownloadFilter::All,
                        move || SharedString::from(t("BookshelfAll")),
                        || store::set_download_filter(DownloadFilter::All),
                    ))
                    .child(filter_chip(
                        || store::download_filter() == DownloadFilter::Active,
                        move || SharedString::from(t("DownloadFilterActive")),
                        || store::set_download_filter(DownloadFilter::Active),
                    ))
                    .child(filter_chip(
                        || store::download_filter() == DownloadFilter::Completed,
                        move || SharedString::from(t("DownloadFilterCompleted")),
                        || store::set_download_filter(DownloadFilter::Completed),
                    ))
                    .child(filter_chip(
                        || store::download_filter() == DownloadFilter::Failed,
                        move || SharedString::from(t("DownloadFilterFailed")),
                        || store::set_download_filter(DownloadFilter::Failed),
                    )),
            ),
        )
        // Batch selection toolbar (active in both grouped work view & chapter detail view)
        .child(dynamic(move || {
            if !manage_mode.get() {
                return view().into_element();
            }
            let f = store::download_filter();
            let cur_sel = selected_keys.get();
            let all_dls = store::downloads();

            let (all_visible_keys, selected_task_ids): (Vec<String>, Vec<String>) =
                if let Some((sel_ct, sel_pw)) = selected_work.get() {
                    let vis: Vec<_> = all_dls
                        .iter()
                        .filter(|t| {
                            t.content_type == sel_ct
                                && t.path_word == sel_pw
                                && matches_filter(t.status, f)
                        })
                        .collect();
                    let keys = vis.iter().map(|t| t.id.clone()).collect();
                    let tids = vis
                        .iter()
                        .filter(|t| cur_sel.contains(&t.id))
                        .map(|t| t.id.clone())
                        .collect();
                    (keys, tids)
                } else {
                    let groups: Vec<_> = group_downloads(all_dls)
                        .into_iter()
                        .filter(|g| g.tasks.iter().any(|t| matches_filter(t.status, f)))
                        .collect();
                    let keys = groups.iter().map(|g| g.key.clone()).collect();
                    let mut tids = Vec::new();
                    for g in &groups {
                        if cur_sel.contains(&g.key) {
                            tids.extend(g.tasks.iter().map(|t| t.id.clone()));
                        }
                    }
                    (keys, tids)
                };

            let all_set: HashSet<String> = all_visible_keys.iter().cloned().collect();
            let sel_count = cur_sel.iter().filter(|k| all_set.contains(*k)).count();
            let all_keys_for_all = all_set.clone();
            let all_keys_for_inv = all_set;
            let tids_export: Vec<String> = selected_task_ids
                .iter()
                .filter(|id| {
                    store::downloads()
                        .iter()
                        .any(|t| &t.id == *id && t.status == DownloadStatus::Completed)
                })
                .cloned()
                .collect();
            let tids_retry = selected_task_ids.clone();
            let tids_cancel = selected_task_ids.clone();
            let tids_del = selected_task_ids;

            view()
                .px(px(pad))
                .child(
                    card()
                        .p_2p5()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            view()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap_1p5()
                                .child(action_sm(
                                    ButtonKind::Secondary,
                                    move || SharedString::from(t("DownloadSelectAll")),
                                    move || selected_keys.set(all_keys_for_all.clone()),
                                ))
                                .child(action_sm(
                                    ButtonKind::Ghost,
                                    move || SharedString::from(t("DownloadInvertSelect")),
                                    move || {
                                        selected_keys.update(|cur| {
                                            let next: HashSet<String> = all_keys_for_inv
                                                .iter()
                                                .filter(|k| !cur.contains(*k))
                                                .cloned()
                                                .collect();
                                            *cur = next;
                                        });
                                    },
                                ))
                                .child(action_sm(
                                    ButtonKind::Ghost,
                                    move || SharedString::from(t("DownloadClearSelect")),
                                    move || selected_keys.set(HashSet::new()),
                                ))
                                .child(status_badge(
                                    move || SharedString::from(format!("{sel_count}")),
                                    ValueTone::Info,
                                )),
                        )
                        .child(
                            view()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap_1p5()
                                .child(action_sm_disabled(
                                    ButtonKind::Secondary,
                                    move || {
                                        SharedString::from(if store::exporting_downloads() {
                                            t("DownloadExporting")
                                        } else {
                                            t("DownloadSaveSelected")
                                        })
                                    },
                                    {
                                        let empty = tids_export.is_empty();
                                        move || empty || store::exporting_downloads()
                                    },
                                    move || {
                                        if !tids_export.is_empty() {
                                            store::export_downloads_to_local(tids_export.clone());
                                        }
                                    },
                                ))
                                .child(bento::ui::action_sm_disabled(
                                    ButtonKind::Primary,
                                    move || SharedString::from(t("DownloadRetrySelected")),
                                    {
                                        let empty = tids_retry.is_empty();
                                        move || empty
                                    },
                                    move || {
                                        if !tids_retry.is_empty() {
                                            store::retry_downloads_batch(tids_retry.clone());
                                            selected_keys.set(HashSet::new());
                                        }
                                    },
                                ))
                                .child(bento::ui::action_sm_disabled(
                                    ButtonKind::Secondary,
                                    move || SharedString::from(t("DownloadCancelSelected")),
                                    {
                                        let empty = tids_cancel.is_empty();
                                        move || empty
                                    },
                                    move || {
                                        if !tids_cancel.is_empty() {
                                            store::cancel_downloads_batch(tids_cancel.clone());
                                            selected_keys.set(HashSet::new());
                                        }
                                    },
                                ))
                                .child(bento::ui::action_sm_disabled(
                                    ButtonKind::Destructive,
                                    move || SharedString::from(t("DownloadDeleteSelected")),
                                    {
                                        let empty = tids_del.is_empty();
                                        move || empty
                                    },
                                    move || {
                                        if !tids_del.is_empty() {
                                            store::delete_downloads_batch(tids_del.clone(), true);
                                            selected_keys.set(HashSet::new());
                                        }
                                    },
                                )),
                        ),
                )
                .into_element()
        }))
        .child(
            scroll()
                .element_ref(&scroll_ref)
                .flex_1()
                .w_full()
                .on_scroll(|e: &ScrollEvent| store::set_scroll_offset("downloads", e.offset.y.0))
                .on_layout(move |_: &Bounds<Points>| {
                    if !restored.get() {
                        restored.replace(true);
                        let y = store::scroll_offset("downloads");
                        if y > 0.5 {
                            scroll_ref.scroll_to(point(px(0.0), px(y)), false);
                        }
                    }
                })
                .child(dynamic(move || {
                    if let Some((sel_ct, sel_pw)) = selected_work.get() {
                        render_work_download_detail(
                            sel_ct,
                            sel_pw,
                            pad,
                            is_mobile,
                            manage_mode,
                            selected_keys,
                        )
                        .into_element()
                    } else {
                        render_grouped_work_list(pad, selected_work, manage_mode, selected_keys)
                            .into_element()
                    }
                })),
        )
}
