# Matcha Design Document

## 1. Product Purpose & Dual-Platform Targets

**Matcha** (`nsh-app-matcha`) is a lightweight, ad-free native online manga & light novel reader built on **Native Shell (NSH 0.8.0)**, **`Bento` (`v1.11.0`)**, and **`Mochi` (`v1.3.0`)**. Both Desktop and Android are treated as first-class targets sharing 100% of business state, storage, caching, and source protocol layers while exposing platform-native shells and interactions.

- **Primary targets**:
  - **Desktop** (Windows / macOS / Linux): `minSize: 960x640`, hidden `48px` native title bar, `208px` **Bookshelf-first** sidebar (`Bookshelf / Discover / Category / Rank / Downloads / History / Settings`), pointer + keyboard-first workflow, right-click context menus (`styled_context_menu`), system tray, and bilingual `zh-CN` / `en-US`.
  - **Android** (API 26+): Adaptive mobile shell (`ViewportClass::Compact`, `< 760dp`):
    - **Zero redundant hamburger drawer** — clean **4-Tab floating capsule dock** (`Bookshelf / Discover[Discover·Category·Rank] / Downloads / Settings`) with auto-hide on downward scroll and reveal on upward scroll / route change.
    - **Edge-to-Edge display geometry**: Top bars (`mobile_top_bar` and `detail_screen` header) flow behind the status bar/notch with `bento::shell::effective_safe_insets().top`; bottom floating dock, detail selection bar, toasts, action sheets, and Mochi reader HUDs/status bars strictly clear both the system gesture bar (`safe_area().bottom`) and physical display R-corners (`corner_inset` / `bottom_corner_horizontal()`), and landscape left/right display cutouts.
    - **Touch-first ergonomics**: Minimum 40–48dp touch targets, collapsed redundant mobile page titles (reclaiming vertical space), work-card `⋯` triggers opening `bento::ui::action_sheet`, and a real navigation history stack for hardware/gesture `on_back_press` rooted at `Bookshelf`.
- **Visual family**: Follows the Bento Light & Dark design system (`theme.json`) with ceremonial matcha jade-green primary accents (`#16803c` light / `#52c97a` dark), dynamic accent theme support, `0.5rem` base radius, crisp `1pt` hairlines, and 100% semantic `theme()` tokens (zero raw hex literals in `src/`).
- **Core tasks**:
  1. Start directly on the local `redb` **Bookshelf** (with a primary CTA to Discover when empty), one-click update checking (`NEW` badge), and reading history.
  2. Discover, browse by category, view rankings, and search online manga & light novels via CopyManga's dual-channel protocol (6 HOT manga mirrors + official API v3 + Web AES-128-CBC fallback).
  3. Read online/offline manga and light novels via `Mochi` with notch/gesture-bar/R-corner aware immersive canvases, compositor page-flip animations (`Slide`, `Cover`, `Fade`, `Scroll`), 5 eye-care themes, inline illustration lightbox, and Traditional-to-Simplified conversion.
  4. Manage grouped batch downloads, 3-tier disk caches, appearance, and network speed tests inside a clean 3-section segmented **Settings** screen (`Network / Storage & Cache / Appearance`).

---

## 2. Motion Inventory

| Surface / Screen | State Change | Tool & Tokens | Reduced Motion | Verified |
|---|---|---|---|---|
| **Global Controls (`bento::ui`)** | Button, segmented item, filter chip & slider thumb hover / press / drag | Native `.hover()` wash (`instant` 120ms) + `.active(\|s\| s.scale(0.97))` / slider thumb `scale(1.1)` (`fast` 150ms) | Instant wash, no scale | [x] |
| **Desktop Title Bar & Sidebar (`shell/desktop.rs`)** | Concentric Manga/Novel pill switcher (`rounded_full` outer + inner) & active route selection / re-tap scroll-to-top | Direct `view().rounded_full()` + `content_type_tab`, `sidebar_nav_item_reactive` (`fast` 150ms) | Instant swap | [x] |
| **Mobile Explore Subtabs (`shell/mobile.rs`)** | Flowing underline indicator, tab press feedback, re-tap scroll-to-top & horizontal pan tab switch (`Discover ↔ Category ↔ Rank`) | Native UI-thread `pan_values` + `PanActivation::horizontal(8dp, 28dp)` + `AnimatedNode::interpolate` & `add` + `spring` (`260ms`, damping `0.84`) on `bind_translate_x`; tab `.active()` scale (`0.96`, `fast` 150ms) | Instant jump (`reduce_motion()`) | [x] |
| **Progressive Skeletons & Discover Refresh (`ui/mod.rs`, `discover.rs`, `shell/mobile.rs`, `category.rs`, `detail.rs`)** | Per-block skeletons for Discover carousel/sections, Category chips/grid, Rank/Search grids & Detail hero/chapters; Discover refresh button busy state, mobile icon spin & completion toast | Semantic `theme().muted` / `theme().card` / `theme().border` static skeletons; desktop `action_busy` (`Refreshing...`), mobile `animate_spin()` on `icons::REFRESH` + `NoticeCenter` toast | Identical static skeletons; no spin (`reduce_motion()`) | [x] |
| **Mobile Paged Lists (`ui/page.rs`)** | Bottom rubber-band pull-up overscroll to load more | Native UI-thread `pan_values` + `PanActivation::vertical(8dp, 22dp, Up)` + `AnimatedNode::interpolate` rubber-band (`bind_translate_y`) & spring release (`260ms`, damping `0.88`) | Instant trigger without translation | [x] |
| **Mobile Floating Dock (`shell/mobile.rs`)** | Active tab pill highlight & scroll auto-hide / reveal (`translate_y` + `opacity`) | `transition_all` (`200ms` dock show/hide; `fast` 150ms active pill) | Instant show/hide (`0ms`) | [x] |
| **Mobile Action Sheet (`bento::ui::action_sheet`)** | Bottom sheet enter/dismiss over scrim & row highlight | `MotionPreset::FadeInUp` + `transition_colors` (`fast` 150ms) | Instant appear & swap | [x] |
| **Work Cards & Virtualized Lists (`ui/mod.rs`, `bookshelf/`, `downloads/`)** | Virtualized `virtual_list` cell recycling (zero per-row local signals), card hover border tint & touch active wash | `virtual_list` + `transition_colors` (`instant` 120ms) | Instant swap | [x] |
| **Manga Reader (`mochi::manga_reader`)** | HUD bars, Chapter Picker & Quick Settings popovers; bidirectional top/bottom rubber-band pull & wheel overscroll for previous/next chapter | `styled_popover` origin-anchored scale (`0.96 -> 1.0`) & fade (`instant`); native bidirectional `pan_values` + `AnimatedNode::interpolate` rubber-band (`bind_translate_y`) & spring (`260ms`, damping `0.88`) | Instant show/hide; trigger without translation | [x] |
| **Novel Reader (`mochi::novel_reader`)** | Page flip (`Slide` / `Cover` with spine shadow / `Fade`) | Native compositor `AnimatedValue::timing` (`base` 240ms Slide / 260ms Cover / 200ms Fade, ease-out) on `bind_translate_x` & `bind_opacity` | Instant swap (`reduce_motion()`) | [x] |
| **Novel Reader (`mochi::novel_reader`)** | Inline illustration lightbox & popovers | `styled_popover` (`instant`); full-window scrim lightbox | Instant show/hide | [x] |
| **Dialogs & Toasts** | About / Update dialog & NoticeCenter toast | `bento::ui::modal_dialog` (`slow` 360ms) & `notice_toast` (`base` 240ms) | Instant appear/dismiss | [x] |
