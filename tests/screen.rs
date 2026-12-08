//! Dual-platform Headless UI integration tests for Matcha (`Desktop` + `Android Mobile`).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

use bento::ui::{ActionSheetItem, ActionSheetTone};
use nsh_app_matcha::db::{self, models::{ContentType, HistoryItem}, operations};
use nsh_app_matcha::{shell, store};
use nsh_base::theme;
use nsh_core::platform::{Idiom, Os};
use nsh_core::prelude::*;
use nsh_engine::{EngineConfig, Points, Root, Size};
use nsh_testing::Headless;

static TEST_LOCK: Mutex<()> = Mutex::new(());
static PENDING_DB: Mutex<Option<PathBuf>> = Mutex::new(None);
static PENDING_MOBILE: Mutex<bool> = Mutex::new(false);
static LAST_BACK_HANDLED: AtomicBool = AtomicBool::new(false);
static SHEET_ITEM_TRIGGERED: AtomicBool = AtomicBool::new(false);

#[component]
fn IsolatedMatchaApp() -> impl IntoElement {
    let db_path = PENDING_DB
        .lock()
        .unwrap()
        .take()
        .expect("PENDING_DB must be set");
    let mobile = *PENDING_MOBILE.lock().unwrap();
    store::init_with_db_path(Some(db_path), false);
    let content = || {
        view()
            .flex_1()
            .relative()
            .bg(move || theme().background)
            .text_color(move || theme().foreground)
            .child(shell::screen())
            // Test-only harness triggers running on the real UI thread
            .child(
                view()
                    .test_id("test-open-sheet")
                    .absolute()
                    .top_0()
                    .left_0()
                    .w(px(1.0))
                    .h(px(1.0))
                    .on_press(|| {
                        store::open_action_sheet(
                            "示例作品",
                            Some(SharedString::from("作者名")),
                            || {
                                vec![ActionSheetItem::new("加入书架", || {
                                    SHEET_ITEM_TRIGGERED.store(true, Ordering::SeqCst);
                                })
                                .with_tone(ActionSheetTone::Primary)]
                            },
                        );
                    }),
            )
            .child(
                view()
                    .test_id("test-mobile-back")
                    .absolute()
                    .top_0()
                    .left(px(2.0))
                    .w(px(1.0))
                    .h(px(1.0))
                    .on_press(|| {
                        let handled = store::handle_mobile_back();
                        LAST_BACK_HANDLED.store(handled, Ordering::SeqCst);
                    }),
            )
    };
    if mobile {
        content().into_element()
    } else {
        bento::shell::desktop_window("Matcha", 960.0, 640.0, 48.0, content).into_element()
    }
}

fn mount_matcha(
    os: Os,
    idiom: Idiom,
    width: f32,
    height: f32,
    wait_label: &str,
) -> (MutexGuard<'static, ()>, tempfile::TempDir, Headless) {
    let guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("matcha-test.redb");
    {
        let database = db::open_at(&db_path).expect("open test db");
        operations::upsert_history(
            &database,
            &HistoryItem {
                content_type: ContentType::Manga,
                path_word: "demo-manga".to_owned(),
                title: "最近阅读测试漫画".to_owned(),
                cover: String::new(),
                chapter_id: "ch-12".to_owned(),
                chapter_name: "第 12 话".to_owned(),
                position: 3,
                updated_at: "2026-12-08T12:00:00Z".to_owned(),
            },
        )
        .expect("seed history");
    }
    *PENDING_DB.lock().unwrap() = Some(db_path);
    *PENDING_MOBILE.lock().unwrap() = matches!(os, Os::Android | Os::Ios);
    LAST_BACK_HANDLED.store(false, Ordering::SeqCst);
    SHEET_ITEM_TRIGGERED.store(false, Ordering::SeqCst);
    let tokens = nsh_base::tokens_of(Some(include_str!("../theme.json"))).expect("tokens");
    let mut cfg = EngineConfig::new(Root::of::<IsolatedMatchaApp>().tokens(tokens));
    cfg.viewport = Size::new(Points(width), Points(height));
    cfg.environment.os = os;
    cfg.environment.idiom = idiom;
    let mut app = Headless::start(cfg).expect("headless start");
    app.wait_for(wait_label).expect("wait for initial screen");
    (guard, dir, app)
}

