//! Semantic skeleton loading placeholders for Matcha views (Bento 2.0 `SurfaceRole` & `RadiusTier`).

use nsh_core::prelude::*;

use super::{
    border_color, card, grid_gap, metrics, radius_tier, surface_color, BorderRole, RadiusTier,
    SurfaceRole,
};

// ── Unified Semantic Skeleton Primitives ─────────────────────────────────────

pub use bento::ui::skeleton_block;

/// Full-width semantic skeleton bar (e.g. title or subtitle lines).
pub fn skeleton_bar(h: f32, r: f32) -> View {
    view()
        .w_full()
        .h(px(h))
        .rounded(px(r))
        .bg(move || surface_color(SurfaceRole::Inset))
}

/// Spotlight carousel skeleton matching the Discover banner card geometry.
pub fn banner_skeleton(is_mobile: bool, container_w: f32) -> impl IntoElement {
    let visible_slots = if container_w >= 720.0 { 2usize } else { 1usize };
    let card_h = if is_mobile { 148.0_f32 } else { 172.0_f32 };
    let cover_w = if is_mobile { 108.0_f32 } else { 126.0_f32 };
    let slot_gap = 12.0_f32;
    let slot_w = ((container_w
        - slot_gap * (visible_slots.saturating_sub(1) as f32)
        - 2.0)
        / (visible_slots as f32))
        .max(240.0)
        .floor();

    let mut row = view()
        .test_id("discover-banner-skeleton")
        .w_full()
        .flex_row()
        .gap_3();
    for _ in 0..visible_slots {
        row = row.child(
            view()
                .w(px(slot_w))
                .h(px(card_h))
                .flex_shrink_0()
                .flex_row()
                .rounded(move || radius_tier(RadiusTier::Lg))
                .overflow_hidden()
                .bg(move || surface_color(SurfaceRole::Raised))
                .border_1()
                .border_color(move || border_color(BorderRole::Subtle))
                .child(
                    view()
                        .w(px(cover_w))
                        .h_full()
                        .bg(move || surface_color(SurfaceRole::Inset)),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .h_full()
                        .p(px(if is_mobile { 12.0 } else { 14.0 }))
                        .justify_between()
                        .gap_2()
                        .child(
                            view()
                                .w_full()
                                .gap_2()
                                .child(
                                    view()
                                        .flex_row()
                                        .gap_1p5()
                                        .child(skeleton_block(48.0, 18.0, 9.0))
                                        .child(skeleton_block(44.0, 18.0, 9.0)),
                                )
                                .child(skeleton_bar(16.0, 4.0))
                                .child(skeleton_block(140.0, 12.0, 4.0)),
                        )
                        .child(skeleton_block(96.0, 12.0, 4.0)),
                ),
        );
    }
    row
}

/// Grid work-card skeleton matching `work_card_sized` geometry.
pub fn work_card_skeleton(card_w: f32) -> impl IntoElement {
    let is_mobile = bento::shell::is_mobile_platform();
    view()
        .w(px(card_w))
        .flex_shrink_0()
        .rounded(move || radius_tier(RadiusTier::Lg))
        .border_1()
        .border_color(move || border_color(BorderRole::Subtle))
        .bg(move || surface_color(SurfaceRole::Raised))
        .overflow_hidden()
        .child(
            view()
                .w_full()
                .h(px((card_w * 1.32).round()))
                .bg(move || surface_color(SurfaceRole::Inset)),
        )
        .child(
            view()
                .p(if is_mobile { px(6.0) } else { px(10.0) })
                .gap_1p5()
                .child(skeleton_bar(13.0, 4.0))
                .child(skeleton_block((card_w * 0.58).max(40.0), 11.0, 4.0)),
        )
}

/// Full-width list-mode work skeleton matching `work_list_card` geometry.
pub fn work_list_skeleton() -> impl IntoElement {
    view()
        .w_full()
        .flex_row()
        .rounded(move || radius_tier(RadiusTier::Lg))
        .border_1()
        .border_color(move || border_color(BorderRole::Subtle))
        .bg(move || surface_color(SurfaceRole::Raised))
        .overflow_hidden()
        .child(
            view()
                .w(px(100.0))
                .h(px(138.0))
                .flex_shrink_0()
                .bg(move || surface_color(SurfaceRole::Inset)),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .p_3()
                .justify_between()
                .gap_2()
                .child(
                    view()
                        .gap_1p5()
                        .child(skeleton_block(180.0, 15.0, 4.0))
                        .child(skeleton_block(110.0, 12.0, 4.0))
                        .child(
                            view()
                                .flex_row()
                                .gap_1p5()
                                .child(skeleton_block(52.0, 18.0, 9.0))
                                .child(skeleton_block(48.0, 18.0, 9.0)),
                        ),
                )
                .child(skeleton_block(140.0, 12.0, 4.0)),
        )
}

