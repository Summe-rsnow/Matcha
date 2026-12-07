//! Headless UI integration tests for Matcha using `nsh_testing::Headless`.

use std::path::PathBuf;
use std::sync::Mutex;

use nsh_app_matcha::{shell, store};
use nsh_base::theme;
use nsh_core::platform::{Idiom, Os};
use nsh_core::prelude::*;
use nsh_engine::{EngineConfig, Points, Root, Size};
use nsh_testing::Headless;

static TEST_LOCK: Mutex<()> = Mutex::new(());
static PENDING_DB: Mutex<Option<PathBuf>> = Mutex::new(None);

#[component]
fn IsolatedMatchaApp() -> impl IntoElement {
    let db_path = PENDING_DB
        .lock()
        .unwrap()
        .take()
        .expect("PENDING_DB must be set");
    store::init_with_db_path(Some(db_path), false);
    bento::shell::desktop_window("Matcha", 960.0, 640.0, 48.0, || {
        view()
            .flex_1()
            .bg(move || theme().background)
            .text_color(move || theme().foreground)
            .child(shell::screen())
    })
}

fn mount_matcha() -> (tempfile::TempDir, Headless) {
    let _guard = TEST_LOCK.lock().unwrap();
    let dir = tempfile::tempdir().expect("tempdir");
    *PENDING_DB.lock().unwrap() = Some(dir.path().join("matcha-test.redb"));
    let tokens = nsh_base::tokens_of(Some(include_str!("../theme.json"))).expect("tokens");
    let mut cfg = EngineConfig::new(Root::of::<IsolatedMatchaApp>().tokens(tokens));
    cfg.viewport = Size::new(Points(1120.0), Points(1080.0));
    cfg.environment.os = Os::Windows;
    cfg.environment.idiom = Idiom::Desktop;
    let mut app = Headless::start(cfg).expect("headless start");
    app.wait_for("Matcha").expect("wait for Matcha");
    (dir, app)
}

#[test]
fn shell_sidebar_navigation_and_settings_toolbox() {
    let (_dir, mut app) = mount_matcha();

    assert!(app.screen().shows("发现"));
    assert!(app.screen().shows("分类"));
    assert!(app.screen().shows("排行"));
    assert!(app.screen().shows("书架"));
    assert!(app.screen().shows("历史"));
    assert!(app.screen().shows("设置"));

    app.press("label:书架").expect("press Bookshelf");
    assert!(app.screen().shows("本地书架"));
    assert!(app.screen().shows("检查追更"));

    app.press("label:历史").expect("press History");
    assert!(app.screen().shows("阅读历史"));

    app.press("label:设置").expect("press Settings");
    assert!(app.screen().shows("网络工具箱"));
    assert!(app.screen().shows("一键节点测速"));

    app.press("English").expect("switch to English");
    assert!(app.screen().shows("Network Toolbox"));
    assert!(app.screen().shows("Test All Nodes"));
}
