# Matcha Design Document

## 1. Product Purpose & Dual-Platform Targets

**Matcha** (`nsh-app-matcha` `v1.9.0`) is a lightweight, ad-free native online manga & light novel reader built on **Native Shell (NSH 0.12.0)**, **`Bento` (`v2.4.0`)**, and **`Mochi` (`v2.4.0`)**. Both Desktop and Android are treated as first-class targets sharing 100% of business state, storage, caching, and source protocol layers while exposing platform-native shells and interactions.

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

## 2. M2 Audit: Local Widgets & Direct NSH UI Calls (`src/`)

Every app-local UI helper and direct `nsh_base` / `nsh_core` UI primitive in `Matcha/src/` is inventoried below with its M2 disposition (`reuse` = delegate/adopt Bento 2.0 or Mochi 2.0, `migrate` = update styling/motion/tokens to match Bento 2.0, `keep` = intentional Matcha-specific primitive, `n/a` = non-visual/infrastructure).

### 2.1 App-Local UI Helpers & Shell Primitives

| Local Helper / Component | Location | Role | M2 Disposition | Notes |
|---|---|---|---|---|
| `content_type_switcher` / `content_type_tab` | `src/shell/mod.rs` | Concentric Manga / Light-Novel pill switcher in title bar & mobile Explore bar | `migrate` | Built on `base_button` + `view().rounded_full()` to avoid outer radius overwrite; align pill height (`26/30`), contrast, and `S`/`P`/`H` presets with Bento 2.0 segmented control |
| `desktop::title_bar` / `sidebar` | `src/shell/desktop.rs` | 48px desktop header + 208px Bookshelf-first sidebar + tray | `reuse` | Uses `title_bar_shell`, `title_bar_brand_clickable`, `title_bar_right_with_theme`, `about_icon_button`, `sidebar_nav_item_reactive` |
| `mobile::mobile_top_bar` / `explore_subtabs_bar` / `bottom_dock` | `src/shell/mobile.rs` | Edge-to-Edge mobile header, animated underline subtabs + horizontal pan, 4-tab floating dock | `migrate` | `floating_dock` & `floating_dock_item` (`reuse` Bento); `explore_subtabs_bar` (`keep` pan + flowing indicator, align tokens/touch targets ≥48dp); `mobile-discover-refresh` button (`migrate` to `P`/`B` tokens) |
| `workspace` | `src/shell/workspace.rs` | Kept-alive tab container (`Bookshelf`, `Discover`, `Category`, `Rank`) + Detail overlay | `keep` | Preserves scroll/image state across tabs; Detail overlay entry/exit targets `N` (or `X` shared-element cover transition) with `I` fallback |
| `content_type_badge_*` | `src/ui/mod.rs` | Manga / Novel corner icon badge (`18px`/`22px`) & reactive text pill badge | `keep` | Reader-overlay token badge safe for recycled `list()` cells; align radius (`0.75R`) and typography |
| `remote_cover_image` / `remote_cover_image_reactive` | `src/ui/mod.rs` | Async cached cover image with `theme().muted` placeholder & `fade_duration` | `keep` | Subscribes to `cover_image_version` for recycled `list()` cells; enforce consistent aspect ratio (`3:4`) without distortion |
| `view_mode_toggle_button` | `src/ui/mod.rs` | Grid ↔ List view toggle button (40dp mobile / 30px desktop) | `migrate` | Built on `base_button`; migrate to shared `icon_action` / Bento 2.0 toolbar button sizing & `H`/`P`/`G` states |
| `screen_toolbar` / `work_scroll_container` / `paged_work_scroll_container*` | `src/ui/page.rs` | Desktop/mobile header slot, scrollable responsive grid, mobile bottom pull-up rubber-band overscroll | `keep` | Uses Bento `LayoutMetrics` & `PanActivation::vertical`; ensure `reduce_motion()` instant load trigger and safe-area clearance |
| `open_work_summary_sheet` | `src/ui/page.rs` | Mobile `⋯` sheet launcher (`Open Detail`, `Add/Remove Bookshelf`) | `reuse` | Delegates to `store::open_action_sheet` -> `bento::ui::action_sheet` |
| `work_card` / `work_card_sized` / `work_list_card` / `work_item_view` | `src/ui/work_card.rs` | Online work 3:4 grid card & list row with rank badge, status pill, `⋯` sheet, context menu | `migrate` | Built on `base_button`; migrate border/hover/press states (`I01` card + `H`/`P`, no grid scale) and prepare `X` shared-element cover hook |
| `banner_skeleton`, `work_*_skeleton`, `filter_chips_skeleton`, `detail_hero_skeleton`, `chapter_tiles_skeleton`, `skeleton_bar` | `src/ui/skeletons.rs` | Geometric content placeholders matching final card/hero/chapter geometry | `migrate` | Uses `theme().muted`/`card`/`border` + `bento::ui::skeleton_block`; align radius (`0.75R`/`R`/`1.5R`) and `I06` busy/static rules |
| `last_read_banner` | `src/views/bookshelf/banner.rs` | Dedicated Bookshelf "Last Read" card with cover, chapter, continue CTA & context/sheet menu | `migrate` | Built on `base_button`; align card hierarchy (`I01`) and `action_sm` CTA |
| `shelf_virtual_list` / `shelf_virtual_grid` | `src/views/bookshelf/cards.rs` | Virtualized Bookshelf list & multi-column grid (`list()`) | `migrate` | Uses `list()` with zero per-row signals; migrate card/row surface & hover/press tokens (`K03`, `I01`) |
| `detail_hero_card`, `chapter_tile`, `floating_select_bar` | `src/views/detail/{hero,chapters}.rs` | Detail hero (3:4 cover, tags, actions, intro), chapter grid tiles, floating download selection dock | `migrate` | `detail_hero_card` prepares shared-element `X` cover target; `chapter_tile` & `floating_select_bar` migrate selection contrast & `O`/`L` bar transitions |
| `discover` banner carousel & horizontal cards | `src/views/discover.rs` | Interactive 3:4 cover carousel & horizontal preview shelves | `migrate` | Uses `base_button` cards + `hint_tooltip` + `styled_context_menu`; align `I01` card border & `H`/`P` states |
| `render_grouped_work_list`, `render_work_download_detail`, `select_check_badge` | `src/views/downloads/{mod,list,detail}.rs` | Grouped work download rows, per-chapter task rows, multi-select checkmark badge | `migrate` | Uses `list()` + `progress_bar` + `status_badge` + `action_sm*`; align `F01`, `I04`, `K03` |
| `manga_reader_screen` / `novel_reader_screen` | `src/views/{manga_reader,novel_reader}.rs` | Thin store adapters wiring Matcha state into `mochi::{manga_reader_screen,novel_reader_screen}` | `reuse` | Delegates all HUD, paginator, popovers, and status bar chrome to Mochi 2.0 |
| `icons::brand_mark` / `icons::tray_icon_src` | `src/ui/icons.rs` | Matcha food brand mark SVG & 64×64 tray PNG (`ImageSrc`) | `keep` | `J01` brand asset; zero animation |

