//! Virtualized top-level grouped work list for the Downloads screen (zero per-row local signals).

use std::collections::HashSet;

use bento::format::format_bytes;
use nsh_base::theme;
use nsh_core::prelude::*;

use crate::db::models::{ContentType, DownloadStatus};
use crate::store::{self, DownloadFilter};
use crate::ui::{
    ActionSheetItem, ActionSheetTone, BorderRole, ButtonKind, ControlRole, MotionToken, RadiusTier,
    SurfaceRole, TextRole, ValueTone, border_color, bottom_scroll_clearance,
    card_long_press_region, content_type_badge_icon_only_reactive, control_color,
    effective_duration_for, empty_state, icons, page_horizontal_padding, progress_bar, radius_tier,
    remote_cover_image_reactive, responsive_action_sm, status_badge, styled_context_menu,
    styled_menu_item, styled_menu_separator, surface_color, t, text_color_role, tf,
};

use super::confirm_delete_tasks;
use super::grouping::{WorkDownloadGroup, group_downloads};
use super::select_check_badge;

fn group_active_label(g: &WorkDownloadGroup, paused: bool) -> String {
    let loc = store::locale();
    let completed_s = g.completed.to_string();
    let total_s = g.tasks.len().to_string();
    if paused {
        crate::i18n::tf(
            loc,
            "DownloadGroupPaused",
            &[("completed", &completed_s), ("total", &total_s)],
        )
    } else {
        crate::i18n::tf(
            loc,
            "DownloadGroupDownloading",
            &[("completed", &completed_s), ("total", &total_s)],
        )
    }
}

fn group_meta_line(g: &WorkDownloadGroup) -> String {
    let loc = store::locale();
    let total_s = g.tasks.len().to_string();
    if g.total_bytes > 0 {
        let size_s = format_bytes(g.total_bytes);
        crate::i18n::tf(
            loc,
            "DownloadGroupMetaWithBytes",
            &[("total", &total_s), ("size", &size_s)],
        )
    } else {
        crate::i18n::tf(loc, "DownloadGroupMetaTap", &[("total", &total_s)])
    }
}

fn open_group_action_sheet(g: WorkDownloadGroup, selected_keys: Signal<HashSet<String>>) {
    let completed_ids: Vec<String> = g
        .tasks
        .iter()
        .filter(|t| t.status == DownloadStatus::Completed)
        .map(|t| t.id.clone())
        .collect();
    let failed_ids: Vec<String> = g
        .tasks
        .iter()
        .filter(|t| matches!(t.status, DownloadStatus::Failed | DownloadStatus::Cancelled))
        .map(|t| t.id.clone())
        .collect();
    let all_ids: Vec<String> = g.tasks.iter().map(|t| t.id.clone()).collect();
    let ct = g.content_type;
    let pw = g.path_word.clone();
    let title = g.work_title.clone();
    let sub = Some(SharedString::from(group_meta_line(&g)));

    store::open_action_sheet(title.clone(), sub, move || {
        let pw_view = pw.clone();
        let pw_detail = pw.clone();
        let comp = completed_ids.clone();
        let fail = failed_ids.clone();
        let del_ids = all_ids.clone();
        let del_title = title.clone();
        let mut items = vec![
            ActionSheetItem::new(t("DownloadViewChapters"), move || {
                store::set_download_filter(DownloadFilter::All);
                selected_keys.set(HashSet::new());
                store::set_downloads_selected_work(Some((ct, pw_view.clone())));
            })
            .with_icon(icons::LIST)
            .with_tone(ActionSheetTone::Primary),
        ];
        if !comp.is_empty() {
            items.push(
                ActionSheetItem::new(t("DownloadSaveAllLocal"), move || {
                    store::export_downloads_to_local(comp.clone());
                })
                .with_icon(icons::SAVE),
            );
        }
        if !fail.is_empty() {
            items.push(
                ActionSheetItem::new(t("DownloadRetryIssues"), move || {
                    store::retry_downloads_batch(fail.clone());
                })
                .with_icon(icons::REFRESH),
            );
        }
        items.push(
            ActionSheetItem::new(t("DownloadOpenWorkDetail"), move || {
                store::open_detail(ct, pw_detail.clone());
            })
            .with_icon(icons::BOOK_OPEN),
        );
        items.push(
            ActionSheetItem::new(t("DownloadDeleteFiles"), move || {
                let desc = tf("DownloadDeleteWorkConfirmDesc", &[("title", &del_title)]);
                confirm_delete_tasks(del_ids.clone(), desc, || {});
            })
            .with_icon(icons::TRASH)
            .with_tone(ActionSheetTone::Destructive),
        );
        items
    });
}

