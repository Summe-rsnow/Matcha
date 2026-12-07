//! Local Downloads management screen: active progress, completed offline library,
//! retry/cancel controls, open-in-folder, direct offline reading, and deletion.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::db::models::DownloadStatus;
use crate::store::{self, DownloadFilter};
use crate::ui::{
    action_sm, card, content_type_badge_with_text, empty_state, filter_chip, progress_bar,
    remote_cover_image, status_badge, t, ButtonKind, ValueTone,
};

pub fn downloads_screen() -> impl IntoElement {
    let scroll_ref = element_ref();
    let restored = stored(false);

    view()
        .flex_1()
        .h_full()
        .p_5()
        .gap_3()
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(
                            text(move || t("DownloadsTitle"))
                                .role(AccessibilityRole::Header)
                                .text_lg()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(when(
                            || store::active_download_count() > 0,
                            || {
                                status_badge(
                                    || {
                                        SharedString::from(format!(
                                            "{} {}",
                                            store::active_download_count(),
                                            t("DownloadStatusDownloading")
                                        ))
                                    },
                                    ValueTone::Info,
                                )
                            },
                        )),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(action_sm(
                            ButtonKind::Secondary,
                            move || SharedString::from(t("DownloadOpenFolder")),
                            store::open_download_root,
                        ))
                        .child(action_sm(
                            ButtonKind::Ghost,
                            move || SharedString::from(t("DownloadClearRecords")),
                            store::clear_finished_downloads,
                        )),
                ),
        )
        .child(
            view()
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
        .child(
            scroll()
                .element_ref(&scroll_ref)
                .flex_1()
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
            let list: Vec<_> = store::downloads()
                .into_iter()
                .filter(|item| match f {
                    DownloadFilter::All => true,
                    DownloadFilter::Active => matches!(
                        item.status,
                        DownloadStatus::Queued | DownloadStatus::Downloading
                    ),
                    DownloadFilter::Completed => item.status == DownloadStatus::Completed,
                    DownloadFilter::Failed => matches!(
                        item.status,
                        DownloadStatus::Failed | DownloadStatus::Cancelled
                    ),
                })
                .collect();

            if list.is_empty() {
                return view()
                    .py_12()
                    .child(empty_state(
                        move || SharedString::from(t("DownloadsEmpty")),
                        move || SharedString::from(t("DownloadsEmptyDesc")),
                    ))
                    .into_element();
            }

            let mut col = view().w_full().gap_2p5().pb_6();
            for task in list {
                let id_cancel = task.id.clone();
                let id_retry = task.id.clone();
                let id_open_dir = task.id.clone();
                let id_del = task.id.clone();
                let task_for_read = task.clone();
                let status = task.status;
                let ct = task.content_type;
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
                            .items_center()
                            .gap_2()
                            .child(
                                text(task.work_title.clone())
                                    .number_of_lines(1)
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(move || theme().foreground),
                            )
                            .child(content_type_badge_with_text(ct))
                            .child(status_badge(
                                move || SharedString::from(t(status_key)),
                                status_tone,
                            )),
                    )
                    .child(
                        text(if total > 0 {
                            format!("{} · {progress}/{total}", task.chapter_name)
                        } else {
                            task.chapter_name.clone()
                        })
                        .number_of_lines(1)
                        .text_xs()
                        .text_color(move || theme().muted_foreground),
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

                let mut actions = view().flex_row().items_center().gap_1p5().flex_shrink_0();
                match status {
                    DownloadStatus::Queued | DownloadStatus::Downloading => {
                        actions = actions.child(action_sm(
                            ButtonKind::Secondary,
                            move || SharedString::from(t("DownloadCancel")),
                            move || store::cancel_download(id_cancel.clone()),
                        ));
                    }
                    DownloadStatus::Completed => {
                        actions = actions
                            .child(action_sm(
                                ButtonKind::Primary,
                                move || SharedString::from(t("DownloadReadOffline")),
                                move || store::open_downloaded_task(task_for_read.clone()),
                            ))
                            .child(action_sm(
                                ButtonKind::Secondary,
                                move || SharedString::from(t("DownloadOpenFolder")),
                                move || store::open_download_task_dir(id_open_dir.clone()),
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
                                move || SharedString::from(t("BookshelfRemove")),
                                move || store::delete_download(id_del.clone(), false),
                            ));
                    }
                }

                col = col.child(
                    card()
                        .p_3()
                        .flex_row()
                        .items_center()
                        .gap_3()
                        .child(
                            view()
                                .w(px(44.0))
                                .h(px(60.0))
                                .flex_shrink_0()
                                .rounded_md()
                                .overflow_hidden()
                                .border_1()
                                .border_color(move || theme().border)
                                .child(remote_cover_image(task.work_cover, ResizeMode::Cover)),
                        )
                        .child(info)
                        .child(actions),
                );
            }

            col.into_element()
        })))
}