### 2.2 Direct `nsh_base` & `nsh_core` UI Calls

| Symbol / API | Locations (`Matcha/src/`) | Purpose | M2 Disposition | Notes |
|---|---|---|---|---|
| `nsh_base::button` (`base_button`) | `shell/{mod,mobile}.rs`, `ui/{mod,work_card}.rs`, `views/{bookshelf/{banner,cards},discover,downloads/{list,detail}}.rs` | Custom clickable cards, list rows, pill tabs, mobile refresh icon, `⋯` triggers | `migrate` | Unstyled behavior primitive; standardize hover wash (`H`), active press (`P`, no grid-card shrink), `focus_visible(focus_ring)`, and `accessibility_label` |
| `nsh_base::theme` | All `src/shell/`, `src/ui/`, `src/views/`, `src/lib.rs` | Semantic color & radius token lookup | `reuse` | Extend usage to new Bento 2.0 semantic roles (`surface/*`, `control/*`, `border/*`, `text/*`, `status/*`) |
| `nsh_base::nav_page` | `src/shell/mod.rs:193` | Hidden `NavPage` setting immersive reader `StatusBarSetting` (light foreground, hidden) | `keep` | Migrated from `nsh_core::element::screen()` in M1; verify Android status bar hiding & restoration on exit |
| `nsh_core::prelude::list` | `src/views/bookshelf/cards.rs` (2), `src/views/downloads/{detail,list}.rs` (2) | Virtualized Bookshelf list/grid & Downloads group/task lists (`ListViewport::Parent`) | `reuse` | Migrated from `virtual_list()` in M1; zero per-row signals, stable `.key()`/`.keys()`, `K03` row styling |
| `nsh_core::prelude::on_key_with(..., When::Always)` | `src/shell/mod.rs:110` | Global `Escape` handler (sheet -> close-confirm -> mobile search -> about -> detail back) | `migrate` | In M2 desktop keymap rollout, coordinate with Bento Keymap scopes so IME/text inputs & overlays consume `Escape` cleanly first |
| `nsh_core::prelude::on_back_press` | `src/shell/mod.rs:98` | Android hardware/gesture back handler (search bar -> `store::handle_mobile_back`) | `keep` | Works alongside `dialog()`/`Popover` native back interception |
| `nsh_core::element::desktop::{tray, set_tray, MenuItem, quit, current_window}` | `src/shell/{mod,desktop}.rs` | System tray menu, window ref & quit command | `reuse` | Paired with `bento::shell::{desktop_window, bind_close_handler, remember_window_placement, restore_and_focus_window}` |
| `nsh_core::{PanActivation, PanDirection, AnimatedNode, Spring}` | `src/shell/mobile.rs`, `src/ui/page.rs` | Explore horizontal pan tab switch & mobile pull-up overscroll | `keep` | Native UI-thread gestures; honor `reduce_motion()` instant fallback |
| `nsh_core::element::pick_paths` | `src/store/downloads/batch.rs:78` | Native folder picker for exporting offline chapters | `n/a` | Non-UI async file dialog service |

---

## 3. Component Ledger (`M2` Baseline Inventory)

Responsible owner for all Matcha-side entries: `matcha` (shared controls delegated to `bento` / `mochi`). All entries start at `未验证` pending M2 gallery freeze and Matcha visual/behavioral verification.

