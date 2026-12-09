//! Settings — Storage, Downloads & 3-tier Disk Cache subsection.

use bento::format::format_bytes;
use nsh_base::theme;
use nsh_core::prelude::*;

use crate::cache::policy::{
    API_LIMIT_MAX, API_LIMIT_MIN, API_LIMIT_STEP, CONTENT_MB_MAX, CONTENT_MB_MIN, CONTENT_MB_STEP,
    COVER_MB_MAX, COVER_MB_MIN, COVER_MB_STEP,
};
use crate::i18n::Locale;
use crate::store;
use crate::ui::{
    action, action_busy, action_sm, card, divider, section_header, slider, t, text_field,
    toggle_switch, ButtonKind,
};

fn format_mb_limit(mb: u64) -> String {
    if mb == 0 {
        t("SettingsCacheOff").to_owned()
    } else if mb >= 1024 && mb % 1024 == 0 {
        format!("{} GB", mb / 1024)
    } else {
        format!("{mb} MB")
    }
}

fn cache_tier_row(
    label_key: &'static str,
    subtitle: impl Fn() -> SharedString + 'static,
    value_signal: Signal<f64>,
    min: u64,
    max: u64,
    step: u64,
    value_display: impl Fn(u64) -> String + 'static,
    on_commit: impl Fn() + 'static,
    on_clear: impl Fn() + 'static,
) -> impl IntoElement {
    let is_mobile = bento::shell::is_mobile_platform();
    if is_mobile {
        view()
            .w_full()
            .gap_1p5()
            .py_1()
            .child(
                view()
                    .w_full()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        view()
                            .flex_1()
                            .min_w(px(0.0))
                            .gap_0p5()
                            .child(
                                text(move || t(label_key))
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(move || theme().foreground),
                            )
                            .child(
                                text(subtitle)
                                    .text_xs()
                                    .text_color(move || theme().muted_foreground),
                            ),
                    )
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .flex_shrink_0()
                            .child(
                                text(move || value_display(value_signal.get().round() as u64))
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(move || theme().foreground),
                            )
                            .child(action_sm(
                                ButtonKind::Destructive,
                                move || SharedString::from(t("SettingsCacheClear")),
                                on_clear,
                            )),
                    ),
            )
            .child(view().w_full().child(slider(
                move || value_signal.get(),
                min as f64,
                max as f64,
                step as f64,
                move || SharedString::from(t(label_key)),
                move |v| value_signal.set(v),
                move |v| {
                    value_signal.set(v);
                    on_commit();
                },
            )))
            .into_element()
    } else {
        view()
            .flex_row()
            .items_center()
            .justify_between()
            .gap_4()
            .py_1()
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .gap_0p5()
                    .child(
                        text(move || t(label_key))
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(move || theme().foreground),
                    )
                    .child(
                        text(subtitle)
                            .text_xs()
                            .text_color(move || theme().muted_foreground),
                    ),
            )
            .child(
                view()
                    .flex_row()
                    .items_center()
                    .gap_2p5()
                    .flex_shrink_0()
                    .child(view().w(px(150.0)).child(slider(
                        move || value_signal.get(),
                        min as f64,
                        max as f64,
                        step as f64,
                        move || SharedString::from(t(label_key)),
                        move |v| value_signal.set(v),
                        move |v| {
                            value_signal.set(v);
                            on_commit();
                        },
                    )))
                    .child(
                        view().w(px(64.0)).items_end().child(
                            text(move || value_display(value_signal.get().round() as u64))
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || theme().foreground),
                        ),
                    )
                    .child(action_sm(
                        ButtonKind::Destructive,
                        move || SharedString::from(t("SettingsCacheClear")),
                        on_clear,
                    )),
            )
            .into_element()
    }
}

