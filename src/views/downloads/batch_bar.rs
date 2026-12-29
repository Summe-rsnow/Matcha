//! Floating bottom batch-management toolbar for the Downloads screen.

use std::collections::HashSet;

use bento::shell::horizontal_fading_scroll;
use nsh_core::prelude::*;

use crate::db::models::DownloadStatus;
use crate::store;
use crate::ui::{
    BorderRole, ButtonKind, OVERLAY_ENTER_MS, OVERLAY_SHIFT_PT, SurfaceRole, ValueTone,
    border_color, is_reduced_motion, page_horizontal_padding, responsive_action_sm,
    responsive_action_sm_disabled, safe_insets, status_badge, surface_color, t, tf,
};

use super::controls::confirm_delete_tasks;
use super::grouping::{group_downloads, matches_filter};

pub(super) fn floating_batch_manage_bar(
    is_mobile: bool,
    selected_keys: Signal<HashSet<String>>,
) -> impl IntoElement {
    when(store::downloads_manage_mode, move || {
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

        view()
            .test_id("downloads-batch-bar")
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
            .pt_2p5()
            .bg(move || surface_color(SurfaceRole::Overlay))
            .border_t_1()
            .border_color(move || border_color(BorderRole::Subtle))
            .shadow_lg()
            .bind_translate_y(&enter_y)
            .bind_opacity(&enter_opacity)
            .child(dynamic(move || {
                let cur_sel = selected_keys.get();
                let all_dls = store::downloads();

                let (all_visible_keys, selected_task_ids): (Vec<String>, Vec<String>) =
                    if let Some((sel_ct, sel_pw)) = store::downloads_selected_work() {
                        let f = store::download_filter();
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
                        let groups = group_downloads(all_dls);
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
                let sel_count_s = sel_count.to_string();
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
                let tids_del = selected_task_ids;
                let del_count_s = tids_del.len().to_string();

                let left_group = view()
                    .flex_row()
                    .items_center()
                    .gap_1p5()
                    .child(responsive_action_sm(
                        ButtonKind::Secondary,
                        move || SharedString::from(t("DownloadSelectAll")),
                        move || selected_keys.set(all_keys_for_all.clone()),
                    ))
                    .child(responsive_action_sm(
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
                    .child(status_badge(
                        move || {
                            SharedString::from(tf(
                                "DownloadSelectedCount",
                                &[("count", &sel_count_s)],
                            ))
                        },
                        ValueTone::Info,
                    ));

                let export_empty = tids_export.is_empty();
                let retry_empty = tids_retry.is_empty();
                let del_empty = tids_del.is_empty();

                let right_group = view()
                    .flex_row()
                    .items_center()
                    .gap_1p5()
                    .child(responsive_action_sm_disabled(
                        ButtonKind::Secondary,
                        move || {
                            SharedString::from(if store::exporting_downloads() {
                                t("DownloadExporting")
                            } else {
                                t("DownloadSaveSelected")
                            })
                        },
                        move || export_empty || store::exporting_downloads(),
                        move || {
                            if !tids_export.is_empty() {
                                store::export_downloads_to_local(tids_export.clone());
                            }
                        },
                    ))
                    .child(responsive_action_sm_disabled(
                        ButtonKind::Primary,
                        move || SharedString::from(t("DownloadRetrySelected")),
                        move || retry_empty,
                        move || {
                            if !tids_retry.is_empty() {
                                store::retry_downloads_batch(tids_retry.clone());
                                selected_keys.set(HashSet::new());
                            }
                        },
                    ))
                    .child(responsive_action_sm_disabled(
                        ButtonKind::Destructive,
                        move || SharedString::from(t("DownloadDeleteSelected")),
                        move || del_empty,
                        move || {
                            let ids = tids_del.clone();
                            let desc = tf("DownloadDeleteConfirmDesc", &[("count", &del_count_s)]);
                            confirm_delete_tasks(ids, desc, move || {
                                selected_keys.set(HashSet::new());
                            });
                        },
                    ))
                    .child(responsive_action_sm(
                        ButtonKind::Ghost,
                        move || SharedString::from(t("DownloadDoneManage")),
                        move || {
                            store::set_downloads_manage_mode(false);
                            selected_keys.set(HashSet::new());
                        },
                    ));

                if is_mobile {
                    view()
                        .w_full()
                        .gap_2()
                        .child(
                            view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .child(left_group),
                        )
                        .child(horizontal_fading_scroll(12.0).w_full().child(right_group))
                        .into_element()
                } else {
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(left_group)
                        .child(right_group)
                        .into_element()
                }
            }))
    })
}
