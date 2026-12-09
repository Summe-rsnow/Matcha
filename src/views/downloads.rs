//! Local Downloads management screen:
//! - Top-level view groups all chapter tasks by work `(content_type, path_word)` with an overall
//!   progress bar, status summary, offline size, one-click Pause/Resume/Retry-Failed, and batch
//!   selection (Select All / Invert / Clear / Retry / Cancel / Delete).
//! - Clicking a work card drills into that work's chapter download detail list with full batch
//!   selection and per-chapter offline reading / retry / cancel / delete controls.

use std::collections::{BTreeMap, HashSet};

use bento::format::format_bytes;
use nsh_base::{button as base_button, theme};
use nsh_core::prelude::*;

use crate::db::models::{ContentType, DownloadStatus, DownloadTask};
use crate::i18n::Locale;
use crate::store::{self, DownloadFilter};
use crate::ui::{
    action_sm, action_sm_disabled, bottom_scroll_clearance, card, content_type_badge_with_text,
    empty_state, filter_chip, focus_ring, icons, metrics, page_horizontal_padding, progress_bar,
    remote_cover_image, status_badge, t, ButtonKind, ValueTone, MOTION_INSTANT_MS,
};

struct WorkDownloadGroup {
    key: String,
    content_type: ContentType,
    path_word: String,
    work_title: String,
    work_cover: String,
    tasks: Vec<DownloadTask>,
    completed: usize,
    active: usize,
    failed: usize,
    total_bytes: u64,
    overall_pct: f32,
}

fn work_group_key(ct: ContentType, pw: &str) -> String {
    format!("{}:{pw}", ct.key_prefix())
}

fn task_bytes(t: &DownloadTask) -> u64 {
    if t.status != DownloadStatus::Completed {
        return 0;
    }
    t.total_bytes
}

fn compute_offline_download_bytes() -> u64 {
    store::downloads().iter().map(task_bytes).sum()
}