| 组件 ID | 导出名 | 使用页 | 变体 | 状态 | 负责人 | 证据 | 结论 |
|---|---|---|---|---|---|---|---|
| A01 | `bento::ui::action`, `action_sm`, `action_busy`, `action_disabled`, `action_sm_disabled` | Bookshelf, Discover, Category, Detail, Downloads, History, Settings | `Primary`, `Secondary`, `Ghost`, `Destructive`; default/sm/busy/disabled | `未验证` | `bento` / `matcha` | — | `reuse` (migrate look via Bento 2.0) |
| A02 | `bento::ui::about_icon_button`, `mobile_touch_icon`, `view_mode_toggle_button`, mobile refresh `base_button` | Desktop Title Bar, Mobile Top Bar, Discover | Desktop 26/30px, Mobile 40–48dp, busy spin | `未验证` | `bento` / `matcha` | — | `reuse` Bento + `migrate` local `view_mode_toggle_button` / refresh |
| A04 | `bento::ui::hint_tooltip` | `ui/mod.rs` badges, `ui/work_card.rs`, `views/discover.rs`, `shell/desktop.rs` | Hover delay (~400ms in 2.0), focus instant | `未验证` | `bento` / `matcha` | — | `reuse` |
| A05 | `bento::ui::segmented_text_group`, `segmented_text_item`; `shell::content_type_switcher` | Detail Hero, Rank, Settings (`mod`, `network`, `appearance`), Title/Mobile Top Bar | Inline text pills, Manga/Novel concentric pill | `未验证` | `bento` / `matcha` | — | `reuse` Bento + `migrate` `content_type_switcher` |
| B01 | `bento::ui::text_field` | Settings Network (proxy host/port, domain override, URL speed test), Settings Storage (cache MB / download path) | Single-line, validation state, IME input | `未验证` | `bento` / `matcha` | — | `reuse` |
| B02 | `bento::ui::search_input_with_submit` | Desktop Title Bar, Mobile Top Bar (expandable search) | Clear button, Enter submit, Escape blur/close | `未验证` | `bento` / `matcha` | — | `reuse` |
| B06 | `bento::ui::toggle_switch` | Settings Appearance (reduce motion / close behavior if toggled), Settings Storage (auto-export) | Standard track + thumb, disabled | `未验证` | `bento` / `matcha` | — | `reuse` |
| B07 | `bento::ui::slider` | Settings Storage (cache cap MB, max concurrent downloads) | Continuous track + thumb + right-aligned numeric label | `未验证` | `bento` / `matcha` | — | `reuse` |
| D01 / D02 | `bento::ui::styled_context_menu`, `styled_menu_item`, `styled_menu_separator` | Bookshelf (`banner`, `cards`), Discover, `ui/work_card` | Desktop right-click menu with destructive item | `未验证` | `bento` / `matcha` | — | `reuse` |
| E01 | `bento::ui::sidebar_nav_item_reactive` | Desktop Sidebar (`shell/desktop.rs`) | 7 routes (`Bookshelf..Settings`), active + count/badge | `未验证` | `bento` / `matcha` | — | `reuse` |
| E02 | `bento::shell::floating_dock`, `floating_dock_item`; `shell::mobile::explore_subtabs_bar` | Mobile Bottom Dock (4 tabs), Mobile Explore Subtabs (3 tabs) | Capsule dock + scroll auto-hide; flowing underline + pan | `未验证` | `bento` / `matcha` | — | `reuse` dock + `keep`/`migrate` Explore subtabs |
| E03 | `bento::ui::filter_chip` | Bookshelf, Category, Detail (groups/order/select), Downloads, Settings Network | Selected/unselected, count/label | `未验证` | `bento` / `matcha` | — | `reuse` |
| F01 | `bento::ui::progress_bar` | Downloads (`list.rs`, `detail.rs`) | Determinate progress + right-aligned numeric readout | `未验证` | `bento` / `matcha` | — | `reuse` |
| G01 / G02 | `bento::ui::setting_row`, `section_title_with_icon`, `accent_color_picker` | Settings (`network`, `storage`, `appearance`) | Narrow/wide layout, 6 preset swatches + custom hex | `未验证` | `bento` / `matcha` | — | `reuse` |
| H01 | `bento::ui::action_sheet`, `ActionSheetItem`, `ActionSheetTone` | `shell/mod.rs` (driven by `bookshelf/sheets.rs`, `ui/page.rs`) | `Normal`, `Primary`, `Destructive`, `Cancel`, safe-area bottom | `未验证` | `bento` / `matcha` | — | `reuse` |
| I01 | `bento::ui::card`; `ui/work_card`, `bookshelf/banner`, `discover` carousel card | Bookshelf, Discover, Detail, History, Downloads, Settings | Static surface card vs interactive hover/press cover card | `未验证` | `bento` / `matcha` | — | `reuse` `card` + `migrate` interactive cover cards |
| I03 | `bento::ui::divider` | Settings Storage | Hairline separator | `未验证` | `bento` / `matcha` | — | `reuse` |
| I04 | `bento::ui::status_badge`; `ui::content_type_badge_*` | Bookshelf, Discover, Detail, Downloads, History, Settings Network, `work_card` | `Ok`, `Warn`, `Bad`, `Info`, `Neutral`; Manga/Novel cover badge | `未验证` | `bento` / `matcha` | — | `reuse` `status_badge` + `keep` `content_type_badge_*` |
| I05 | `bento::ui::empty_state`, `async_state_shell` | Bookshelf, Downloads, History, `ui/page.rs` (Discover/Category/Rank/Search) | Empty, loading, offline/error retry | `未验证` | `bento` / `matcha` | — | `reuse` |
| I06 | `bento::ui::skeleton_block`; `ui/skeletons.rs` | Discover, Category, Rank, Search, Detail | Carousel, grid/list, chips, hero, chapter tiles | `未验证` | `bento` / `matcha` | — | `reuse` `skeleton_block` + `migrate` local skeletons |
| I07 | `bento::updater::about_dialog_with_tagline`, `bento::shell::confirm_close_dialog` | `shell/mod.rs` | About/update modal, desktop close confirmation modal | `未验证` | `bento` / `matcha` | — | `reuse` |
| I09 | `bento::shell::mobile_aware_notice_overlay`, `NoticeCenter` | `shell/mod.rs` | Toast stack clearing mobile dock & gesture bar | `未验证` | `bento` / `matcha` | — | `reuse` |
| J01 | `ui/icons.rs` (`brand_mark`, `tray_icon_src`, `bento::ui::icons::svg_icon`) | Desktop/Mobile Header, About Dialog, Tray, all buttons/badges | 13–24px SVG icons, food brand mark | `未验证` | `bento` / `matcha` | — | `reuse` / `keep` |
| K01 | `bento::shell::desktop_window`, `title_bar_shell`, `mobile_top_bar_with_below`, `nsh_base::nav_page` | `lib.rs`, `shell/{mod,desktop,mobile}.rs` | Frameless desktop window + tray, Edge-to-Edge mobile shell, hidden reader status bar | `未验证` | `bento` / `matcha` | — | `reuse` / `keep` |
| K03 | `nsh_core::prelude::list` (`shelf_virtual_list`, `shelf_virtual_grid`, downloads `list`) | Bookshelf, Downloads (`list`, `detail`) | Virtualized list/multi-column grid, zero per-row signals | `未验证` | `matcha` | — | `migrate` row/card surface tokens |
| R01 / R02 | `mochi::manga_reader_screen`, `mochi::novel_reader_screen` | `views/manga_reader.rs`, `views/novel_reader.rs` | Immersive Manga & Light Novel readers + HUD/popovers/status bar | `未验证` | `mochi` / `matcha` | — | `reuse` (covered in `Mochi/DESIGN.md`) |