#[test]
fn desktop_bookshelf_default_sidebar_and_segmented_settings() {
    let (_guard, _dir, mut app) = mount_matcha(Os::Windows, Idiom::Desktop, 1120.0, 1080.0, "Matcha");

    // Both platforms start on Bookshelf with dedicated Last Read banner and Discover CTA when empty.
    assert!(app.screen().shows("本地书架"));
    assert!(app.screen().shows("检查追更"));
    assert!(app.screen().shows("去发现找好书"));
    assert!(app.screen().id("bookshelf-last-read").is_ok());
    assert!(app.screen().shows("最后阅读"));
    assert!(app.screen().shows("最近阅读测试漫画"));
    assert!(app.screen().shows("第 12 话"));
    assert!(app.screen().shows("继续阅读"));

    // Sidebar lists all top-level routes with Bookshelf first.
    assert!(app.screen().shows("书架"));
    assert!(app.screen().shows("发现"));
    assert!(app.screen().shows("分类"));
    assert!(app.screen().shows("排行"));
    assert!(app.screen().shows("下载"));
    assert!(app.screen().shows("历史"));
    assert!(app.screen().shows("设置"));

    // Navigate via empty-state CTA to Discover.
    app.press("去发现找好书").expect("press Explore CTA");
    assert!(app.screen().shows("发现"));

    // Navigate to History.
    app.press("label:历史").expect("press History");
    assert!(app.screen().shows("阅读历史"));

    // Navigate to segmented Settings and exercise all 3 subsections.
    app.press("label:设置").expect("press Settings");
    assert!(app.screen().shows("网络工具箱"));
    assert!(app.screen().shows("一键节点测速"));

    app.press("存储与缓存").expect("switch to Storage tab");
    assert!(app.screen().shows("缓存管理"));
    assert!(app.screen().shows("一键清空全部缓存"));

    app.press("外观与通用").expect("switch to Appearance tab");
    assert!(app.screen().shows("界面与语言"));

    app.press("English").expect("switch to English");
    assert!(app.screen().shows("Storage & Cache"));
    app.press("Network").expect("switch back to Network in English");
    assert!(app.screen().shows("Network Toolbox"));
    assert!(app.screen().shows("Test All Nodes"));
}

#[test]
fn android_compact_shell_floating_dock_segmented_settings_and_back_stack() {
    let (_guard, _dir, mut app) = mount_matcha(Os::Android, Idiom::Phone, 390.0, 844.0, "书架");

    // Default root screen is Bookshelf with Last Read banner; redundant hamburger drawer is gone.
    assert!(app.screen().shows("书架"));
    assert!(app.screen().shows("检查追更"));
    assert!(app.screen().shows("去发现找好书"));
    assert!(app.screen().id("bookshelf-last-read").is_ok());
    assert!(app.screen().shows("最后阅读"));
    assert!(app.screen().shows("最近阅读测试漫画"));
    assert!(!app.screen().shows("Menu"));

    // Floating 4-Tab dock is mounted.
    assert!(app.screen().id("mobile-bottom-dock").is_ok());

    // Switch to Discover via dock — shows Explore underline subtabs with single flowing indicator.
    app.press("发现").expect("press Discover dock item");
    assert!(app.screen().id("explore-flowing-indicator").is_ok());
    assert!(app.screen().shows("分类"));
    assert!(app.screen().shows("排行"));
    assert!(app.screen().shows("漫画"));
    assert!(app.screen().shows("轻小说"));

    // Switch to Downloads via dock.
    app.press("下载").expect("press Downloads dock item");
    assert!(app.screen().shows("暂无下载任务"));

    // Switch to Settings via dock and verify all 3 segmented sections.
    app.press("设置").expect("press Settings dock item");
    assert!(app.screen().shows("网络"));
    assert!(app.screen().shows("存储与缓存"));
    assert!(app.screen().shows("外观与通用"));
    assert!(app.screen().shows("一键节点测速"));

    app.press("存储与缓存").expect("press Storage segment on mobile");
    assert!(app.screen().shows("缓存管理"));

    // Verify top-bar History navigation and real back-stack popping.
    app.press("label:History").expect("press History icon");
    assert!(app.screen().shows("最近阅读测试漫画"));

    // Verify mobile bottom Action Sheet opens and dismisses via handle_mobile_back().
    app.press("id:test-open-sheet").expect("open mobile action sheet");
    assert!(app.screen().shows("示例作品"));
    assert!(app.screen().shows("加入书架"));

    // Back press closes the action sheet first without leaving History.
    app.press("id:test-mobile-back").expect("back press to close sheet");
    assert!(LAST_BACK_HANDLED.load(Ordering::SeqCst));
    assert!(!app.screen().shows("示例作品"));
    assert!(app.screen().shows("最近阅读测试漫画"));

    // Next back presses pop History -> Settings -> Bookshelf -> false (hand off to Android OS).
    app.press("id:test-mobile-back").expect("back press History -> Settings");
    assert!(LAST_BACK_HANDLED.load(Ordering::SeqCst));
    assert!(app.screen().shows("缓存管理"));

    app.press("id:test-mobile-back").expect("back press Settings -> Bookshelf");
    assert!(LAST_BACK_HANDLED.load(Ordering::SeqCst));
    assert!(app.screen().shows("检查追更"));

    app.press("id:test-mobile-back").expect("back press on root Bookshelf");
    assert!(
        !LAST_BACK_HANDLED.load(Ordering::SeqCst),
        "Root Bookshelf back press must return false to OS"
    );
}
