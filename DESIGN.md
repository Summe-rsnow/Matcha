# Matcha Design Document

## 1. Product Purpose & Targets

**Matcha** (`nsh-app-matcha`) is a lightweight, ad-free native desktop online manga & light novel reader built on **Native Shell (NSH 0.8.0)** and **`Bento` (`v1.6.0`)**.

- **Primary target**: Windows desktop (`minSize: 960x640`, hidden `48px` native title bar, pointer + keyboard-first workflow, bilingual `zh-CN` / `en-US`).
- **Visual family**: Follows the Bento Light & Dark design system (`theme.json`) with ceremonial matcha jade-green primary accents (`#16803c` light / `#52c97a` dark), `0.5rem` base radius, crisp `1pt` hairlines, and 100% semantic `theme()` tokens (zero raw hex literals in `src/`).
- **Core tasks**:
  1. Discover, browse by category, view rankings, and search online manga & light novels via CopyManga's dual-channel protocol (6 HOT manga mirrors + official API v3 + Web AES-128-CBC fallback).
  2. Maintain a local `redb` bookshelf with one-click update checking (red `NEW` badge) and reading history.
  3. Read online manga in an immersive dark reader (Scroll / PageFlip Single / Double / RTL, zoom, N+3 preloading) and online light novels with native compositor page-flip animations (`Slide`, `Cover` with spine shadow, `Fade`, `Scroll`), desktop single/double columns, 5 eye-care themes, inline illustration lightbox, and Traditional-to-Simplified Chinese conversion.
  4. Configure API/Web hosts, Mainland/Overseas CDN routes, HTTP/SOCKS5 proxies, and run concurrent node speed tests in the built-in Network Toolbox.

---

## 2. Motion Inventory

| Surface / Screen | State Change | Tool & Tokens | Reduced Motion | Verified |
|---|---|---|---|---|
| **Global Controls (`bento::ui`)** | Button, segmented item & filter chip hover / press | Native `.hover()` wash (`instant` 120ms) + `.active(\|s\| s.scale(0.97))` (`fast` 150ms) | Instant wash, no scale | [x] |
| **Title Bar & Sidebar (`shell.rs`)** | Manga/Novel switch & active route change | `segmented_text_item` & `sidebar_nav_item_reactive` (`base` 240ms) | Instant swap | [x] |
| **Work Cards (`ui/mod.rs`)** | Card hover border tint | `transition_colors` (`instant` 120ms) | Instant swap | [x] |
| **Manga Reader (`manga_reader.rs`)** | HUD bars, Chapter Picker & Quick Settings popovers | `styled_popover` origin-anchored scale (`0.96 -> 1.0`) & fade (`instant`) | Instant show/hide | [x] |
| **Novel Reader (`novel_reader.rs`)** | Page flip (`Slide` / `Cover` with spine shadow / `Fade`) | Native compositor `AnimatedValue::timing` (`base` 240ms Slide / 260ms Cover / 200ms Fade, ease-out) on `bind_translate_x` & `bind_opacity` | Instant swap (`reduce_motion()`) | [x] |
| **Novel Reader (`novel_reader.rs`)** | Inline illustration lightbox & popovers | `styled_popover` (`instant`); full-window scrim lightbox | Instant show/hide | [x] |
| **Dialogs & Toasts** | About / Update dialog & NoticeCenter toast | `bento::ui::modal_dialog` (`slow` 360ms) & `notice_toast` (`base` 240ms) | Instant appear/dismiss | [x] |