/// Adaptive grid or list work skeletons matching the user's current view mode.
pub fn work_grid_skeleton(is_list: bool, card_w: f32, count: usize) -> impl IntoElement {
    let mut container = if is_list {
        view().test_id("work-grid-skeleton").w_full().gap_2p5()
    } else {
        view()
            .test_id("work-grid-skeleton")
            .w_full()
            .flex_row()
            .flex_wrap()
            .gap(px(grid_gap()))
    };
    let n = if is_list { count.min(6) } else { count };
    for _ in 0..n {
        if is_list {
            container = container.child(work_list_skeleton());
        } else {
            container = container.child(work_card_skeleton(card_w));
        }
    }
    container
}

/// Category filter chip skeleton rows preventing height collapse before options arrive.
pub fn filter_chips_skeleton() -> impl IntoElement {
    let widths = [52.0_f32, 64.0, 56.0, 72.0, 60.0, 54.0, 68.0, 58.0];
    let mut row = view()
        .test_id("filter-chips-skeleton")
        .w_full()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_1p5();
    for w in widths {
        row = row.child(skeleton_block(w, 28.0, 14.0));
    }
    row
}

/// Detail screen hero card skeleton matching `detail_hero_card` geometry.
pub fn detail_hero_skeleton(is_mobile: bool) -> impl IntoElement {
    if is_mobile {
        card()
            .test_id("detail-hero-skeleton")
            .p_3()
            .gap_3()
            .child(
                view()
                    .flex_row()
                    .gap_3()
                    .child(skeleton_block(104.0, 142.0, 12.0))
                    .child(
                        view()
                            .flex_1()
                            .min_w(px(0.0))
                            .gap_2()
                            .child(skeleton_bar(18.0, 4.0))
                            .child(skeleton_block(130.0, 14.0, 4.0))
                            .child(
                                view()
                                    .flex_row()
                                    .gap_1p5()
                                    .child(skeleton_block(52.0, 20.0, 10.0))
                                    .child(skeleton_block(56.0, 20.0, 10.0)),
                            ),
                    ),
            )
            .child(skeleton_bar(12.0, 4.0))
            .child(
                view()
                    .flex_row()
                    .gap_2()
                    .child(skeleton_block(92.0, 34.0, 8.0))
                    .child(skeleton_block(88.0, 34.0, 8.0)),
            )
            .into_element()
    } else {
        card()
            .test_id("detail-hero-skeleton")
            .p_4()
            .flex_row()
            .gap_5()
            .child(skeleton_block(164.0, 228.0, 12.0))
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .gap_2p5()
                    .child(skeleton_block(240.0, 22.0, 5.0))
                    .child(skeleton_block(180.0, 14.0, 4.0))
                    .child(
                        view()
                            .flex_row()
                            .gap_1p5()
                            .child(skeleton_block(56.0, 20.0, 10.0))
                            .child(skeleton_block(64.0, 20.0, 10.0))
                            .child(skeleton_block(52.0, 20.0, 10.0)),
                    )
                    .child(skeleton_bar(13.0, 4.0))
                    .child(skeleton_block(320.0, 13.0, 4.0))
                    .child(
                        view()
                            .flex_row()
                            .gap_2()
                            .pt_1()
                            .child(skeleton_block(104.0, 36.0, 8.0))
                            .child(skeleton_block(96.0, 36.0, 8.0))
                            .child(skeleton_block(96.0, 36.0, 8.0)),
                    ),
            )
            .into_element()
    }
}

/// Detail screen chapter tile skeleton grid.
pub fn chapter_tiles_skeleton(ch_w: f32, count: usize) -> impl IntoElement {
    let h = if metrics().is_mobile { 48.0 } else { 34.0 };
    let mut grid = view()
        .test_id("detail-chapters-skeleton")
        .w_full()
        .flex_row()
        .flex_wrap()
        .gap_2();
    for _ in 0..count {
        grid = grid.child(
            view()
                .w(px(ch_w))
                .h(px(h))
                .flex_shrink_0()
                .rounded(move || radius_tier(RadiusTier::Md))
                .border_1()
                .border_color(move || border_color(BorderRole::Subtle))
                .bg(move || surface_color(SurfaceRole::Inset).opacity(0.65)),
        );
    }
    grid
}
