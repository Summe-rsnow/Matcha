//! Local Downloads management screen:
//! - Minimal top bar with storage size badge, active count badge, and single `⋯` overflow menu.
//! - Top-level view groups chapter tasks by work `(content_type, path_word)` with quiet completed
//!   rows, concise abnormal indicators + quick retry, and active progress bars.
//! - Bottom-anchored floating batch manage bar with safe-area clearance and confirm dialogs.
//! - Work download detail drills into chapter rows with clean overflow menus and offline reading.

use std::collections::HashSet;

use bento::format::format_bytes;
use bento::shell::horizontal_fading_scroll;
use nsh_base::{button as base_button, theme};
use nsh_core::prelude::*;

use crate::db::models::{ContentType, DownloadStatus};
use crate::store::{self, DownloadFilter};
use crate::ui::{
    ActionSheetItem, ActionSheetTone, BorderRole, ButtonKind, ControlRole, MotionToken,
    OVERLAY_ENTER_MS, OVERLAY_SHIFT_PT, PRESS_ICON_SCALE, RadiusTier, SurfaceRole, TextRole,
    ValueTone, action_sm, action_sm_disabled, border_color, effective_duration_for,
    effective_scale, filter_chip, focus_ring, icons, is_reduced_motion, metrics,
    page_horizontal_padding, radius_tier, responsive_action_sm, responsive_action_sm_disabled,
    safe_insets, status_badge, styled_menu, styled_menu_item, styled_menu_separator, surface_color,
    t, text_color_role, tf,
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
            icons::svg_icon(icons::CHECK, 12.0, move || theme().primary_foreground)
        }))
}

pub(super) fn more_trigger_visual(is_mobile: bool, size: f32) -> View {
    view()
        .w(px(size))
        .h(px(size))
        .flex_shrink_0()
        .rounded(move || radius_tier(RadiusTier::Full))
        .items_center()
        .justify_center()
        .hover(|s| s.bg(control_color_hover))
        .child(icons::svg_icon(
            icons::MORE_HORIZONTAL,
            if is_mobile { 20.0 } else { 16.0 },
            move || text_color_role(TextRole::Secondary),
        ))
}

fn control_color_hover() -> AdaptiveColor {
    crate::ui::control_color(ControlRole::Hover)
}

pub(super) fn touch_icon_button(
    test_id: &'static str,
    icon_svg: &'static str,
    a11y_label: impl Fn() -> SharedString + 'static,
    size: f32,
    icon_size: f32,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    base_button()
        .test_id(test_id)
        .on_press(on_press)
        .accessibility_label(move || Some(a11y_label()))
        .w(px(size))
        .h(px(size))
        .flex_shrink_0()
        .rounded(move || radius_tier(RadiusTier::Full))
        .items_center()
        .justify_center()
        .hover(|s| s.bg(control_color_hover))
        .active(|s| {
            s.bg(move || crate::ui::control_color(ControlRole::Pressed))
                .scale(move || effective_scale(PRESS_ICON_SCALE))
        })
        .transition()
        .ease_out()
        .duration(move || effective_duration_for(MotionToken::Hover))
        .focus_visible(focus_ring)
        .child(icons::svg_icon(icon_svg, icon_size, move || {
            text_color_role(TextRole::Primary)
        }))
}

pub(super) fn confirm_clear_records() {
    store::open_confirm_dialog(
        t("DownloadClearRecordsConfirmTitle"),
        t("DownloadClearRecordsConfirmDesc"),
        t("DownloadClearRecords"),
        ButtonKind::Destructive,
        true,
        store::clear_finished_downloads,
    );
}

pub(super) fn confirm_delete_tasks(ids: Vec<String>, desc: String, on_done: impl Fn() + 'static) {
    if ids.is_empty() {
        return;
    }
    store::open_confirm_dialog(
        t("DownloadDeleteConfirmTitle"),
        desc,
        t("DownloadDeleteFiles"),
        ButtonKind::Destructive,
        true,
        move || {
            store::delete_downloads_batch(ids.clone(), true);
            on_done();
        },
    );
}

pub(super) fn confirm_remove_task(id: String, name: String) {
    store::open_confirm_dialog(
        t("DownloadRemoveTaskConfirmTitle"),
        tf("DownloadRemoveTaskConfirmDesc", &[("name", &name)]),
        t("DownloadRemoveTask"),
        ButtonKind::Destructive,
        true,
        move || {
            store::delete_download(id.clone(), false);
        },
    );
}