---

## 4. Per-Screen Motion Inventory (Motion 2.0 Plan)

> **Status:** All M2 rows are `未验证` until Bento M2 foundations/gallery freeze and Matcha visual/device matrix checks run. Presets refer to `BENTO_2_MOTION_PLAN.md` §03 (`I` 0ms, `P` 80ms, `H` 120ms, `G` 150ms, `S` 180ms, `O` in 200ms/out 140ms, `L` 220ms, `N` 260ms, `X` 300ms, `D` drag/≤300ms, `B` ~1s cycle).

### 4.1 Global Controls & Shells (`shell/mod.rs`, `shell/desktop.rs`, `shell/mobile.rs`, `shell/workspace.rs`)

| Surface / Screen | Trigger -> End State | Tool & Motion 2.0 Preset | Reduced Motion & Interruption | Keyboard / Back Path | Verified |
|---|---|---|---|---|---|
| **Global Controls (`bento::ui`)** | Hover, active press, focus ring, disabled/busy swap across buttons, chips, switches, sliders, inputs | `H` (120ms ease-out color wash), `P` (80ms press wash + 0.98 scale on standalone buttons only; 120ms release), `I` (0ms focus ring & disabled), `G` (150ms icon/text cross-fade), `B` (native busy spinner) | `I` instant wash/state swap; no scale/spin; rapid press cancels cleanly & latest state wins | `Tab` / `Shift+Tab` order, `Enter`/`Space` activate, `focus_visible(focus_ring)` | 未验证 |
| **Desktop Title Bar & Sidebar (`shell/desktop.rs`)** | Route selection across 7 sidebar tabs; re-tap active tab scrolls to top; Manga/Novel concentric switcher toggle; window resize & tray restore | `S` (180ms sidebar active indicator & content-type pill), `H` (120ms hover), `I` (kept-alive tab surface swap; no window-resize layout animation) | `I` instant active pill & route swap; re-tap scroll-to-top jumps cleanly | Sidebar focus navigation; desktop keymap (`Ctrl+F` search focus, `Alt+←` back, `F11` fullscreen in M2+) | 未验证 |
| **Mobile Top Bar & Search (`shell/mobile.rs`)** | Tap Search icon -> inline search input opens & focuses; tap close or `on_back_press` -> search closes & restores header | `O` (200ms in / 140ms out or `G` 150ms bar swap); `I` focus transfer | `I` instant swap; `mobile_search_open` interrupts cleanly on route change | `on_back_press` closes search before popping navigation stack; IME composition protected | 未验证 |
| **Mobile Explore Subtabs (`shell/mobile.rs`)** | Tap `Discover / Category / Rank` or horizontal pan swipe (`Discover ↔ Category ↔ Rank`) -> flowing underline tracks pan & springs to target | Native UI-thread `pan_values` + `PanActivation::horizontal(8dp, 28dp)` + `AnimatedNode::interpolate` & `add` + `D` spring (`≤260ms`, damping `0.84`) on `bind_translate_x`; `P` (80ms) on tab tap | `I` instant tab & underline jump when `reduce_motion()`; rapid reverse swipe retargets from live position | Touch pan cancels cleanly on vertical scroll; tap active subtab scrolls to top | 未验证 |
| **Mobile Floating 4-Tab Dock (`shell/mobile.rs`)** | Downward scroll -> dock hides clear of gesture bar; upward scroll / route switch -> dock reveals; tab switch -> active capsule highlights | `O` / `L` (`200ms` dock `translate_y` + `opacity` hide/reveal), `S` (180ms active tab highlight) | `I` instant show/hide & active pill swap | Dock clears `safe_area().bottom` & display R-corners; `on_back_press` pops History/Search/Detail -> Settings/Downloads -> Bookshelf -> OS | 未验证 |
| **Workspace Tab & Detail Overlay (`shell/workspace.rs`)** | Kept-alive tab switch (`Bookshelf / Discover / Category / Rank`); open Detail -> overlay covers workspace; back -> returns to prior tab preserving scroll | Tab switch `I` (0ms, no re-mount); Detail push/pop `N` (260ms fade + ≤8dp shift) or `X` (300ms shared cover when source visible & stable, else `N`/`I` fallback) | `I` instant switch/dismiss; rapid back cancels in-flight `X`/`N` cleanly without leaving cover stuck | `Escape` (desktop) / `on_back_press` (Android) / header Back button pops Detail & restores focus | 未验证 |

### 4.2 Content & Library Screens (`views/*`, `ui/*`)

