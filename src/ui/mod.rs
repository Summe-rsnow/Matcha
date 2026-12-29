//! Matcha's styled UI layer built on `bento::ui`, `bento::motion`, and semantic `theme()` tokens.

mod badges;
mod controls;
pub mod icons;
mod media;
pub mod page;
mod skeletons;
mod work_card;

pub use badges::*;
pub use controls::*;
pub use media::*;
pub use skeletons::*;
pub use work_card::*;

pub use bento::motion::{
    DRAG_RELEASE_MAX_MS, MotionToken, NAVIGATION_MS, NAVIGATION_SHIFT_PT, OVERLAY_ENTER_MS,
    OVERLAY_EXIT_MS, OVERLAY_SHIFT_PT, PRESS_ICON_SCALE, PRESS_SCALE, effective_duration_for,
    effective_scale, is_reduced_motion, layout_animation, shared_element_slot,
    shared_element_transition, trigger_layout_animation,
};
pub use bento::ui::{
    ActionSheetItem, ActionSheetTone, BorderRole, ButtonKind, ControlRole, IconKind, RadiusTier,
    SurfaceRole, TextRole, ValueTone, accent_color_picker, action, action_busy, action_disabled,
    action_sheet, action_sm, action_sm_disabled, action_with_icon, border_color, bottom_nav_item,
    button, card, card_interactive, checkbox, checkbox_labeled, color, concentric_radius,
    confirm_dialog, control_color, divider, empty_state, empty_state_with_action, external_link,
    external_link_button, filter_chip, focus_ring, hint_tooltip, hotkey_badge, icon_action,
    icon_action_disabled, icon_action_spinning_with_tip, icon_action_with_tip,
    interactive_card_border, meta_row, modal_dialog, mono_font, notice_toast, progress_bar,
    progress_modal_dialog, radio_option, radio_option_labeled, radius, radius_tier, search_input,
    search_input_reactive, search_input_with_submit, section_header, section_title_with_icon,
    segmented_icon, segmented_icon_reactive, segmented_text_group, segmented_text_item,
    setting_row, sidebar_nav_item, sidebar_nav_item_reactive, slider, status_badge,
    styled_context_menu, styled_menu, styled_menu_item, styled_menu_item_checked,
    styled_menu_separator, styled_popover, surface_color, tag_input, text_color_role, text_field,
    text_field_reactive, textarea, toggle_switch, toggle_switch_labeled, toolbar_separator,
};
pub use page::{
    async_state_shell, bottom_scroll_clearance, metrics, open_work_summary_sheet,
    page_horizontal_padding, paged_work_scroll_container, paged_work_scroll_container_with_header,
    safe_insets, screen_toolbar, work_scroll_container, work_scroll_container_with_header,
};

use crate::i18n;
use crate::store;

pub fn t(key: &'static str) -> &'static str {
    i18n::t(store::locale(), key)
}

pub fn tf(key: &'static str, args: &[(&str, &str)]) -> String {
    i18n::tf(store::locale(), key, args)
}

/// Formats an RFC3339 or ISO date string into a compact local `YYYY-MM-DD HH:MM` label.
pub fn format_short_datetime(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(trimmed) {
        return dt
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M")
            .to_string();
    }
    if let Some((date_part, rest)) = trimmed.split_once('T') {
        let hm: String = rest.chars().take(5).collect();
        if !hm.is_empty() {
            return format!("{date_part} {hm}");
        }
        return date_part.to_owned();
    }
    trimmed.to_owned()
}

/// Shared horizontal & vertical gap for work grids (delegated to `bento::responsive::CardGridSpec`).
pub fn grid_gap() -> f32 {
    bento::responsive::CardGridSpec::media(bento::shell::is_mobile_platform()).gap
}

/// Computes `(columns, card_width)` via `bento::responsive::CardGridSpec::media_sized`.
pub fn grid_columns_and_width(container_w: f32) -> (usize, f32) {
    let is_mobile = bento::shell::is_mobile_platform();
    bento::responsive::grid_columns_and_width_for(
        container_w,
        bento::responsive::CardGridSpec::media_sized(is_mobile, store::card_size()),
    )
}

/// Computes a responsive card width via `bento::responsive::CardGridSpec::media`.
pub fn compute_card_width(container_w: f32) -> f32 {
    grid_columns_and_width(container_w).1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_status_tone_distinguishes_ongoing_and_finished() {
        assert_eq!(work_status_tone("连载中"), ValueTone::Ok);
        assert_eq!(work_status_tone("連載中"), ValueTone::Ok);
        assert_eq!(work_status_tone("已完结"), ValueTone::Info);
        assert_eq!(work_status_tone("已完結"), ValueTone::Info);
        assert_eq!(work_status_tone("Completed"), ValueTone::Info);
        assert_eq!(work_status_tone("休刊"), ValueTone::Warn);
        assert_eq!(work_status_tone("短篇"), ValueTone::Neutral);
    }
}
