//! Settings & Network Toolbox screen (API/Web host presets, CDN region, HTTP/SOCKS5 proxy,
//! One-Click Node Speed Test, Global T2S, Language, Theme, and About).

use bento::shell::ThemeMode;
use nsh_base::theme;
use nsh_core::prelude::*;

use crate::db::models::ProxyMode;
use crate::i18n::Locale;
use crate::source::{PRESET_API_HOSTS, PRESET_WEB_HOSTS};
use crate::store;
use crate::ui::{
    action, action_busy, card, filter_chip, section_header, segmented_text_group,
    segmented_text_item, status_badge, t, text_field, toggle_switch, ButtonKind, ValueTone,
};

pub fn settings_screen() -> impl IntoElement {
    let init = untracked(store::settings);
    let api_host = signal(init.api_host);
    let web_host = signal(init.web_host);
    let cdn_region = signal(init.cdn_region);
    let proxy_mode = signal(init.proxy_mode);
    let proxy_host = signal(init.proxy_host);
    let proxy_port = signal(init.proxy_port.to_string());
    let download_dir = signal(init.download_dir);

    scroll().flex_1().h_full().child(
        view()
            .w_full()
            .max_w(px(860.0))
            .p_5()
            .gap_5()
            .pb_10()
            .child(
                text(move || t("SettingsTitle"))
                    .role(AccessibilityRole::Header)
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || theme().foreground),
            )
            // Network Toolbox card
            .child(
                card()
                    .p_4()
                    .gap_4()
                    .child(section_header(move || SharedString::from(t("SettingsToolbox"))))
                    .child(
                        text(move || t("SettingsToolboxDesc"))
                            .text_xs()
                            .text_color(move || theme().muted_foreground),
                    )
                    // API Host
                    .child(
                        view()
                            .gap_1p5()
                            .child(
                                text(move || t("SettingsApiHost"))
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(move || theme().foreground),
                            )
                            .child(text_field(
                                move || api_host.get(),
                                "api.copy202601.com",
                                move |v: &str| api_host.set(v.to_owned()),
                            ))
                            .child({
                                let mut row = view().flex_row().flex_wrap().gap_1();
                                for &h in PRESET_API_HOSTS {
                                    row = row.child(filter_chip(
                                        move || api_host.get() == h,
                                        h,
                                        move || api_host.set(h.to_owned()),
                                    ));
                                }
                                row
                            }),
                    )
                    // Web Host
                    .child(
                        view()
                            .gap_1p5()
                            .child(
                                text(move || t("SettingsWebHost"))
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(move || theme().foreground),
                            )
                            .child(text_field(
                                move || web_host.get(),
                                "copy4000.com",
                                move |v: &str| web_host.set(v.to_owned()),
                            ))
                            .child({
                                let mut row = view().flex_row().flex_wrap().gap_1();
                                for &h in PRESET_WEB_HOSTS {
                                    row = row.child(filter_chip(
                                        move || web_host.get() == h,
                                        h,
                                        move || web_host.set(h.to_owned()),
                                    ));
                                }
                                row
                            }),
                    )
                    // CDN Region
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                text(move || t("SettingsCdnRegion"))
                                    .text_sm()
                                    .text_color(move || theme().foreground),
                            )
                            .child(
                                segmented_text_group()
                                    .child(segmented_text_item(
                                        move || cdn_region.get() == 0,
                                        move || SharedString::from(t("SettingsCdnMainland")),
                                        move || cdn_region.set(0),
                                    ))
                                    .child(segmented_text_item(
                                        move || cdn_region.get() == 1,
                                        move || SharedString::from(t("SettingsCdnOverseas")),
                                        move || cdn_region.set(1),
                                    )),
                            ),
                    )
                    // Proxy
                    .child(
                        view()
                            .gap_2()
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        text(move || t("SettingsProxy"))
                                            .text_sm()
                                            .text_color(move || theme().foreground),
                                    )
                                    .child(
                                        segmented_text_group()
                                            .child(segmented_text_item(
                                                move || proxy_mode.get() == ProxyMode::None,
                                                move || SharedString::from(t("SettingsProxyNone")),
                                                move || proxy_mode.set(ProxyMode::None),
                                            ))
                                            .child(segmented_text_item(
                                                move || proxy_mode.get() == ProxyMode::Http,
                                                move || SharedString::from(t("SettingsProxyHttp")),
                                                move || proxy_mode.set(ProxyMode::Http),
                                            ))
                                            .child(segmented_text_item(
                                                move || proxy_mode.get() == ProxyMode::Socks5,
                                                move || SharedString::from(t("SettingsProxySocks5")),
                                                move || proxy_mode.set(ProxyMode::Socks5),
                                            )),
                                    ),
                            )
                            .child(when(
                                move || proxy_mode.get() != ProxyMode::None,
                                move || {
                                    view()
                                        .flex_row()
                                        .gap_2()
                                        .child(view().flex_1().child(text_field(
                                            move || proxy_host.get(),
                                            "127.0.0.1",
                                            move |v: &str| proxy_host.set(v.to_owned()),
                                        )))
                                        .child(view().w(px(110.0)).child(text_field(
                                            move || proxy_port.get(),
                                            "7890",
                                            move |v: &str| proxy_port.set(v.to_owned()),
                                        )))
                                },
                            )),
                    )
                    // Action row: Save + Speed test
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(action(
                                ButtonKind::Primary,
                                move || SharedString::from(t("SettingsApplyNet")),
                                move || {
                                    let port = proxy_port.get_untracked().trim().parse::<u16>().unwrap_or(7890);
                                    store::save_network_settings(
                                        api_host.get_untracked(),
                                        web_host.get_untracked(),
                                        cdn_region.get_untracked(),
                                        proxy_mode.get_untracked(),
                                        proxy_host.get_untracked(),
                                        port,
                                    );
                                },
                            ))
                            .child(action_busy(
                                ButtonKind::Secondary,
                                move || {
                                    SharedString::from(if store::speed_test_running() {
                                        t("SettingsTesting")
                                    } else {
                                        t("SettingsSpeedTest")
                                    })
                                },
                                store::speed_test_running,
                                store::run_speed_test,
                            )),
                    )
                    // Node speed results
                    .child(dynamic(|| {
                        let list = store::speed_test_results();
                        if list.is_empty() {
                            return view().into_element();
                        }
                        let mut col = view().gap_1p5().pt_2();
                        for r in list {
                            let (badge_txt, tone) = match r.latency_ms {
                                Some(ms) if ms < 600 => (format!("{ms} ms"), ValueTone::Ok),
                                Some(ms) => (format!("{ms} ms"), ValueTone::Warn),
                                None => (
                                    r.error.clone().unwrap_or_else(|| "Timeout".into()),
                                    ValueTone::Bad,
                                ),
                            };
                            col = col.child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .justify_between()
                                    .px_2p5()
                                    .py_1p5()
                                    .rounded(px(6.0))
                                    .bg(move || theme().muted)
                                    .child(
                                        view()
                                            .flex_row()
                                            .items_center()
                                            .gap_2()
                                            .child(status_badge(r.channel, ValueTone::Neutral))
                                            .child(
                                                text(r.host)
                                                    .text_xs()
                                                    .text_color(move || theme().foreground),
                                            ),
                                    )
                                    .child(status_badge(badge_txt, tone)),
                            );
                        }
                        col.into_element()
                    })),
            )
            // Download Storage card
            .child(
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
                    ),
            )
            // Global T2S + Appearance
            .child(
                card()
                    .p_4()
                    .gap_4()
                    .child(section_header(move || SharedString::from(t("SettingsAppearance"))))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(
                                view()
                                    .gap_0p5()
                                    .child(text(move || t("SettingsT2s")).text_sm().text_color(move || theme().foreground))
                                    .child(text(move || t("SettingsT2sDesc")).text_xs().text_color(move || theme().muted_foreground)),
                            )
                            .child(toggle_switch(
                                || store::settings().convert_t2s,
                                "Traditional to Simplified",
                                None,
                                store::set_convert_t2s,
                            )),
                    )
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(text(move || t("SettingsLang")).text_sm().text_color(move || theme().foreground))
                            .child(
                                segmented_text_group()
                                    .child(segmented_text_item(
                                        || store::locale() == Locale::ZhCn,
                                        "简体中文",
                                        || store::set_locale(Locale::ZhCn),
                                    ))
                                    .child(segmented_text_item(
                                        || store::locale() == Locale::EnUs,
                                        "English",
                                        || store::set_locale(Locale::EnUs),
                                    )),
                            ),
                    )
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(text(move || t("SettingsTheme")).text_sm().text_color(move || theme().foreground))
                            .child(
                                segmented_text_group()
                                    .child(segmented_text_item(
                                        || store::theme_mode() == ThemeMode::System,
                                        move || SharedString::from(t("SettingsThemeSystem")),
                                        || store::set_theme_mode(ThemeMode::System),
                                    ))
                                    .child(segmented_text_item(
                                        || store::theme_mode() == ThemeMode::Light,
                                        move || SharedString::from(t("SettingsThemeLight")),
                                        || store::set_theme_mode(ThemeMode::Light),
                                    ))
                                    .child(segmented_text_item(
                                        || store::theme_mode() == ThemeMode::Dark,
                                        move || SharedString::from(t("SettingsThemeDark")),
                                        || store::set_theme_mode(ThemeMode::Dark),
                                    )),
                            ),
                    ),
            ),
    )
}
