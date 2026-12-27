//! Settings — Appearance, Language, Accent Color, Reader Status Bar & Desktop Keymap subsection.

use bento::responsive::CardSize;
use bento::shell::{ThemeMode, is_mobile_platform};
use bento::ui::{motion_preference_picker, toggle_switch_labeled};
use nsh_core::prelude::*;

use crate::i18n::Locale;
use crate::store;
use crate::ui::{
    TextRole, accent_color_picker, card, icons, section_title_with_icon, segmented_text_group,
    segmented_text_item, setting_row, t, text_color_role,
};

use super::keymap::desktop_keymap_card;

pub(super) fn appearance_section() -> impl IntoElement {
    let is_mobile = is_mobile_platform();
    view()
        .w_full()
        .gap_4()
        .child(
            card()
                .p_4()
                .gap_4()
                .child(section_title_with_icon(icons::SUN, move || {
                    SharedString::from(t("SettingsAppearance"))
                }))
                .child(setting_row(
                    move || SharedString::from(t("SettingsT2s")),
                    move || SharedString::from(t("SettingsT2sDesc")),
                    toggle_switch_labeled(
                        || store::settings().convert_t2s,
                        move || SharedString::from(t("SettingsT2s")),
                        None,
                        store::set_convert_t2s,
                    ),
                ))
                .child(setting_row(
                    move || SharedString::from(t("SettingsLang")),
                    move || SharedString::from(t("SettingsLangDesc")),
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
                ))
                .child(setting_row(
                    move || SharedString::from(t("SettingsTheme")),
                    move || SharedString::from(t("SettingsThemeDesc")),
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
                ))
                .child(setting_row(
                    move || SharedString::from(t("SettingsMotionPref")),
                    move || SharedString::from(t("SettingsMotionPrefDesc")),
                    motion_preference_picker(
                        store::motion_preference,
                        store::set_motion_preference,
                    ),
                ))
                .child(
                    view()
                        .gap_2()
                        .child(
                            text(move || t("SettingsAccentColor"))
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || text_color_role(TextRole::Primary)),
                        )
                        .child(accent_color_picker(
                            || store::settings().accent_color,
                            None,
                            store::set_accent_color,
                        )),
                )
                .child(setting_row(
                    move || SharedString::from(t("SettingsCardSize")),
                    move || SharedString::from(t("SettingsCardSizeDesc")),
                    segmented_text_group()
                        .child(segmented_text_item(
                            || store::card_size() == CardSize::Small,
                            move || SharedString::from(t("SettingsCardSizeSmall")),
                            || store::set_card_size(CardSize::Small),
                        ))
                        .child(segmented_text_item(
                            || store::card_size() == CardSize::Large,
                            move || SharedString::from(t("SettingsCardSizeLarge")),
                            || store::set_card_size(CardSize::Large),
                        )),
                ))
                .child(when(
                    move || is_mobile,
                    || {
                        view()
                            .w_full()
                            .gap_4()
                            .child(setting_row(
                                move || SharedString::from(t("SettingsHaptics")),
                                move || SharedString::from(t("SettingsHapticsDesc")),
                                toggle_switch_labeled(
                                    store::haptics_enabled,
                                    move || SharedString::from(t("SettingsHaptics")),
                                    None,
                                    store::set_haptics_enabled,
                                ),
                            ))
                            .child(setting_row(
                                move || SharedString::from(t("ReaderStatusBarSetting")),
                                move || SharedString::from(t("ReaderStatusBarSettingDesc")),
                                toggle_switch_labeled(
                                    || store::settings().reader_show_status_bar,
                                    move || SharedString::from(t("ReaderStatusBarSetting")),
                                    None,
                                    store::set_reader_show_status_bar,
                                ),
                            ))
                    },
                )),
        )
        .child(when(move || !is_mobile, desktop_keymap_card))
}