fn open_list_more_sheet(
    active_total: usize,
    failed_total: usize,
    has_any: bool,
    selected_keys: Signal<HashSet<String>>,
) {
    store::open_action_sheet(t("DownloadsTitle"), None, move || {
        let mut items = Vec::new();
        if has_any {
            let managing = untracked(store::downloads_manage_mode);
            items.push(
                ActionSheetItem::new(
                    if managing {
                        t("DownloadDoneManage")
                    } else {
                        t("DownloadManage")
                    },
                    move || {
                        let next = !untracked(store::downloads_manage_mode);
                        store::set_downloads_manage_mode(next);
                        selected_keys.set(HashSet::new());
                    },
                )
                .with_icon(icons::CHECK_SQUARE),
            );
        }
        if active_total > 0 {
            let paused = store::downloads_paused();
            items.push(
                ActionSheetItem::new(
                    if paused {
                        t("DownloadResumeAll")
                    } else {
                        t("DownloadPauseAll")
                    },
                    move || {
                        if paused {
                            store::resume_all_downloads();
                        } else {
                            store::pause_all_downloads();
                        }
                    },
                )
                .with_icon(if paused { icons::PLAY } else { icons::STOP }),
            );
        }
        if failed_total > 0 {
            items.push(
                ActionSheetItem::new(t("DownloadRetryFailed"), store::retry_all_failed_downloads)
                    .with_icon(icons::REFRESH),
            );
        }
        if has_any {
            items.push(
                ActionSheetItem::new(t("DownloadClearRecords"), confirm_clear_records)
                    .with_icon(icons::TRASH)
                    .with_tone(ActionSheetTone::Destructive),
            );
        }
        items
    });
}

fn open_detail_more_sheet(
    sel_ct: ContentType,
    sel_pw: String,
    active_count: usize,
    has_failed: bool,
    selected_keys: Signal<HashSet<String>>,
) {
    let title = store::downloads()
        .into_iter()
        .find(|t| t.content_type == sel_ct && t.path_word == sel_pw)
        .map(|t| t.work_title)
        .unwrap_or_else(|| sel_pw.clone());
    store::open_action_sheet(title, None, move || {
        let managing = untracked(store::downloads_manage_mode);
        let mut items = vec![
            ActionSheetItem::new(
                if managing {
                    t("DownloadDoneManage")
                } else {
                    t("DownloadManage")
                },
                move || {
                    let next = !untracked(store::downloads_manage_mode);
                    store::set_downloads_manage_mode(next);
                    selected_keys.set(HashSet::new());
                },
            )
            .with_icon(icons::CHECK_SQUARE),
        ];
        if active_count > 0 {
            let paused = store::downloads_paused();
            items.push(
                ActionSheetItem::new(
                    if paused {
                        t("DownloadResumeAll")
                    } else {
                        t("DownloadPauseAll")
                    },
                    move || {
                        if paused {
                            store::resume_all_downloads();
                        } else {
                            store::pause_all_downloads();
                        }
                    },
                )
                .with_icon(if paused { icons::PLAY } else { icons::STOP }),
            );
        }
        if has_failed {
            let pw_fail = sel_pw.clone();
            items.push(
                ActionSheetItem::new(t("DownloadRetryFailed"), move || {
                    let ids: Vec<String> = untracked(store::downloads)
                        .into_iter()
                        .filter(|t| {
                            t.content_type == sel_ct
                                && t.path_word == pw_fail
                                && matches!(
                                    t.status,
                                    DownloadStatus::Failed | DownloadStatus::Cancelled
                                )
                        })
                        .map(|t| t.id)
                        .collect();
                    store::retry_downloads_batch(ids);
                })
                .with_icon(icons::REFRESH),
            );
        }
        items
    });
}