| Surface / Screen | Trigger -> End State | Tool & Motion 2.0 Preset | Reduced Motion & Interruption | Keyboard / Back Path | Verified |
|---|---|---|---|---|---|
| **Bookshelf (`views/bookshelf/*`)** | Launch on Bookshelf -> Last Read banner + virtualized grid/list (`list()`); filter chips (`All/Manga/Novel`) & "Check Updates" busy -> `NEW` badges; empty CTA -> Discover; card `⋯` -> Action Sheet / right-click Context Menu | `I` / `K03` recycled `list()` rows (zero per-row signals), `H`/`P` card border & press wash (no grid scale), `B` Check Updates busy button, `G` badge update, `X`->`N` cover-to-Detail (fallback `N`/`I` if card scrolled off-screen or cover failed) | Static cards & badges; `I` instant swap on filter/view-mode toggle; Check Updates spinner stops when done/off-screen | Keyboard focus on banner, filter chips, cards (`Enter` open Detail), `⋯` button, context menu `Esc` | 未验证 |
| **Discover (`views/discover.rs`)** | Initial load -> per-block `banner_skeleton` & `work_grid_skeleton`; data arrival -> 3:4 carousel + horizontal shelves; refresh tap -> busy button / mobile refresh spin -> completion toast | `I06` static geometric skeletons -> `G` (150ms) content reveal (stale content kept on refresh without white flash); `B` refresh spin (`animate_spin()` on mobile, `action_busy` on desktop); `H`/`P` card feedback | Identical static skeletons; no refresh spin when `reduce_motion()`; rapid refresh ignores duplicate taps while loading | Carousel buttons, card focus, `⋯` action sheet / context menu, bottom pull-up load-more | 未验证 |
| **Category (`views/category.rs`)** | Initial load -> `filter_chips_skeleton` + grid skeleton; tap theme/ordering `filter_chip` -> reload filtered works; mobile bottom pull-up -> load next page | `E03` `filter_chip` (`H`/`P`/`G`), `I06` skeletons -> `G` content swap; mobile pull-up `PanActivation::vertical` + `D` spring release (`≤260ms`) | Instant filter swap; pull-up triggers next page without vertical translation | Chip keyboard activation & focus preservation across filter reloads | 未验证 |
| **Rank (`views/rank.rs`)** | Toggle period (`Day/Week/Month/All`) or audience `segmented_text_group` -> reload ranked grid/list; mobile pull-up -> load next page | `A05` `S` (180ms) segmented indicator; `H`/`P` card feedback; `D` pull-up overscroll | `I` instant segment & rank list swap; pull-up without translation | Segment arrow/Tab navigation; focus preserved on active segment | 未验证 |
| **Search (`views/search.rs`)** | Submit search query -> loading skeleton -> paged Manga/Novel results; view mode toggle; clear/empty state | `I06` skeleton -> `G` result reveal; `H`/`P` card states; `I05` empty/error retry | Static skeleton & instant reveal; stale search request responses discarded | Enter submits query (IME composition protected); `Escape` blurs input first, then closes mobile search | 未验证 |
| **Detail & Chapters (`views/detail/*`)** | Open Detail -> hero skeleton (or preview cover/title from `X`/`N`) -> full metadata, bookshelf toggle, start/continue reading, chapter groups & order chips, multi-select download mode -> `floating_select_bar` slides in at bottom | `N` / `X` (cover hero transition with `N`/`I` fallback on interruption/off-screen), `I06` `detail_hero_skeleton` & `chapter_tiles_skeleton` -> `G` reveal, `E03` group/order chips, `O` (200ms/140ms) `floating_select_bar` enter/exit clearing safe area | `I` instant bar appear/disappear & state swap; rapid open/back cancels transition cleanly | `Escape` / `on_back_press` exits multi-select or pops Detail back to prior route; Tab order across actions & chapters | 未验证 |
| **Downloads (`views/downloads/*`)** | Filter chips (`All/Downloading/Paused/Completed/Failed`), grouped work list (`list()`), enter work download detail (`list()`), multi-select batch pause/resume/retry/delete/export, live `progress_bar` updates, single-authority `DownloadEngine` status badges (`Downloading` / `Paused` / `Waiting for foreground` / `Auto-retrying`), checkpoint resume across restarts & screen opening self-heal | `K03` `list()` recycling (zero per-row signals), `F01` `H` smooth progress bar updates (latest value wins), `I04` `G` status badge swaps, `B` exporting busy button | `I` instant progress & status updates; no row-by-row entrance animations on tick updates | `on_back_press` / `Escape` exits selection mode or work detail back to grouped list; keyboard accessible row actions | 未验证 |
| **History (`views/history.rs`)** | Open History -> chronological work list with corner `content_type_badge_icon_only_sm` & "Continue" action; clear history / empty state | `I01` card row `H`/`P`, `I05` empty state | `I` instant row & clear transition | `on_back_press` / `Escape` returns to previous route | 未验证 |
| **Settings (`views/settings/*`)** | Switch `Network / Storage & Cache / Appearance` segments; run concurrent node speed test (`action_busy` -> latency `status_badge`); toggle proxy/CDN/auto-export; drag cache/concurrency `slider`; pick theme mode, locale, `accent_color_picker`, `reduce_motion` | `A05` `S` (180ms) section switch; `B` speed-test & cache-clear busy buttons; `I04` `G` latency badges; `B07` `I` slider drag; `G02` `S` accent swatch selection (`I` theme color update, no full-screen color animation) | Instant swatch/segment swap; switching `reduce_motion` ON immediately stops active transitions/spins | Full Tab/Shift+Tab traversal across inputs, toggles, sliders, segments; IME safe in proxy/URL/path fields | 未验证 |

### 4.3 Readers & Global Overlays (`views/{manga_reader,novel_reader}.rs`, `shell/mod.rs`)

