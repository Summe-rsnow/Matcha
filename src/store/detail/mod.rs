//! Work detail & chapter list state, loading, and §06 Shared Element (`X`) transition planning.

mod actions;
mod fetch;
mod transition;

use nsh_core::prelude::*;

use crate::db::models::{ChapterItem, WorkDetail};

use super::state::*;

pub use actions::{
    open_detail, open_detail_from_card, open_detail_with_preview, quick_continue_reading,
    refresh_detail, retry_detail_chapters, switch_detail_group,
};
pub(in crate::store) use transition::plan_back_from_detail_transition;
pub use transition::{
    card_shared_element_key, card_shared_element_key_for_mode, detail_shared_element_key,
    discover_work_occurrence_count, is_card_visible_in_scope, is_grid_card_visible,
    is_shared_cover_lifted, route_scope_name, set_card_layout_y, set_grid_viewport_metrics,
    set_scope_viewable_range, shared_cover_key, shared_cover_key_for_mode,
};

// ── Detail Reactive Getters ──────────────────────────────────────────────────

pub fn detail_transition_kind() -> DetailTransitionKind {
    if bento::motion::is_reduced_motion() {
        return DetailTransitionKind::Instant;
    }
    global::<DetailTransitionState>().with(|s| s.0.kind)
}

pub fn detail_transition_telemetry() -> DetailTransitionTelemetry {
    LAST_DETAIL_TELEMETRY.lock().clone()
}

pub fn detail() -> Option<WorkDetail> {
    global::<DetailState>().get().0
}

pub fn detail_preview_only() -> bool {
    global::<DetailPreviewOnlyState>().get().0
}

pub fn detail_group() -> String {
    global::<DetailGroupState>().get().0
}

pub fn detail_chapters() -> Vec<ChapterItem> {
    global::<DetailChaptersState>().get().0
}

pub fn detail_chapters_loading() -> bool {
    global::<DetailChaptersLoadingState>().get().0
}

pub fn detail_chapters_error() -> Option<String> {
    global::<DetailChaptersErrorState>().get().0
}

pub fn detail_loading() -> bool {
    global::<DetailLoadingState>().get().0
}

pub fn detail_error() -> Option<String> {
    global::<DetailErrorState>().get().0
}