fn group_downloads(tasks: Vec<DownloadTask>) -> Vec<WorkDownloadGroup> {
    let mut by_work: BTreeMap<(u8, String), Vec<DownloadTask>> = BTreeMap::new();
    for task in tasks {
        let ct_key = match task.content_type {
            ContentType::Manga => 0u8,
            ContentType::Novel => 1u8,
        };
        by_work
            .entry((ct_key, task.path_word.clone()))
            .or_default()
            .push(task);
    }

    let mut groups: Vec<WorkDownloadGroup> = by_work
        .into_values()
        .map(|mut list| {
            list.sort_by(|a, b| {
                a.created_at
                    .cmp(&b.created_at)
                    .then_with(|| a.chapter_name.cmp(&b.chapter_name))
            });
            let first = &list[0];
            let total_n = list.len();
            let mut completed = 0usize;
            let mut active = 0usize;
            let mut failed = 0usize;
            let mut total_bytes = 0u64;
            let mut progress_units = 0.0_f32;

            for t in &list {
                match t.status {
                    DownloadStatus::Completed => {
                        completed += 1;
                        progress_units += 1.0;
                        total_bytes = total_bytes.saturating_add(task_bytes(t));
                    }
                    DownloadStatus::Downloading => {
                        active += 1;
                        if t.total > 0 {
                            progress_units += (t.progress as f32 / t.total as f32).clamp(0.0, 1.0);
                        }
                    }
                    DownloadStatus::Queued => {
                        active += 1;
                    }
                    DownloadStatus::Failed | DownloadStatus::Cancelled => {
                        failed += 1;
                    }
                }
            }

            let overall_pct = if total_n > 0 {
                ((progress_units / total_n as f32) * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            };

            WorkDownloadGroup {
                key: work_group_key(first.content_type, &first.path_word),
                content_type: first.content_type,
                path_word: first.path_word.clone(),
                work_title: first.work_title.clone(),
                work_cover: first.work_cover.clone(),
                tasks: list,
                completed,
                active,
                failed,
                total_bytes,
                overall_pct,
            }
        })
        .collect();

    groups.sort_by(|a, b| {
        (b.active > 0)
            .cmp(&(a.active > 0))
            .then_with(|| a.work_title.cmp(&b.work_title))
    });
    groups
}

fn matches_filter(status: DownloadStatus, f: DownloadFilter) -> bool {
    match f {
        DownloadFilter::All => true,
        DownloadFilter::Active => {
            matches!(status, DownloadStatus::Queued | DownloadStatus::Downloading)
        }
        DownloadFilter::Completed => status == DownloadStatus::Completed,
        DownloadFilter::Failed => {
            matches!(status, DownloadStatus::Failed | DownloadStatus::Cancelled)
        }
    }
}

fn select_check_badge(checked: bool) -> impl IntoElement {
    view()
        .w(px(20.0))
        .h(px(20.0))
        .flex_shrink_0()
        .rounded(px(5.0))
        .border_1()
        .border_color(move || if checked { theme().primary } else { theme().input })
        .bg(move || {
            if checked {
                theme().primary
            } else {
                theme().background
            }
        })
        .items_center()
        .justify_center()
        .child(when(move || checked, || {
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

    view()
        .flex_1()
        .h_full()
        .pt(px(if is_mobile { 8.0 } else { pad }))
        .gap_3()
        .child(dynamic(move || {
            let paused = store::downloads_paused();
            let managing = manage_mode.get();
            let all_dls = store::downloads();

            if let Some((sel_ct, sel_pw)) = selected_work.get() {
                let work_tasks: Vec<_> = all_dls
                    .into_iter()
                    .filter(|t| t.content_type == sel_ct && t.path_word == sel_pw)
                    .collect();
                let title = work_tasks
                    .first()
                    .map(|t| t.work_title.clone())
                    .unwrap_or_else(|| sel_pw.clone());
                let active_count = work_tasks
                    .iter()
                    .filter(|t| matches!(t.status, DownloadStatus::Queued | DownloadStatus::Downloading))
                    .count();
                let completed_ids: Vec<String> = work_tasks
                    .iter()
                    .filter(|t| t.status == DownloadStatus::Completed)
                    .map(|t| t.id.clone())
                    .collect();
                let has_completed = !completed_ids.is_empty();
                let failed_ids: Vec<String> = work_tasks
                    .iter()
                    .filter(|t| matches!(t.status, DownloadStatus::Failed | DownloadStatus::Cancelled))
                    .map(|t| t.id.clone())
                    .collect();
                let has_failed = !failed_ids.is_empty();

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
                                text(title)
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .number_of_lines(1)
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || theme().foreground),
                            ),
                    )
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap_1p5()
                            .child(when(
                                move || active_count > 0,
                                move || {
                                    if paused {
                                        action_sm(
                                            ButtonKind::Primary,
                                            move || SharedString::from(t("DownloadResumeAll")),
                                            store::resume_all_downloads,
                                        )
                                        .into_element()
                                    } else {
                                        action_sm(
                                            ButtonKind::Secondary,
                                            move || SharedString::from(t("DownloadPauseAll")),
                                            store::pause_all_downloads,
                                        )
                                        .into_element()
                                    }
                                },
                            ))
                            .child(when(
                                move || has_completed,
                                move || {
                                    let ids = completed_ids.clone();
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
                                        move || store::export_downloads_to_local(ids.clone()),
                                    )
                                },
                            ))
                            .child(when(
                                move || has_failed,
                                move || {
                                    let ids = failed_ids.clone();
                                    action_sm(
                                        ButtonKind::Secondary,
                                        move || SharedString::from(t("DownloadRetryFailed")),
                                        move || store::retry_downloads_batch(ids.clone()),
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
                let active_total = all_dls
                    .iter()
                    .filter(|t| matches!(t.status, DownloadStatus::Queued | DownloadStatus::Downloading))
                    .count();
                let failed_total = all_dls
                    .iter()
                    .filter(|t| matches!(t.status, DownloadStatus::Failed | DownloadStatus::Cancelled))
                    .count();
                let has_any = !all_dls.is_empty();
                let (pad_l, pad_r) = page_horizontal_padding();

                // On mobile when there are no download tasks at all, collapse the top
                // action row completely so filter chips start immediately with zero wasted space.
                if is_mobile && !has_any {
                    return view().into_element();
                }

                let mut top_row = view()
                    .pl(px(pad_l))
                    .pr(px(pad_r))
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
                                        .text_color(move || theme().foreground)
                                },
                            ))
                            .child(when(
                                move || active_total > 0,
                                move || {
                                    if paused {
                                        status_badge(
                                            move || {
                                                SharedString::from(format!(
                                                    "{active_total} {}",
                                                    t("DownloadPausedBadge")
                                                ))
                                            },
                                            ValueTone::Warn,
                                        )
                                        .into_element()
                                    } else {
                                        status_badge(
                                            move || {
                                                SharedString::from(format!(
                                                    "{active_total} {}",
                                                    t("DownloadStatusDownloading")
                                                ))
                                            },
                                            ValueTone::Info,
                                        )
                                        .into_element()
                                    }
                                },
                            ))
                            .child(when(
                                || compute_offline_download_bytes() > 0,
                                || {
                                    status_badge(
                                        || {
                                            SharedString::from(format_bytes(
                                                compute_offline_download_bytes(),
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
                                move || active_total > 0,
                                move || {
                                    if paused {
                                        action_sm(
                                            ButtonKind::Primary,
                                            move || SharedString::from(t("DownloadResumeAll")),
                                            store::resume_all_downloads,
                                        )
                                        .into_element()
                                    } else {
                                        action_sm(
                                            ButtonKind::Secondary,
                                            move || SharedString::from(t("DownloadPauseAll")),
                                            store::pause_all_downloads,
                                        )
                                        .into_element()
                                    }
                                },
                            ))
                            .child(when(
                                move || failed_total > 0,
                                || {
                                    action_sm(
                                        ButtonKind::Secondary,
                                        move || SharedString::from(t("DownloadRetryFailed")),
                                        store::retry_all_failed_downloads,
                                    )
                                },
                            ))
                            .child(when(
                                move || has_any,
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
                                        move || SharedString::from(t("DownloadOpenFolder")),
                                        store::open_download_root,
                                    )
                                },
                            ))
                            .child(when(
                                move || has_any,
                                || {
                                    action_sm(
                                        ButtonKind::Ghost,
                                        move || SharedString::from(t("DownloadClearRecords")),
                                        store::clear_finished_downloads,
                                    )
                                },
                            )),
                    )
                    .into_element()
            }
        }))
        .child(
            view()
                .px(px(pad))
                .flex_row()
                .flex_wrap()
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
                    let f = store::download_filter();
                    let managing = manage_mode.get();
                    let cur_sel = selected_keys.get();
                    if let Some((sel_ct, sel_pw)) = selected_work.get() {
                        render_work_download_detail(
                            sel_ct,
                            &sel_pw,
                            f,
                            pad,
                            is_mobile,
                            managing,
                            &cur_sel,
                            selected_keys,
                        )
                    } else {
                        render_grouped_work_list(
                            f,
                            pad,
                            selected_work,
                            managing,
                            &cur_sel,
                            selected_keys,
                        )
                    }
                })),
        )
}