fn floating_batch_manage_bar(
    is_mobile: bool,
    selected_work: Signal<Option<(ContentType, String)>>,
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
                    if let Some((sel_ct, sel_pw)) = selected_work.get() {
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

pub fn downloads_screen() -> impl IntoElement {
    let m = metrics();
    let is_mobile = m.is_mobile;
    let pad = m.page_padding;
    let scroll_ref = element_ref();
    let restored = stored(false);
    let selected_work: Signal<Option<(ContentType, String)>> = signal(None);
    let selected_keys: Signal<HashSet<String>> = signal(HashSet::new());

    // Self-heal idle queued downloads whenever the user visits the Downloads screen.
    store::ensure_download_scheduler_running();

    effect(move || {
        if !store::downloads_manage_mode() {
            selected_keys.set(HashSet::new());
        }
    });

    let header_key = computed(move || (selected_work.get(), store::downloads_manage_mode()));

    view()
        .flex_1()
        .h_full()
        .relative()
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
                let sel_pw_sheet = sel_pw;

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

                let back_btn = if is_mobile {
                    touch_icon_button(
                        "downloads-detail-back",
                        icons::ARROW_LEFT,
                        move || SharedString::from(t("DetailBack")),
                        48.0,
                        20.0,
                        move || {
                            store::set_downloads_manage_mode(false);
                            store::set_download_filter(DownloadFilter::All);
                            selected_keys.set(HashSet::new());
                            selected_work.set(None);
                        },
                    )
                    .into_element()
                } else {
                    action_sm(
                        ButtonKind::Secondary,
                        move || SharedString::from(t("DetailBack")),
                        move || {
                            store::set_downloads_manage_mode(false);
                            store::set_download_filter(DownloadFilter::All);
                            selected_keys.set(HashSet::new());
                            selected_work.set(None);
                        },
                    )
                    .into_element()
                };

                let title_el = text(move || {
                    store::downloads()
                        .into_iter()
                        .find(|t| t.content_type == sel_ct && t.path_word == sel_pw_title)
                        .map(|t| t.work_title)
                        .unwrap_or_else(|| sel_pw_title.clone())
                })
                .flex_1()
                .min_w(px(0.0))
                .number_of_lines(1)
                .truncate()
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || text_color_role(TextRole::Primary));

                let right_actions = if is_mobile {
                    view()
                        .flex_shrink_0()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .child(when(
                            move || has_completed.get(),
                            move || {
                                let pw = sel_pw_comp_act.clone();
                                responsive_action_sm_disabled(
                                    ButtonKind::Primary,
                                    move || {
                                        SharedString::from(if store::exporting_downloads() {
                                            t("DownloadExporting")
                                        } else {
                                            t("DownloadSaveLocal")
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
                        .child(touch_icon_button(
                            "downloads-detail-more",
                            icons::MORE_HORIZONTAL,
                            move || SharedString::from(t("DownloadMoreActions")),
                            48.0,
                            20.0,
                            move || {
                                open_detail_more_sheet(
                                    sel_ct,
                                    sel_pw_sheet.clone(),
                                    active_count.get_untracked(),
                                    has_failed.get_untracked(),
                                    selected_keys,
                                );
                            },
                        ))
                        .into_element()
                } else {
                    view()
                        .flex_shrink_0()
                        .flex_row()
                        .items_center()
                        .gap_1p5()
                        .child(when(
                            move || active_count.get() > 0,
                            move || {
                                when(store::downloads_paused, || {
                                    action_sm(
                                        ButtonKind::Primary,
                                        move || SharedString::from(t("DownloadResumeAll")),
                                        store::resume_all_downloads,
                                    )
                                })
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
                                let next = !untracked(store::downloads_manage_mode);
                                store::set_downloads_manage_mode(next);
                                selected_keys.set(HashSet::new());
                            },
                        ))
                        .into_element()
                };

                view()
                    .w_full()
                    .pl(move || px(page_horizontal_padding().0))
                    .pr(move || px(page_horizontal_padding().1))
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(back_btn)
                    .child(title_el)
                    .child(right_actions)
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

                let more_btn = if is_mobile {
                    touch_icon_button(
                        "downloads-more-menu",
                        icons::MORE_HORIZONTAL,
                        move || SharedString::from(t("DownloadMoreActions")),
                        48.0,
                        20.0,
                        move || {
                            open_list_more_sheet(
                                active_total.get_untracked(),
                                failed_total.get_untracked(),
                                has_any.get_untracked(),
                                selected_keys,
                            );
                        },
                    )
                    .into_element()
                } else {
                    styled_menu()
                        .trigger(
                            more_trigger_visual(false, 32.0)
                                .test_id("downloads-more-menu")
                                .role(AccessibilityRole::Button)
                                .focusable(true)
                                .label(move || SharedString::from(t("DownloadMoreActions")))
                                .focus_visible(focus_ring),
                        )
                        .child(styled_menu_item(
                            move || {
                                SharedString::from(if managing {
                                    t("DownloadDoneManage")
                                } else {
                                    t("DownloadManage")
                                })
                            },
                            move || {
                                let next = !untracked(store::downloads_manage_mode);
                                store::set_downloads_manage_mode(next);
                                selected_keys.set(HashSet::new());
                            },
                        ))
                        .child(when(
                            move || active_total.get() > 0,
                            || {
                                styled_menu_item(
                                    move || {
                                        SharedString::from(if store::downloads_paused() {
                                            t("DownloadResumeAll")
                                        } else {
                                            t("DownloadPauseAll")
                                        })
                                    },
                                    || {
                                        if store::downloads_paused() {
                                            store::resume_all_downloads();
                                        } else {
                                            store::pause_all_downloads();
                                        }
                                    },
                                )
                            },
                        ))
                        .child(when(
                            move || failed_total.get() > 0,
                            || {
                                styled_menu_item(
                                    move || SharedString::from(t("DownloadRetryFailed")),
                                    store::retry_all_failed_downloads,
                                )
                            },
                        ))
                        .child(styled_menu_separator())
                        .child(styled_menu_item(
                            move || SharedString::from(t("DownloadOpenFolder")),
                            store::open_download_root,
                        ))
                        .child(when(
                            move || has_any.get(),
                            || {
                                styled_menu_item(
                                    move || SharedString::from(t("DownloadClearRecords")),
                                    confirm_clear_records,
                                )
                            },
                        ))
                        .into_element()
                };

                view()
                    .w_full()
                    .pl(move || px(page_horizontal_padding().0))
                    .pr(move || px(page_horizontal_padding().1))
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        view()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(when(
                                move || !is_mobile,
                                || {
                                    text(move || t("DownloadsTitle"))
                                        .role(AccessibilityRole::Header)
                                        .text_lg()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(move || text_color_role(TextRole::Primary))
                                },
                            ))
                            .child(when(
                                move || offline_bytes.get() > 0,
                                move || {
                                    status_badge(
                                        move || {
                                            SharedString::from(format_bytes(offline_bytes.get()))
                                        },
                                        ValueTone::Neutral,
                                    )
                                },
                            ))
                            .child(when(
                                move || active_total.get() > 0,
                                move || {
                                    status_badge(
                                        move || {
                                            let key = match store::download_engine_mode() {
                                                store::DownloadEngineMode::PausedByUser => {
                                                    "DownloadPausedBadge"
                                                }
                                                store::DownloadEngineMode::PausedByBackground => {
                                                    "DownloadBgPausedBadge"
                                                }
                                                store::DownloadEngineMode::RetryingBackoff => {
                                                    "DownloadRetryingBadge"
                                                }
                                                store::DownloadEngineMode::Idle
                                                | store::DownloadEngineMode::Running => {
                                                    "DownloadStatusDownloading"
                                                }
                                            };
                                            SharedString::from(format!(
                                                "{} {}",
                                                active_total.get(),
                                                t(key)
                                            ))
                                        },
                                        move || match store::download_engine_mode() {
                                            store::DownloadEngineMode::PausedByUser
                                            | store::DownloadEngineMode::PausedByBackground => {
                                                ValueTone::Warn
                                            }
                                            store::DownloadEngineMode::RetryingBackoff
                                            | store::DownloadEngineMode::Idle
                                            | store::DownloadEngineMode::Running => ValueTone::Info,
                                        },
                                    )
                                },
                            )),
                    )
                    .child(more_btn)
                    .into_element()
            }
        }))
        .child(when(
            move || selected_work.get().is_some(),
            || {
                horizontal_fading_scroll(14.0).w_full().child(
                    view()
                        .test_id("downloads-detail-filter-bar")
                        .pl(move || px(page_horizontal_padding().0))
                        .pr(move || px(page_horizontal_padding().1))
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
                )
            },
        ))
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
                        render_work_download_detail(sel_ct, sel_pw, pad, is_mobile, selected_keys)
                            .into_element()
                    } else {
                        render_grouped_work_list(pad, is_mobile, selected_work, selected_keys)
                            .into_element()
                    }
                })),
        )
        .child(floating_batch_manage_bar(
            is_mobile,
            selected_work,
            selected_keys,
        ))
}