| Surface / Screen | Trigger -> End State | Tool & Motion 2.0 Preset | Reduced Motion & Interruption | Keyboard / Back Path | Verified |
|---|---|---|---|---|---|
| **Manga Reader (`mochi::manga_reader_screen`)** | Enter/exit immersive frameless chrome + hidden status bar; toggle HUD top/bottom bars; open Quick Settings & Chapter Picker popovers; Scroll/PageFlip navigation; bidirectional pull/wheel overscroll prev/next chapter | `O` / `G` HUD & `reader_styled_popover` (origin-anchored scale + fade), `D` bidirectional `pan_values` rubber-band + spring (`≤260ms`, damping `0.88`), `B` page loading spinner | Instant HUD/popover show/hide; overscroll triggers chapter change without translation; backgrounding stops prefetch & spinners | Reader keys (`Left`/`Right`/Space/Hud toggle), `Escape` / `on_back_press` closes popovers first then exits reader (restoring status bar & window chrome) | 未验证 |
| **Novel Reader (`mochi::novel_reader_screen`)** | Enter/exit immersive reader; page flip (`Slide` / `Cover` with shadow / `Fade` / `Scroll`); HUD, Chapter Picker, Quick Settings popovers; inline illustration full-screen lightbox; font-size / line-height change preserving text anchor | Native compositor `AnimatedValue::timing` (`N`/`S` ~240–260ms Slide/Cover, 200ms Fade) on `bind_translate_x` & `bind_opacity`; `O` popovers & lightbox scrim | Instant page swap & instant lightbox/popover show/hide (`reduce_motion()`); rapid page turn retargets cleanly | Keyboard page turn + `Escape` / `on_back_press` closes lightbox/popovers first then exits reader | 未验证 |
| **Mobile Action Sheet (`bento::ui::action_sheet`)** | Tap `⋯` on any work card/banner -> bottom sheet enters over modal scrim; tap action / Cancel / scrim / `onCancel` -> dismisses cleanly | `dialog()` + `O` (`MotionPreset::FadeInUp` 200ms in / 140ms out) + `H`/`P` row feedback | `I` instant appear/dismiss; closing removes scrim completely so background is clickable | `dialog()` intercepts `Escape` & Android back (`on_cancel` -> `store::close_action_sheet()`) | 未验证 |
| **About & Close-Confirm Dialogs (`shell/mod.rs`)** | Open About/Updater or Desktop close confirmation -> modal dialog enters; Escape / Cancel / Close -> dismisses & restores focus | `I07` `dialog()` + `O` modal backdrop & card transition | `I` instant dialog appear/dismiss | `Escape` closes top dialog (`close_confirm_open` -> `about_open`), restoring trigger focus | 未验证 |
| **Notice Toasts (`mobile_aware_notice_overlay`)** | Async success/warning/error -> toast enters above mobile dock & gesture bar; auto-dismiss or manual close | `I09` `O` toast enter/exit + `L` stack shift | `I` instant toast appear/dismiss | Never steals keyboard focus; clears safe area & floating dock | 未验证 |

---

## 5. Android & Performance Verification Notes (`§06` / `§08` M2+ Targets)

- **Shared-Element Cover Transition (`X`)**: Prototype in `Mango` first, then adopt in `Matcha` (`Bookshelf / Discover / Category / Rank / Search` -> `Detail` hero) keyed by stable `(content_type, path_word)` + active tab scope, strictly degrading to `N` or `I` when the source card is off-screen, duplicated, failed to load, or interrupted by back navigation.
- **Android Lifecycle & Low-Memory Resilience**: Verify foreground/background transitions, portrait ↔ landscape rotation (notch/cutout & R-corner `effective_safe_insets()`), system back gesture, soft keyboard (`mobile_search_open` & settings inputs), and memory pressure — pause background chapter/image prefetch and `animate_spin()` loops when backgrounded or off-screen, and never duplicate full-resolution cover/page bitmaps for animations.
- **Image Budget & Pagination**: Measure L1 `ImageLruCache`, `mochi` decode cache, and disk cache separately; cancel stale chapter decode/prefetch tasks on chapter switch and prioritize visible reader pages.


---

## 7. M4 Redesign — Bento 2.0, Motion 2.0, Shared Element `X`, Mochi 2.0 Hooks & Desktop Keymap

### Bento 2.0 Semantic Design Contract
- **Semantic Roles Only**: All views, shells, cards, skeletons, notices, and settings subsections consume colors and radii exclusively through `bento::ui` roles (`SurfaceRole::{Base, Inset, Raised, Overlay}`, `ControlRole::{Rest, Hover, Pressed, Selected, Disabled}`, `BorderRole::{Subtle, Strong, Focus}`, `TextRole::{Primary, Secondary, Disabled}`, `RadiusTier::{Sm, Md, Lg, Full}`, `concentric_radius`, `ValueTone`) and `nsh_base::theme()`. Zero raw hex literals, `rgb(0x...)`, or `rgba(0x...)` appear in `src/`.
- **Numeric Readouts & Controls**: Downloads progress/byte counters, cache budgets, concurrency steppers, chapter numbers, and badges use `.tabular_nums()`. Interactive cards and icon controls provide distinct hover, pressed, selected, and keyboard `focus_visible(focus_ring)` states.
- **Mobile `>=48dp` Touch Targets & Edge-to-Edge Safe Areas**: Mobile header actions (`view_mode_toggle_button`, `mobile_refresh_button`, `mobile_touch_icon`), Explore subtab tabs (`explore_subtab_button`), card touch triggers (`card_touch_action_button`), Settings steppers/clear actions (`responsive_action_sm`), and Detail actions meet `>=48dp` touch sizing. Adaptive navigation (`ViewportClass::from_width`) transitions seamlessly between compact bottom floating capsule dock (`390x844` portrait) and expanded sidebar (`844x390` landscape / desktop).
- **Reactive `bento::motion` (Zero `reduce_motion()` Snapshots / Zero `MOTION_*`)**: All motion timing and scale calls read `bento::motion::is_reduced_motion()`, `effective_duration_for(MotionToken::...)`, `effective_scale(...)`, and `drag_release_spring()` inside reactive closures/effects so runtime OS/simulated `reduce_motion` toggles apply immediately without remounting.