fn render_grouped_work_list(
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

    let is_zh = store::locale() == Locale::ZhCn;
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
        let (status_txt, status_tone) = if g.active > 0 {
            if paused {
                (
                    if is_zh {
                        format!("已暂停 {}/{total}", g.completed)
                    } else {
                        format!("Paused {}/{total}", g.completed)
                    },
                    ValueTone::Warn,
                )
            } else {
                (
                    if is_zh {
                        format!("下载中 {}/{total}", g.completed)
                    } else {
                        format!("Downloading {}/{total}", g.completed)
                    },
                    ValueTone::Info,
                )
            }
        } else if g.failed > 0 && g.completed == 0 {
            (t("DownloadStatusFailed").to_owned(), ValueTone::Bad)
        } else if g.failed > 0 {
            (
                if is_zh {
                    format!("已完成 {}/{total}（{} 失败）", g.completed, g.failed)
                } else {
                    format!("{}/{total} done ({} failed)", g.completed, g.failed)
                },
                ValueTone::Warn,
            )
        } else {
            (
                if is_zh {
                    format!("已完成 {total} 话")
                } else {
                    format!("{total} completed")
                },
                ValueTone::Ok,
            )
        };

        let meta_line = if g.total_bytes > 0 {
            if is_zh {
                format!("共 {total} 项 · 离线占用 {}", format_bytes(g.total_bytes))
            } else {
                format!("{total} items · {}", format_bytes(g.total_bytes))
            }
        } else if is_zh {
            format!("共 {total} 项 · 点击查看章节进度")
        } else {
            format!("{total} items · Tap to view chapters")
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

#[allow(clippy::too_many_arguments)]
fn render_work_download_detail(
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
