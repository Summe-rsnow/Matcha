//! Desktop Keymap registry, `matcha.keymap.v1` persistence, and recording state for Matcha.

use bento::keymap::{
    DesktopKeymap, KeymapAction, KeymapRebindError, KeymapRegistry, KeymapScope, PersistedKeymap,
    actions,
};
use nsh_core::prelude::*;
use nsh_core::storage::Storage;
use redb::Database;

use crate::db::operations;
use crate::i18n;

use super::settings::locale;
use super::state::{current_db, notices};

pub const KEYMAP_STORAGE_KEY: &str = "matcha.keymap.v1";

/// Builds Matcha's canonical desktop command registry (`NO F11`, `Alt+Enter` fullscreen,
/// `When::Auto` IME-safe defaults, plus reader-scoped `reader.next_page`,
/// `reader.previous_page`, `reader.toggle_hud`).
pub fn build_matcha_keymap_registry() -> KeymapRegistry {
    let mut reg = KeymapRegistry::with_desktop_defaults();
    reg.register_action(KeymapAction::new(
        actions::APP_SETTINGS,
        KeymapScope::Global,
        "打开设置",
        "Open Settings",
        Some("mod+,"),
    ));
    reg.register_action(KeymapAction::new(
        actions::SEARCH_FOCUS,
        KeymapScope::Page("main".to_owned()),
        "聚焦搜索框",
        "Focus Search",
        Some("mod+f"),
    ));
    reg.register_action(KeymapAction::new(
        actions::APP_REFRESH,
        KeymapScope::Global,
        "刷新当前数据",
        "Refresh View",
        Some("mod+r"),
    ));
    reg.register_action(KeymapAction::new(
        actions::NAVIGATION_BACK,
        KeymapScope::Global,
        "返回上一页",
        "Navigate Back",
        Some("alt+left"),
    ));
    reg.register_action(KeymapAction::new(
        actions::WINDOW_FULLSCREEN,
        KeymapScope::Global,
        "切换全屏",
        "Toggle Fullscreen",
        Some("alt+enter"),
    ));
    reg.register_action(KeymapAction::new(
        actions::READER_NEXT_PAGE,
        KeymapScope::Page("reader".to_owned()),
        "阅读器下一页",
        "Reader Next Page",
        Some("n"),
    ));
    reg.register_action(KeymapAction::new(
        actions::READER_PREVIOUS_PAGE,
        KeymapScope::Page("reader".to_owned()),
        "阅读器上一页",
        "Reader Previous Page",
        Some("p"),
    ));
    reg.register_action(KeymapAction::new(
        actions::READER_TOGGLE_HUD,
        KeymapScope::Page("reader".to_owned()),
        "切换阅读器控制栏",
        "Toggle Reader HUD",
        Some("h"),
    ));
    reg
}

#[derive(Clone, Copy)]
struct DesktopKeymapSlot(DesktopKeymap);

impl Default for DesktopKeymapSlot {
    fn default() -> Self {
        Self(DesktopKeymap::new(build_matcha_keymap_registry()))
    }
}

/// Returns the surface-global [`DesktopKeymap`] controller for Matcha.
pub fn desktop_keymap() -> DesktopKeymap {
    global::<DesktopKeymapSlot>().with_untracked(|slot| slot.0)
}

pub(super) fn load_persisted_keymap(db: Option<&Database>) {
    desktop_keymap().reset_all();
    let raw =
        Storage::get_item(KEYMAP_STORAGE_KEY).or_else(|| db.and_then(operations::get_keymap_json));
    let Some(raw) = raw else {
        return;
    };
    match PersistedKeymap::from_json_str(&raw) {
        Ok(persisted) => desktop_keymap().apply_persisted(&persisted),
        Err(err) => log::warn!("Failed to parse persisted Matcha keymap: {err}"),
    }
}

/// Persists the current desktop keymap snapshot under `matcha.keymap.v1` in `Storage` & `redb`.
pub fn persist_desktop_keymap() {
    persist_keymap();
}

fn persist_keymap() {
    match desktop_keymap().to_persisted().to_json_string() {
        Ok(json) => {
            if let Err(err) = Storage::set_item(KEYMAP_STORAGE_KEY, json.clone()) {
                log::warn!("Failed to persist Matcha keymap to Storage: {err}");
            }
            if let Some(db_arc) = current_db() {
                let db_guard = db_arc.lock();
                if let Err(err) = operations::save_keymap_json(&db_guard, &json) {
                    log::warn!("Failed to persist Matcha keymap to redb: {err}");
                }
            }
        }
        Err(err) => log::warn!("Failed to serialize Matcha keymap: {err}"),
    }
}

/// Returns the active platform-formatted shortcut label for `action_id` (reactively tracked).
pub fn desktop_keymap_label(action_id: &str) -> Option<String> {
    desktop_keymap().display_label(action_id)
}