### Component Ledger (M4 Audit)
| Surface / Control | Strategy | Status | Notes / Verification |
| --- | --- | --- | --- |
| Desktop Title Bar & Sidebar (`shell/desktop.rs`) | `reuse` (`Bento` shell) + `migrated` | Verified | `48px` frameless title bar, `desktop_bookshelf_default_sidebar_and_segmented_settings` |
| Mobile Top Bar, Search, Subtabs & Floating Dock (`shell/mobile.rs`, `ui/mod.rs`) | `migrated` | Verified | `48dp` controls, spring swipe/underline (`drag_release_spring`), `android_compact_shell_*` + `android_orientation_*` |
| `Bookshelf`, `Discover`, `Category`, `Rank`, `Search` (`views/{bookshelf,discover,category,rank,search}.rs`, `ui/work_card.rs`) | `migrated` | Verified | Scoped cards, `list()` zero per-row signals, `SharedCardScope` |
| Work Detail + Floating Select Bar (`views/detail/{mod,hero,chapters}.rs`) | `migrated` | Verified | Continuously mounted hero cover across preview -> full hydration; `>=48dp` mobile touch wrappers |
| Downloads & History Virtualized Lists (`views/downloads/*`, `views/history.rs`) | `migrated` | Verified | `list()` with stable `.keys(...)`, zero per-row local signals, `.tabular_nums()` |
| Settings (`network`, `storage`, `appearance`, `keymap`) | `migrated` + `new` (`keymap.rs`) | Verified | `matcha.keymap.v1` rebind/conflict/reset + `F11` guard, `desktop_keymap_*` |
| Manga & Novel Readers (`views/{manga_reader,novel_reader}.rs`) | `reuse` (`Mochi` `*_with_hooks`) | Verified | `mochi_reader_image_hooks_chapter_cancel_priority_and_background_trim` |
| Skeletons, Notices & Action Sheet (`ui/skeletons.rs`, `shell/mod.rs`) | `migrated` | Verified | `SurfaceRole`/`BorderRole` tokens, `mobile_aware_notice_overlay` |

### Motion Inventory (M4)
| Element / Flow | Motion Token | Fallback (`is_reduced_motion()` / Guard) | Verification |
| --- | --- | --- | --- |
| Cover <-> Detail <-> Back (`detail_hero_card`, `work_card`, `discover`) | `MotionToken::SharedElement` (`X`) | `Instant` (`I`) on `is_reduced_motion()` or non-card trigger; `Navigation` (`N`) on offscreen source, `duplicate_count > 1`, failed cover image, or mid-flight (`<310ms`) back interruption | `shared_element_x_bidirectional_and_n_i_fallbacks` |
| Detail Overlay Enter/Exit & Reader HUD / Exit | `MotionToken::Navigation` (`N`) / `Overlay` (`O`) — Detail stays mounted beneath readers opened from Detail (`is_detail_mounted()`); exiting a reader fades/shifts the reader overlay out (`0pt -> +8pt`, `260ms`, `PointerEvents::None`) directly over the intact Detail page | `Instant` (`I`) (`0ms`, `0pt` offset) via reactive `effect(is_reduced_motion())`; rapid re-open cancels pending exit unmount via generation counter | `shared_element_x_bidirectional_and_n_i_fallbacks`, `desktop_keymap_*` |
| Mobile Explore Swipe & Underline Indicator | `MotionToken::Gesture` (`G`) + `drag_release_spring()` | Direct `.set()` when `is_reduced_motion()` | `android_compact_shell_*`, `android_orientation_*` |
| Layout Expand / Advanced Network / Filters | `MotionToken::Layout` (`L`) (`trigger_layout_animation`) | Suppressed automatically by `bento::motion` under reduced motion | `desktop_bookshelf_*` |
| Card / Button Hover, Press & Selection | `MotionToken::Hover` (`H`), `Press` (`P`), `Selection` (`S`) | `effective_scale` = `1.0`, `effective_duration_for` = `0ms` | Unit + headless smoke |
| Cover Async Fade & Refresh Spin | `MotionToken::Swap` (`X/Swap` fade) / `Busy` (`B`) | `0ms` fade / static icon when `is_reduced_motion()` | Static audit + headless |

### §06 Shared Element `X` Scoping & Fallbacks
- Key format: `matcha:cover:<scope>:<grid|list>:<ct_prefix>:<path_word>` (`scope` in `{"bookshelf", "discover", "category", "rank", "search"}`; view-mode namespacing prevents Grid ↔ List toggles from triggering partial shared-element animations on only currently mounted covers).
- Source lists remain mounted beneath the `Detail` overlay so scroll position and source geometry stay live for bidirectional return.
- Source cover hides (`is_shared_cover_lifted`) only while its specific `(scope, content_type, path_word)` is actively paired with `Detail` via `DetailTransitionKind::SharedElement`.
- Telemetry (`store::detail_transition_telemetry()`) records `kind`, `fallback`, `back_kind`, `back_fallback`, `in_flight`, and `shared_key` for deterministic verification.

### §06 Mochi 2.0 `ReaderImageHooks` & Memory Budget
- `views/manga_reader.rs` and `views/novel_reader.rs` use `mochi::manga_reader_screen_with_hooks` and `mochi::novel_reader_screen_with_hooks` wired to `store::reader_image_hooks()`.
- `ChapterRequestGate` cancels stale chapter network/decode results on chapter switches (`HOOK_STALE_CANCELS`).
- `prioritize_visible` routes visible page URLs through `request_content_image_visible` ahead of background prefetch (`READER_VISIBLE_PATHS`).
- `Lifecycle::Background` pauses reader prefetch loops (`READER_PREFETCH_PAUSED`) and trims `ImageLruCache::with_decoded_budget(96, 64 MiB, 256 MiB)` via `trim_fraction(1, 3)` while preserving bookshelf covers and active visible reader pages.

### Desktop Keymap (`matcha.keymap.v1`)
- Built via `store::build_matcha_keymap_registry()` and bound with `bento::keymap::bind_desktop_keymap`:
  - `app.settings` (`mod+,`, `Global`)
  - `search.focus` (`mod+f`, `Page("main")`)
  - `app.refresh` (`mod+r`, `Global`)
  - `navigation.back` (`alt+left`, `Global`)
  - `window.fullscreen` (`alt+enter`, `Global` — `F11` intentionally never bound and rejected if entered)
  - `reader.next_page` (`n`, `Page("reader")`), `reader.previous_page` (`p`, `Page("reader")`), `reader.toggle_hud` (`h`, `Page("reader")`)
