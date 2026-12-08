//! Settings — Appearance, Language, Accent Color & Reader Status Bar subsection.

use bento::shell::ThemeMode;
use nsh_base::theme;
use nsh_core::prelude::*;

use crate::i18n::Locale;
use crate::store;
use crate::ui::{
    action_sm, card, section_header, segmented_text_group, segmented_text_item, t, text_field,
    toggle_switch, ButtonKind,
};

pub(super) fn appearance_section(custom_hex: Signal<String>) -> impl IntoElement {
                card()
                    .p_4()
                    .gap_4()
                    .child(section_header(move || SharedString::from(t("SettingsAppearance"))))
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
                                    .child(text(move || t("SettingsT2s")).text_sm().text_color(move || theme().foreground))
                                    .child(text(move || t("SettingsT2sDesc")).text_xs().text_color(move || theme().muted_foreground)),
                            )
                            .child(
                                view()
                                    .flex_shrink_0()
                                    .child(toggle_switch(
                                        || store::settings().convert_t2s,
                                        "Traditional to Simplified",
                                        None,
                                        store::set_convert_t2s,
                                    )),
                            ),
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
                    )
                    .child(
                        view()
                            .gap_2()
                            .child(
                                text(move || t("SettingsAccentColor"))
                                    .text_sm()
                                    .text_color(move || theme().foreground),
                            )
                            .child({
                                let mut row = view().flex_row().flex_wrap().items_center().gap_1p5();
                                for preset in bento::theme_accent::ACCENT_PRESETS {
                                    let pid = preset.id;
                                    let dot_color = nsh_core::color::Hsla::parse_hex(preset.hex)
                                        .unwrap_or_default();
                                    let active = move || {
                                        store::settings()
                                            .accent_color
                                            .eq_ignore_ascii_case(pid)
                                    };
                                    row = row.child(
                                        nsh_base::button()
                                            .on_press(move || {
                                                custom_hex.set(String::new());
                                                store::set_accent_color(pid.to_owned());
                                            })
                                            .h(px(30.0))
                                            .px_2p5()
                                            .flex_row()
                                            .items_center()
                                            .gap_1p5()
                                            .rounded_full()
                                            .border_1()
                                            .border_color(move || {
                                                if active() {
                                                    theme().primary
                                                } else {
                                                    theme().border
                                                }
                                            })
                                            .bg(move || {
                                                if active() {
                                                    theme().accent
                                                } else {
                                                    theme().muted
                                                }
                                            })
                                            .child(
                                                view()
                                                    .w(px(12.0))
                                                    .h(px(12.0))
                                                    .rounded_full()
                                                    .bg(dot_color),
                                            )
                                            .child(
                                                text(move || {
                                                    if store::locale() == Locale::ZhCn {
                                                        preset.name_zh
                                                    } else {
                                                        preset.name_en
                                                    }
                                                })
                                                .text_xs()
                                                .text_color(move || {
                                                    if active() {
                                                        theme().accent_foreground
                                                    } else {
                                                        theme().foreground
                                                    }
                                                }),
                                            ),
                                    );
                                }
                                row
                            })
                            .child(
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        view().flex_1().min_w(px(0.0)).child(text_field(
                                            move || custom_hex.get(),
                                            move || t("SettingsAccentCustomHint").to_owned(),
                                            move |v: &str| custom_hex.set(v.to_owned()),
                                        )),
                                    )
                                    .child(action_sm(
                                        ButtonKind::Primary,
                                        move || SharedString::from(t("SettingsAccentApply")),
                                        move || {
                                            let raw = custom_hex.get_untracked();
                                            if let Some(norm) =
                                                bento::theme_accent::normalize_hex(&raw)
                                            {
                                                custom_hex.set(norm.clone());
                                                store::set_accent_color(norm);
                                            } else {
                                                let msg = if store::locale() == Locale::ZhCn {
                                                    "请输入有效的 6 位 Hex 颜色（如 #16803c）"
                                                } else {
                                                    "Please enter a valid 6-digit hex color (e.g. #16803c)"
                                                };
                                                store::notices().notify_bad(msg);
                                            }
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
                                view()
                                    .flex_1()
                                    .min_w(px(0.0))
                                    .gap_0p5()
                                    .child(
                                        text(move || t("ReaderStatusBarSetting"))
                                            .text_sm()
                                            .text_color(move || theme().foreground),
                                    )
                                    .child(
                                        text(move || t("ReaderStatusBarSettingDesc"))
                                            .text_xs()
                                            .text_color(move || theme().muted_foreground),
                                    ),
                            )
                            .child(view().flex_shrink_0().child(toggle_switch(
                                || store::settings().reader_show_status_bar,
                                "Reader bottom status bar",
                                None,
                                store::set_reader_show_status_bar,
                            ))),
                    )
}