/// Validates and rebinds `action_id` to `new_shortcut`, persisting overrides under `matcha.keymap.v1`.
pub fn rebind_desktop_shortcut(
    action_id: &str,
    new_shortcut: &str,
) -> Result<(), KeymapRebindError> {
    desktop_keymap().rebind(action_id, new_shortcut)?;
    persist_keymap();
    Ok(())
}

/// Unbinds any conflicting overlapping-scope actions, binds `action_id`, and persists.
pub fn replace_desktop_shortcut_conflicts(
    action_id: &str,
    new_shortcut: &str,
) -> Result<Vec<String>, KeymapRebindError> {
    let displaced = desktop_keymap().rebind_replacing_conflicts(action_id, new_shortcut)?;
    persist_keymap();
    Ok(displaced)
}

/// Explicitly unbinds `action_id` and persists.
pub fn unbind_desktop_shortcut(action_id: &str) -> Result<(), KeymapRebindError> {
    desktop_keymap().unbind(action_id)?;
    persist_keymap();
    Ok(())
}

/// Restores `action_id` to its default shortcut and persists.
pub fn reset_desktop_shortcut(action_id: &str) -> Result<(), KeymapRebindError> {
    desktop_keymap().reset_action(action_id)?;
    persist_keymap();
    Ok(())
}

/// Restores all desktop shortcuts to defaults and persists.
pub fn reset_all_desktop_shortcuts() {
    desktop_keymap().reset_all();
    persist_keymap();
    notices().notify_info(i18n::t(locale(), "NoticeKeymapResetAll"));
}

/// Marks whether a shortcut-recording input is active (suspends bound commands while recording).
pub fn set_keymap_recording(recording: bool) {
    desktop_keymap().set_recording(recording);
}

/// Reactively returns `true` when shortcut recording is active.
pub fn is_keymap_recording() -> bool {
    desktop_keymap().is_recording()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_core::platform::Os;

    #[test]
    fn matcha_keymap_registry_defaults_exclude_f11_and_bind_reader_actions() {
        let reg = build_matcha_keymap_registry();
        assert_eq!(
            reg.effective_shortcut(actions::WINDOW_FULLSCREEN),
            Some("alt+enter")
        );
        assert_eq!(reg.effective_shortcut(actions::APP_SETTINGS), Some("mod+,"));
        assert_eq!(reg.effective_shortcut(actions::SEARCH_FOCUS), Some("mod+f"));
        assert_eq!(reg.effective_shortcut(actions::APP_REFRESH), Some("mod+r"));
        assert_eq!(
            reg.effective_shortcut(actions::NAVIGATION_BACK),
            Some("alt+left")
        );
        assert_eq!(reg.effective_shortcut(actions::READER_NEXT_PAGE), Some("n"));
        assert_eq!(
            reg.effective_shortcut(actions::READER_PREVIOUS_PAGE),
            Some("p")
        );
        assert_eq!(
            reg.effective_shortcut(actions::READER_TOGGLE_HUD),
            Some("h")
        );
        for action in reg.actions() {
            let eff = reg.effective_shortcut(&action.id).unwrap_or_default();
            assert_ne!(eff, "f11");
        }
    }

    #[test]
    fn matcha_keymap_rejects_f11_detects_conflicts_and_persists_json() {
        let mut reg = build_matcha_keymap_registry();
        assert!(
            reg.rebind(actions::WINDOW_FULLSCREEN, "F11", Os::Windows)
                .is_err()
        );
        assert!(matches!(
            reg.rebind(actions::APP_REFRESH, "ctrl+,", Os::Windows),
            Err(KeymapRebindError::Conflict { .. })
        ));
        let replaced = reg
            .rebind_replacing_conflicts(actions::APP_REFRESH, "ctrl+,", Os::Windows)
            .expect("replace conflict");
        assert_eq!(replaced, vec![actions::APP_SETTINGS.to_owned()]);
        assert_eq!(reg.effective_shortcut(actions::APP_SETTINGS), None);
        assert_eq!(reg.effective_shortcut(actions::APP_REFRESH), Some("ctrl+,"));

        let persisted = reg.to_persisted();
        let json = serde_json::to_string(&persisted).expect("serialize");
        let parsed: PersistedKeymap = serde_json::from_str(&json).expect("deserialize");
        let mut restored = build_matcha_keymap_registry();
        restored.apply_persisted(&parsed, Os::Windows);
        assert_eq!(
            restored.effective_shortcut(actions::APP_REFRESH),
            Some("ctrl+,")
        );
        assert_eq!(restored.effective_shortcut(actions::APP_SETTINGS), None);

        assert!(restored.unbind(actions::APP_REFRESH).is_ok());
        assert_eq!(restored.effective_shortcut(actions::APP_REFRESH), None);
    }
}