pub(super) fn storage_section(
    download_dir: Signal<String>,
    api_limit_sig: Signal<f64>,
    cover_mb_sig: Signal<f64>,
    content_mb_sig: Signal<f64>,
) -> impl IntoElement {
    let commit_limits = move || {
        store::set_cache_limits(
            api_limit_sig.get_untracked().round() as u64,
            cover_mb_sig.get_untracked().round() as u64,
            content_mb_sig.get_untracked().round() as u64,
        );
    };
    view()
        .w_full()
        .gap_4()
            .child(
                card()
                    .p_4()
                    .gap_3p5()
                    .child(section_header(move || SharedString::from(t("DownloadsTitle"))))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                view()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .gap_0p5()
                                    .child(
                                        text(move || t("SettingsDownloadNotify"))
                                            .text_sm()
                                            .text_color(move || theme().foreground),
                                    )
                                    .child(
                                        text(move || t("SettingsDownloadNotifyDesc"))
                                            .text_xs()
                                            .text_color(move || theme().muted_foreground),
                                    ),
                            )
                            .child(view().flex_shrink_0().child(toggle_switch(
                                || store::settings().download_notifications,
                                "Download notifications",
                                None,
                                store::set_download_notifications,
                            ))),
                    )
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                text(move || t("SettingsChapterConcurrency"))
                                    .text_sm()
                                    .text_color(move || theme().foreground),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap_1p5()
                                    .child(action_sm(
                                        ButtonKind::Secondary,
                                        || SharedString::from("-"),
                                        || {
                                            let cur = store::settings().download_chapter_concurrency;
                                            store::set_download_chapter_concurrency(
                                                cur.saturating_sub(1).max(1),
                                            );
                                        },
                                    ))
                                    .child(
                                        text(move || {
                                            format!("{}", store::settings().download_chapter_concurrency)
                                        })
                                        .w(px(28.0))
                                        .text_center()
                                        .text_sm()
                                        .tabular_nums()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(move || theme().foreground),
                                    )
                                    .child(action_sm(
                                        ButtonKind::Secondary,
                                        || SharedString::from("+"),
                                        || {
                                            let cur = store::settings().download_chapter_concurrency;
                                            store::set_download_chapter_concurrency((cur + 1).min(6));
                                        },
                                    )),
                            ),
                    )
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(
                                text(move || t("SettingsImageConcurrency"))
                                    .text_sm()
                                    .text_color(move || theme().foreground),
                            )
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap_1p5()
                                    .child(action_sm(
                                        ButtonKind::Secondary,
                                        || SharedString::from("-"),
                                        || {
                                            let cur = store::settings().download_image_concurrency;
                                            store::set_download_image_concurrency(
                                                cur.saturating_sub(1).max(1),
                                            );
                                        },
                                    ))
                                    .child(
                                        text(move || {
                                            format!("{}", store::settings().download_image_concurrency)
                                        })
                                        .w(px(28.0))
                                        .text_center()
                                        .text_sm()
                                        .tabular_nums()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(move || theme().foreground),
                                    )
                                    .child(action_sm(
                                        ButtonKind::Secondary,
                                        || SharedString::from("+"),
                                        || {
                                            let cur = store::settings().download_image_concurrency;
                                            store::set_download_image_concurrency((cur + 1).min(6));
                                        },
                                    )),
                            ),
                    ),
            )
            // Download Storage card (desktop only; Android uses app-private storage)
            .child(when(
                || !bento::shell::is_mobile_platform(),
                move || {
                    card()
                        .p_4()
                        .gap_3()
                        .child(section_header(move || SharedString::from(t("SettingsDownload"))))
                        .child(
                            text(move || {
                                format!("{}: {}", t("SettingsDownloadEffective"), store::download_dir_display())
                            })
                            .text_xs()
                            .text_color(move || theme().muted_foreground),
                        )
                        .child(text_field(
                            move || download_dir.get(),
                            move || store::download_dir_display(),
                            move |v: &str| download_dir.set(v.to_owned()),
                        ))
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(action(
                                    ButtonKind::Primary,
                                    move || SharedString::from(t("SettingsDownloadSave")),
                                    move || store::set_download_dir(download_dir.get_untracked()),
                                ))
                                .child(action(
                                    ButtonKind::Secondary,
                                    move || SharedString::from(t("DownloadOpenFolder")),
                                    store::open_download_root,
                                ))
                                .child(action(
                                    ButtonKind::Ghost,
                                    move || SharedString::from(t("SettingsDownloadReset")),
                                    move || {
                                        download_dir.set(String::new());
                                        store::set_download_dir(String::new());
                                    },
                                )),
                        )
                },
            ))
            // Cache Management card
            .child(
                card()
                    .p_4()
                    .gap_3()
                    .child(section_header(move || SharedString::from(t("SettingsCache"))))
                    .child(
                        text(move || t("SettingsCacheDesc"))
                            .text_xs()
                            .text_color(move || theme().muted_foreground),
                    )
                    .child(cache_tier_row(
                        "SettingsCacheApi",
                        move || {
                            let st = store::cache_stats();
                            let sz = format_bytes(st.api_bytes);
                            if store::locale() == Locale::ZhCn {
                                SharedString::from(format!(
                                    "{} / {} 条（{}）",
                                    st.api_count,
                                    api_limit_sig.get().round() as u64,
                                    sz
                                ))
                            } else {
                                SharedString::from(format!(
                                    "{} / {} items ({})",
                                    st.api_count,
                                    api_limit_sig.get().round() as u64,
                                    sz
                                ))
                            }
                        },
                        api_limit_sig,
                        API_LIMIT_MIN,
                        API_LIMIT_MAX,
                        API_LIMIT_STEP,
                        |v| {
                            if v == 0 {
                                t("SettingsCacheOff").to_owned()
                            } else if store::locale() == Locale::ZhCn {
                                format!("{v} 条")
                            } else {
                                format!("{v}")
                            }
                        },
                        commit_limits,
                        store::clear_api_cache,
                    ))
                    .child(cache_tier_row(
                        "SettingsCacheCover",
                        move || {
                            let st = store::cache_stats();
                            let sz = format_bytes(st.cover_bytes);
                            let lim = format_mb_limit(cover_mb_sig.get().round() as u64);
                            if store::locale() == Locale::ZhCn {
                                SharedString::from(format!("{sz} / {lim}（{} 张）", st.cover_count))
                            } else {
                                SharedString::from(format!(
                                    "{sz} / {lim} ({} images)",
                                    st.cover_count
                                ))
                            }
                        },
                        cover_mb_sig,
                        COVER_MB_MIN,
                        COVER_MB_MAX,
                        COVER_MB_STEP,
                        format_mb_limit,
                        commit_limits,
                        store::clear_cover_cache,
                    ))
                    .child(cache_tier_row(
                        "SettingsCacheContent",
                        move || {
                            let st = store::cache_stats();
                            let sz = format_bytes(st.content_bytes);
                            let lim = format_mb_limit(content_mb_sig.get().round() as u64);
                            if store::locale() == Locale::ZhCn {
                                SharedString::from(format!(
                                    "{sz} / {lim}（{} 项）",
                                    st.content_count
                                ))
                            } else {
                                SharedString::from(format!(
                                    "{sz} / {lim} ({} items)",
                                    st.content_count
                                ))
                            }
                        },
                        content_mb_sig,
                        CONTENT_MB_MIN,
                        CONTENT_MB_MAX,
                        CONTENT_MB_STEP,
                        format_mb_limit,
                        commit_limits,
                        store::clear_content_cache,
                    ))
                    .child(divider())
                    .child(
                        text(move || {
                            let st = store::cache_stats();
                            let sz = format_bytes(st.pinned_cover_bytes);
                            if store::locale() == Locale::ZhCn {
                                format!(
                                    "书架封面已固定：{} 张（{}），检查追更时会自动刷新",
                                    st.pinned_cover_count, sz
                                )
                            } else {
                                format!(
                                    "Pinned bookshelf covers: {} ({}), refreshed automatically when checking updates",
                                    st.pinned_cover_count, sz
                                )
                            }
                        })
                        .text_xs()
                        .text_color(move || theme().muted_foreground),
                    )
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(action(
                                ButtonKind::Destructive,
                                move || SharedString::from(t("SettingsCacheClearAll")),
                                store::clear_all_caches,
                            ))
                            .child(action_busy(
                                ButtonKind::Secondary,
                                move || {
                                    SharedString::from(if store::cache_refresh_busy() {
                                        t("SettingsCacheRefreshing")
                                    } else {
                                        t("SettingsCacheRefresh")
                                    })
                                },
                                store::cache_refresh_busy,
                                store::refresh_cache_stats_manual,
                            ))
                            .child(when(
                                || !bento::shell::is_mobile_platform(),
                                || {
                                    action(
                                        ButtonKind::Ghost,
                                        move || SharedString::from(t("SettingsCacheOpenDir")),
                                        store::open_cache_root,
                                    )
                                },
                            )),
                    ),
            )
}
