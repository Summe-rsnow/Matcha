//! Segmented Settings screen (`Network` / `Storage & Cache` / `Appearance`)
//! replacing the previous monolithic 1,170-line scrolling form.

mod appearance;
mod keymap;
mod network;
mod storage;

use bento::shell::horizontal_fading_scroll;
use bento::ui::page_scroll_body_adaptive;
use bento::updater::about_panel_with_tagline;
use nsh_core::prelude::*;

use crate::store::{self, SettingsSection};
use crate::ui::{
    TextRole, metrics, page_horizontal_padding, segmented_text_group, segmented_text_item, t,
    text_color_role,
};

pub fn settings_screen() -> impl IntoElement {
    let init = untracked(store::settings);
    let init_cache = untracked(store::cache_stats);
    let api_host = signal(init.api_host);
    let web_host = signal(init.web_host);
    let cdn_region = signal(init.cdn_region);
    let proxy_mode = signal(init.proxy_mode);
    let proxy_host = signal(init.proxy_host);
    let proxy_port = signal(init.proxy_port.to_string());
    let download_dir = signal(init.download_dir);
    let net_advanced_open = signal(false);

    let api_limit_sig = signal(init_cache.api_limit as f64);
    let cover_mb_sig = signal(init_cache.cover_limit_mb as f64);
    let content_mb_sig = signal(init_cache.content_limit_mb as f64);

    store::refresh_cache_stats();
    effect(move || {
        let s = store::settings();
        if api_host.get_untracked() != s.api_host {
            api_host.set(s.api_host);
        }
        if web_host.get_untracked() != s.web_host {
            web_host.set(s.web_host);
        }
    });
    effect(move || {
        let st = store::cache_stats();
        api_limit_sig.set(st.api_limit as f64);
        cover_mb_sig.set(st.cover_limit_mb as f64);
        content_mb_sig.set(st.content_limit_mb as f64);
    });

    let m = metrics();
    let is_mobile = m.is_mobile;

    view()
        .flex_1()
        .h_full()
        .pt(px(if is_mobile { 10.0 } else { m.page_padding }))
        .gap_3()
        .child(
            view()
                .w_full()
                .items_center()
                .pl(move || px(page_horizontal_padding().0))
                .pr(move || px(page_horizontal_padding().1))
                .child(
                    view()
                        .w_full()
                        .max_w(px(m.form_max_width))
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(when(
                            move || !is_mobile,
                            || {
                                text(move || t("SettingsTitle"))
                                    .role(AccessibilityRole::Header)
                                    .text_lg()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(move || text_color_role(TextRole::Primary))
                            },
                        ))
                        .child(
                            horizontal_fading_scroll(12.0).child(
                                segmented_text_group()
                                    .child(segmented_text_item(
                                        || store::settings_section() == SettingsSection::Network,
                                        move || SharedString::from(t("SettingsTabNetwork")),
                                        || store::set_settings_section(SettingsSection::Network),
                                    ))
                                    .child(segmented_text_item(
                                        || store::settings_section() == SettingsSection::Storage,
                                        move || SharedString::from(t("SettingsTabStorage")),
                                        || store::set_settings_section(SettingsSection::Storage),
                                    ))
                                    .child(segmented_text_item(
                                        || store::settings_section() == SettingsSection::Appearance,
                                        move || SharedString::from(t("SettingsTabAppearance")),
                                        || store::set_settings_section(SettingsSection::Appearance),
                                    ))
                                    .child(segmented_text_item(
                                        || store::settings_section() == SettingsSection::About,
                                        move || SharedString::from(t("SettingsTabAbout")),
                                        || store::set_settings_section(SettingsSection::About),
                                    )),
                            ),
                        ),
                ),
        )
        .child(
            page_scroll_body_adaptive(
                view().w_full().items_center().child(
                    view()
                        .w_full()
                        .max_w(px(m.form_max_width))
                        .child(dynamic(move || match store::settings_section() {
                            SettingsSection::Network => network::network_section(
                                api_host,
                                web_host,
                                cdn_region,
                                proxy_mode,
                                proxy_host,
                                proxy_port,
                                net_advanced_open,
                            )
                            .into_element(),
                            SettingsSection::Storage => storage::storage_section(
                                download_dir,
                                api_limit_sig,
                                cover_mb_sig,
                                content_mb_sig,
                            )
                            .into_element(),
                            SettingsSection::Appearance => {
                                appearance::appearance_section().into_element()
                            }
                            SettingsSection::About => about_panel_with_tagline(
                                crate::APP_META,
                                move || SharedString::from(t("AppTagline")),
                                store::update_status,
                                || store::check_for_updates(crate::APP_META),
                            )
                            .into_element(),
                        })),
                ),
            )
            .on_scroll(|e: &ScrollEvent| store::set_scroll_offset("settings", e.offset.y.0)),
        )
}
