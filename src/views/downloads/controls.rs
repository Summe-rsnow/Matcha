//! Shared download row buttons, confirmation dialogs, and mobile action sheets.

use std::collections::HashSet;

use nsh_base::{button as base_button, theme};
use nsh_core::prelude::*;

use crate::db::models::{ContentType, DownloadStatus};
use crate::store;
use crate::ui::{
    ActionSheetItem, ActionSheetTone, BorderRole, ButtonKind, ControlRole, MotionToken,
    PRESS_ICON_SCALE, RadiusTier, SurfaceRole, TextRole, border_color, effective_duration_for,
    effective_scale, focus_ring, icons, radius_tier, surface_color, t, text_color_role, tf,
};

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

pub(super) fn open_list_more_sheet(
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

pub(super) fn open_detail_more_sheet(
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