pub(super) fn render_grouped_work_list(
    pad: f32,
    is_mobile: bool,
    selected_keys: Signal<HashSet<String>>,
) -> impl IntoElement {
    let groups = computed(move || group_downloads(store::downloads()));

    when(
        move || groups.with(Vec::is_empty),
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
                    move || groups.with(Vec::len),
                    move |at| {
                        // Zero per-row local signals: derive everything from `groups` at `at.index()`.
                        let group =
                            computed(move || groups.with(|list| list.get(at.index()).cloned()));
                        let is_checked = move || {
                            store::downloads_manage_mode()
                                && group.with(|opt| {
                                    opt.as_ref().is_some_and(|g| {
                                        selected_keys.with(|set| set.contains(&g.key))
                                    })
                                })
                        };
                        let is_active =
                            move || group.with(|opt| opt.as_ref().is_some_and(|g| g.active > 0));
                        let is_abnormal = move || {
                            group.with(|opt| {
                                opt.as_ref().is_some_and(|g| g.active == 0 && g.failed > 0)
                            })
                        };
                        let has_completed = move || {
                            group.with(|opt| {
                                opt.as_ref().is_some_and(|g| {
                                    g.tasks
                                        .iter()
                                        .any(|t| t.status == DownloadStatus::Completed)
                                })
                            })
                        };
                        let has_failed =
                            move || group.with(|opt| opt.as_ref().is_some_and(|g| g.failed > 0));

                        let cover = view()
                            .w(px(56.0))
                            .h(px(76.0))
                            .flex_shrink_0()
                            .relative()
                            .rounded(move || radius_tier(RadiusTier::Md))
                            .overflow_hidden()
                            .border_1()
                            .border_color(move || border_color(BorderRole::Subtle))
                            .bg(move || surface_color(SurfaceRole::Inset))
                            .child(remote_cover_image_reactive(
                                move || {
                                    group.with(|opt| {
                                        opt.as_ref()
                                            .map(|g| g.work_cover.clone())
                                            .unwrap_or_default()
                                    })
                                },
                                ResizeMode::Cover,
                            ))
                            .child(view().absolute().bottom(px(4.0)).right(px(4.0)).child(
                                content_type_badge_icon_only_reactive(move || {
                                    group.with(|opt| {
                                        opt.as_ref().map_or(ContentType::Manga, |g| g.content_type)
                                    })
                                }),
                            ));

                        // Title & meta strictly full-width single-line truncated (never in flex_wrap).
                        let info = view()
                            .flex_1()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .gap_1()
                            .child(
                                text(move || {
                                    group.with(|opt| {
                                        opt.as_ref()
                                            .map(|g| g.work_title.clone())
                                            .unwrap_or_default()
                                    })
                                })
                                .w_full()
                                .min_w(px(0.0))
                                .number_of_lines(1)
                                .truncate()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || text_color_role(TextRole::Primary)),
                            )
                            .child(
                                text(move || {
                                    group.with(|opt| {
                                        opt.as_ref().map(group_meta_line).unwrap_or_default()
                                    })
                                })
                                .w_full()
                                .min_w(px(0.0))
                                .number_of_lines(1)
                                .truncate()
                                .text_xs()
                                .tabular_nums()
                                .text_color(move || text_color_role(TextRole::Secondary)),
                            )
                            .child(when(is_active, move || {
                                view()
                                    .w_full()
                                    .gap_1()
                                    .child(status_badge(
                                        move || {
                                            let paused = store::downloads_paused();
                                            SharedString::from(group.with(|opt| {
                                                opt.as_ref()
                                                    .map(|g| group_active_label(g, paused))
                                                    .unwrap_or_default()
                                            }))
                                        },
                                        move || {
                                            if store::downloads_paused() {
                                                ValueTone::Warn
                                            } else {
                                                ValueTone::Info
                                            }
                                        },
                                    ))
                                    .child(progress_bar(
                                        move || {
                                            group.with(|opt| {
                                                opt.as_ref().map_or(0.0, |g| g.overall_pct)
                                            })
                                        },
                                        None,
                                    ))
                            }))
                            .child(when(is_abnormal, move || {
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap_1p5()
                                    .child(status_badge(
                                        move || {
                                            let n = group
                                                .with(|opt| opt.as_ref().map_or(0, |g| g.failed));
                                            let n_s = n.to_string();
                                            SharedString::from(tf(
                                                "DownloadIssuesCount",
                                                &[("count", &n_s)],
                                            ))
                                        },
                                        ValueTone::Warn,
                                    ))
                            }));

                        let press_area = card_long_press_region(
                            move || {
                                group.with(|opt| {
                                    opt.as_ref()
                                        .map(|g| g.work_title.clone())
                                        .unwrap_or_default()
                                })
                            },
                            move || {
                                if let Some(g) = group.get_untracked() {
                                    if store::downloads_manage_mode() {
                                        selected_keys.update(|set| {
                                            if !set.remove(&g.key) {
                                                set.insert(g.key);
                                            }
                                        });
                                    } else {
                                        store::set_download_filter(DownloadFilter::All);
                                        selected_keys.set(HashSet::new());
                                        store::set_downloads_selected_work(Some((
                                            g.content_type,
                                            g.path_word,
                                        )));
                                    }
                                }
                            },
                            move || {
                                if !store::downloads_manage_mode()
                                    && let Some(g) = group.get_untracked()
                                {
                                    open_group_action_sheet(g, selected_keys);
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
                        .child(cover)
                        .child(info);

                        let row_body = view()
                            .w_full()
                            .p_3()
                            .flex_row()
                            .items_center()
                            .gap_2p5()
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
                            .child(when(
                                move || !store::downloads_manage_mode() && is_abnormal(),
                                move || {
                                    view().flex_shrink_0().child(responsive_action_sm(
                                        ButtonKind::Secondary,
                                        move || SharedString::from(t("Retry")),
                                        move || {
                                            if let Some(g) = group.get_untracked() {
                                                let ids: Vec<String> = g
                                                    .tasks
                                                    .into_iter()
                                                    .filter(|t| {
                                                        matches!(
                                                            t.status,
                                                            DownloadStatus::Failed
                                                                | DownloadStatus::Cancelled
                                                        )
                                                    })
                                                    .map(|t| t.id)
                                                    .collect();
                                                store::retry_downloads_batch(ids);
                                            }
                                        },
                                    ))
                                },
                            ))
                            .child(when(
                                move || !store::downloads_manage_mode(),
                                || {
                                    view().flex_shrink_0().child(icons::svg_icon(
                                        icons::CHEVRON_RIGHT,
                                        16.0,
                                        move || text_color_role(TextRole::Secondary),
                                    ))
                                },
                            ));

                        if is_mobile {
                            row_body.into_element()
                        } else {
                            styled_context_menu()
                                .trigger(row_body)
                                .child(styled_menu_item(
                                    move || SharedString::from(t("DownloadViewChapters")),
                                    move || {
                                        if let Some(g) = group.get_untracked() {
                                            store::set_download_filter(DownloadFilter::All);
                                            selected_keys.set(HashSet::new());
                                            store::set_downloads_selected_work(Some((
                                                g.content_type,
                                                g.path_word,
                                            )));
                                        }
                                    },
                                ))
                                .child(when(has_completed, move || {
                                    styled_menu_item(
                                        move || SharedString::from(t("DownloadSaveAllLocal")),
                                        move || {
                                            if let Some(g) = group.get_untracked() {
                                                let ids: Vec<String> = g
                                                    .tasks
                                                    .into_iter()
                                                    .filter(|t| {
                                                        t.status == DownloadStatus::Completed
                                                    })
                                                    .map(|t| t.id)
                                                    .collect();
                                                store::export_downloads_to_local(ids);
                                            }
                                        },
                                    )
                                }))
                                .child(when(has_failed, move || {
                                    styled_menu_item(
                                        move || SharedString::from(t("DownloadRetryIssues")),
                                        move || {
                                            if let Some(g) = group.get_untracked() {
                                                let ids: Vec<String> = g
                                                    .tasks
                                                    .into_iter()
                                                    .filter(|t| {
                                                        matches!(
                                                            t.status,
                                                            DownloadStatus::Failed
                                                                | DownloadStatus::Cancelled
                                                        )
                                                    })
                                                    .map(|t| t.id)
                                                    .collect();
                                                store::retry_downloads_batch(ids);
                                            }
                                        },
                                    )
                                }))
                                .child(styled_menu_item(
                                    move || SharedString::from(t("DownloadOpenWorkDetail")),
                                    move || {
                                        if let Some(g) = group.get_untracked() {
                                            store::open_detail(g.content_type, g.path_word);
                                        }
                                    },
                                ))
                                .child(styled_menu_separator())
                                .child(styled_menu_item(
                                    move || SharedString::from(t("DownloadDeleteFiles")),
                                    move || {
                                        if let Some(g) = group.get_untracked() {
                                            let ids: Vec<String> =
                                                g.tasks.into_iter().map(|t| t.id).collect();
                                            let desc = tf(
                                                "DownloadDeleteWorkConfirmDesc",
                                                &[("title", &g.work_title)],
                                            );
                                            confirm_delete_tasks(ids, desc, || {});
                                        }
                                    },
                                ))
                                .into_element()
                        }
                    },
                )
                .key("downloads-group-list")
                .keys(move || {
                    groups.with(|list| list.iter().map(|g| g.key.clone()).collect::<Vec<String>>())
                })
                .row_gap(px(10.0))
                .estimated_item_size(px(104.0))
                .viewport(ListViewport::Parent),
            )
    })
}
