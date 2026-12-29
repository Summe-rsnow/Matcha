//! Local Downloads management screen:
//! - Minimal top bar with storage size badge, active count badge, and single `⋯` overflow menu.
//! - Top-level view groups chapter tasks by work `(content_type, path_word)` with quiet completed
//!   rows, concise abnormal indicators + quick retry, and active progress bars.
//! - Bottom-anchored floating batch manage bar with safe-area clearance and confirm dialogs.
//! - Work download detail drills into chapter rows with clean overflow menus and offline reading.

use std::collections::HashSet;

use bento::format::format_bytes;
use bento::shell::horizontal_fading_scroll;
use nsh_core::prelude::*;

use crate::db::models::DownloadStatus;
use crate::store::{self, DownloadFilter};
use crate::ui::{
    ButtonKind, TextRole, ValueTone, action_sm, action_sm_disabled, filter_chip, focus_ring, icons,
    metrics, page_horizontal_padding, responsive_action_sm_disabled, status_badge, styled_menu,
    styled_menu_item, styled_menu_separator, t, text_color_role,
};

mod batch_bar;
mod controls;
mod detail;
mod grouping;
mod list;

use batch_bar::floating_batch_manage_bar;
use controls::{
    confirm_clear_records, confirm_delete_tasks, confirm_remove_task, more_trigger_visual,
    open_detail_more_sheet, open_list_more_sheet, select_check_badge, touch_icon_button,
};
use detail::render_work_download_detail;
use grouping::compute_offline_download_bytes;
use list::render_grouped_work_list;

pub fn downloads_screen() -> impl IntoElement {
    let m = metrics();
    let is_mobile = m.is_mobile;
    let pad = m.page_padding;
    let scroll_ref = element_ref();
    let restored = stored(false);
    let selected_keys: Signal<HashSet<String>> = signal(HashSet::new());

    // Self-heal idle queued downloads whenever the user visits the Downloads screen.
    store::ensure_download_scheduler_running();

    effect(move || {
        if !store::downloads_manage_mode() {
            selected_keys.set(HashSet::new());
        }
    });

    let header_key = computed(move || {
        (
            store::downloads_selected_work(),
            store::downloads_manage_mode(),
        )
    });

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
                            store::set_downloads_selected_work(None);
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
                            store::set_downloads_selected_work(None);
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
            move || store::downloads_selected_work().is_some(),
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
                    if let Some((sel_ct, sel_pw)) = store::downloads_selected_work() {
                        render_work_download_detail(sel_ct, sel_pw, pad, is_mobile, selected_keys)
                            .into_element()
                    } else {
                        render_grouped_work_list(pad, is_mobile, selected_keys).into_element()
                    }
                })),
        )
        .child(floating_batch_manage_bar(is_mobile, selected_keys))
}