- `When::Auto` guarantees IME composition and text editing isolation; `any_modal_open` suspends commands beneath dialogs/sheets; `Escape` cancels shortcut recording before any page/modal navigation; overrides persist under `"matcha.keymap.v1"` in `redb` + `Storage`.

---

## 8. Phase 1 & 2 UI/UX Refinement (`v1.8.4`)

- **Global Confirmation Dialog & Page-Root Sheets (`shell/mod.rs`, `store/navigation.rs`)**: Destructive actions across Downloads (clear records, delete files, remove task), History (clear all, delete entry), Bookshelf (remove work), Search (clear history), and Settings (all 4 clear-cache actions, reset download dir, reset all shortcuts) route through a single global `bento::ui::confirm_dialog` wired into `any_modal_open`, `Escape`, and Android `on_back_press`. Mobile `detail_more_sheet` and `category_filter_sheet` are hoisted to page roots and controlled by store state for reliable Escape/back dismissal.
- **Downloads Flagship Benchmark (`views/downloads/{mod,list,detail}.rs`)**:
  - Minimal top bar: storage size badge + active count + single `⋯` overflow menu (desktop `styled_menu` / mobile `action_sheet`).
  - Quiet completed group & chapter rows (zero redundant badges/buttons; entire row opens chapters/offline reader); abnormal groups show concise `{count} 项异常` + quick `Retry` with right chevron strictly anchored at the far right edge.
  - Content-type badge moved to cover bottom-right (`content_type_badge_icon_only_reactive`); zero `flex_wrap` truncation defects.
  - Batch management toolbar moved to a bottom-anchored safe-area-aware floating bar (`downloads-batch-bar`).
  - Long-press (`action_sheet`) & right-click (`styled_context_menu`) expose secondary actions; checkmarks use `icons::CHECK`.
- **Cross-App Noise Reduction & Touch Hygiene**:
  - History rows are directly clickable to continue reading with 18×18 corner badges and trash-icon clear trigger.
  - Bookshelf header uses a spinning refresh icon button; grid cards make cover+title fully interactive; list rows & last-read banner use cover corner badges and compact right play buttons.
  - Detail removes the `bucket_expanded` `▼`/`▲` toggle next to chapter range chips (single horizontal fading scroll row), moves author out of `flex_wrap`, folds desktop download sub-actions into `styled_menu`, moves mobile reading mode into the hoisted More sheet, slims down `floating_select_bar`, replaces arrow glyphs with Bento SVG icons, and removes the lingering `long_pressed` guard flag.
  - Discover carousel drops redundant content-type pill; Category sheet adds section headers, error retry, and Reset Filters; Search fixes chip-delete a11y/tooltip; Settings hides mobile-only toggles on desktop and uses SVG `MINUS`/`PLUS`/`CHEVRON_UP`/`CHEVRON_DOWN` icons.
  - Mobile top bar eliminates empty placeholder slots on Downloads/Settings; desktop hides view-mode toggle where inapplicable; all mobile interactive controls (`view_mode_toggle_button`, `mobile_refresh_button`, detail/downloads buttons, steppers, `responsive_action_disabled`) use genuine `>=48dp` hitboxes.

---

## 9. NSH 0.12.0 & Motion 2.1 Upgrade Notes (`v1.9.0`)

- **Baseline**: `NSH 0.12.0 · Bento v2.4.0 · Mochi v2.4.0 · Matcha v1.9.0`.
- **Novel Reader Keyboard Flip (`ISSUE-017`)**: `views/novel_reader.rs` wires `NovelReaderHost::on_bind_flip` to `store::set_novel_flip_handler`, so desktop `READER_NEXT_PAGE` / `READER_PREVIOUS_PAGE` shortcuts invoke the animated flip handler in `Route::NovelReader`.
- **Windows Installer Defaults (`ISSUE-018` / `ISSUE-019`)**: `.github/workflows/release.yml` calls `reusable-release-windows.yml@v2.4.0` with `create-desktop-shortcut: false` (`Flags: unchecked` on `desktopicon`) and `runasoriginaluser` post-install launches.
- **Native Navigation Stack (`PLAN-002`)**: `shell/workspace.rs` uses `nsh_base::{nav_stack, nav_page}` for `Detail` push/pop with `.animation(shared_screen_animation())` (`ScreenAnimation::Shared`), predictive swipe-back (`on_dismiss`), and `bind_aux_navigation` (desktop `AuxClickButton::Back`).
- **Mobile & Bottom Sheets (`PLAN-003`)**: Top-right mobile action count is capped at `<= 3`; Detail uses `48dp` circular back/refresh controls, a collapsible `line_clamp(3)` brief with `MotionToken::Layout` spring transitions, and `bento::ui::bottom_sheet` for secondary actions & category filters; Bookshelf supports 2/3-column mobile grid toggles (`bookshelf_mobile_cols`); horizontal filter strips use `horizontal_fading_scroll`.
- **Virtualization & Responsive Grids (`ISSUE-003`)**: `ui/page.rs` (`paged_work_scroll_container_with_header`) and `bookshelf` use virtualized `list()` backed by `bento::responsive::CardGridSpec::media`.
- **Settings, Keymap & Search History (`ISSUE-004/011/012/013/014`)**: `bento::ui::shortcut_recorder_button` handles live keycap capture, `Escape` cancel, `F11` reserved reject, conflict replacement, and unbinding; `page_scroll_body_adaptive` keeps scrollbars flush; Settings includes `About` (`about_panel_with_tagline`) and `motion_preference_picker`; `redb` `SEARCH_HISTORY_TABLE` persists deduplicated recent searches (max 20).
- **Readers & Android Intent (`Mochi v2.4.0`)**: Immersive readers bind `mochi::reader_immersive_status_bar` and `mochi::reader_orientation_lock().supported_orientations()`; `App` forwards OS share-sheet text (`next_open_text().await`) straight into search.
