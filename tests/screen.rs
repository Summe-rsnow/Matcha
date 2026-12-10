//! Dual-platform Headless UI integration tests for Matcha (`Desktop` + `Android Mobile`).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

use bento::ui::{ActionSheetItem, ActionSheetTone};
use nsh_app_matcha::db::{
    self,
    models::{
        BookshelfItem, ChapterItem, ContentType, DownloadStatus, DownloadTask, HistoryItem,
        ReadingMode, WorkSummary,
    },
    operations,
};
use nsh_app_matcha::{
    shell,
    store::{self, DiscoverSlot, DiscoverSlots},
};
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

    // Navigate to History: shows corner type badge on cover instead of text pill.
    app.press("label:历史").expect("press History");
    assert!(app.screen().shows("阅读历史"));
    assert!(app.screen().id("history-type-badge").is_ok());
    assert!(!app.screen().shows("漫画"));
    assert!(!app.screen().shows("轻小说"));

    // Navigate to segmented Settings and exercise all 3 subsections.
    app.press("label:设置").expect("press Settings");
    assert!(app.screen().shows("网络工具箱"));
    assert!(app.screen().shows("一键节点测速"));

    app.press("存储与缓存").expect("switch to Storage tab");
    assert!(app.screen().shows("缓存管理"));
    assert!(app.screen().shows("清空缓存"));
    assert!(app.screen().shows("刷新缓存状态"));
    assert!(!app.screen().shows("重建书架封面"));

    app.press("外观与通用").expect("switch to Appearance tab");
    assert!(app.screen().shows("界面与语言"));
    assert!(app.screen().shows("樱花粉"));
    app.press("樱花粉").expect("select Sakura accent preset");

    app.press("English").expect("switch to English");
    assert!(app.screen().shows("Sakura"));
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

    // Switch to Discover via dock — shows Explore underline subtabs, concentric switcher & refresh icon.
    app.press("发现").expect("press Discover dock item");
    assert!(app.screen().id("explore-flowing-indicator").is_ok());
    assert!(app.screen().id("content-type-switcher").is_ok());
    assert!(app.screen().id("mobile-discover-refresh").is_ok());
    assert!(app.screen().shows("分类"));
    assert!(app.screen().shows("排行"));
    assert!(app.screen().shows("漫画"));
    assert!(app.screen().shows("轻小说"));

    // Switching to Category then tapping bottom dock Discover returns cleanly to Discover;
    // switching to Rank then tapping the top Explore Discover subtab also returns to Discover.
    app.press("分类").expect("switch to Category subtab");
    app.press("id:mobile-bottom-dock >> 发现")
        .expect("return to Discover via bottom dock");
    assert!(app.screen().id("explore-flowing-indicator").is_ok());

    app.press("排行").expect("switch to Rank subtab");
    app.press("发现 >> nth=0")
        .expect("return to Discover via Explore subtab");
    assert!(app.screen().id("explore-flowing-indicator").is_ok());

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
    assert!(app.screen().id("history-type-badge").is_ok());
    assert!(!app.screen().shows("漫画"));
    assert!(!app.screen().shows("轻小说"));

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

#[test]
fn manga_scroll_reader_gap_toggle_chapter_switch_page_reset_and_picker_focus() {
    let guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("matcha-reader-test.redb");

    // Create tiny local image files so chapters open synchronously offline in Scroll mode
    let img_a = dir.path().join("p1.png");
    let img_b = dir.path().join("p2.png");
    std::fs::write(&img_a, b"fake-png-a").unwrap();
    std::fs::write(&img_b, b"fake-png-b").unwrap();
    let pages_ch1: Vec<String> = (0..6)
        .map(|i| {
            if i % 2 == 0 {
                img_a.to_string_lossy().into_owned()
            } else {
                img_b.to_string_lossy().into_owned()
            }
        })
        .collect();
    let pages_ch20: Vec<String> = (0..4)
        .map(|i| {
            if i % 2 == 0 {
                img_b.to_string_lossy().into_owned()
            } else {
                img_a.to_string_lossy().into_owned()
            }
        })
        .collect();

    {
        let database = db::open_at(&db_path).expect("open reader test db");
        for (cid, name, files) in [
            ("ch-01", "第 1 话", pages_ch1),
            ("ch-02", "第 2 话", pages_ch20.clone()),
            ("ch-20", "第 20 话", pages_ch20),
        ] {
            let total = files.len();
            operations::upsert_download(
                &database,
                &DownloadTask {
                    id: DownloadTask::task_key(ContentType::Manga, "demo-scroll", cid),
                    content_type: ContentType::Manga,
                    path_word: "demo-scroll".to_owned(),
                    work_title: "测试条漫".to_owned(),
                    work_cover: String::new(),
                    chapter_id: cid.to_owned(),
                    chapter_name: name.to_owned(),
                    status: DownloadStatus::Completed,
                    progress: total,
                    total,
                    local_dir: dir.path().to_string_lossy().into_owned(),
                    local_files: files,
                    novel_blocks_path: None,
                    total_bytes: 128,
                    error: None,
                    created_at: "2026-12-09T00:00:00Z".to_owned(),
                    updated_at: "2026-12-09T00:00:00Z".to_owned(),
                },
            )
            .expect("seed download");
        }
    }

    #[component]
    fn ReaderHarnessApp() -> impl IntoElement {
        let db_path = PENDING_DB
            .lock()
            .unwrap()
            .take()
            .expect("PENDING_DB must be set");
        store::init_with_db_path(Some(db_path), false);
        store::set_reading_mode(ReadingMode::Scroll);
        let chapters: Vec<ChapterItem> = (1..=25)
            .map(|i| ChapterItem {
                id: format!("ch-{i:02}"),
                name: format!("第 {i} 话"),
                index: i,
                size: 6,
                group_path_word: "default".to_owned(),
                prev_id: None,
                next_id: None,
                updated_at: String::new(),
            })
            .collect();
        store::open_manga_reader(
            "demo-scroll".to_owned(),
            "测试条漫".to_owned(),
            String::new(),
            chapters,
            "ch-01".to_owned(),
            4,
        );
        view()
            .flex_1()
            .relative()
            .bg(move || theme().background)
            .text_color(move || theme().foreground)
            .child(shell::screen())
            .child(
                view()
                    .test_id("test-switch-ch20")
                    .absolute()
                    .top_0()
                    .left_0()
                    .w(px(1.0))
                    .h(px(1.0))
                    .on_press(|| store::switch_manga_chapter("ch-20".to_owned())),
            )
            .child(
                view()
                    .test_id("test-toggle-gap")
                    .absolute()
                    .top_0()
                    .left(px(2.0))
                    .w(px(1.0))
                    .h(px(1.0))
                    .on_press(|| {
                        let cur = store::settings().manga_scroll_gap;
                        store::set_manga_scroll_gap(!cur);
                    }),
            )
            .child(
                view()
                    .test_id("test-open-cp")
                    .absolute()
                    .top_0()
                    .left(px(4.0))
                    .w(px(1.0))
                    .h(px(1.0))
                    .on_press(|| store::set_reader_cp_open(true)),
            )
            .child(
                view()
                    .test_id("test-open-qs")
                    .absolute()
                    .top_0()
                    .left(px(6.0))
                    .w(px(1.0))
                    .h(px(1.0))
                    .on_press(|| store::set_reader_qs_open(true)),
            )
            .child(
                view()
                    .test_id("test-switch-ch02")
                    .absolute()
                    .top_0()
                    .left(px(8.0))
                    .w(px(1.0))
                    .h(px(1.0))
                    .on_press(|| store::switch_manga_chapter("ch-02".to_owned())),
            )
            .child(
                view()
                    .test_id("test-prev-ch-end")
                    .absolute()
                    .top_0()
                    .left(px(10.0))
                    .w(px(1.0))
                    .h(px(1.0))
                    .on_press(store::manga_prev_chapter_at_end),
            )
            .child(
                view()
                    .test_id("test-prev-ch-hud")
                    .absolute()
                    .top_0()
                    .left(px(12.0))
                    .w(px(1.0))
                    .h(px(1.0))
                    .on_press(store::manga_prev_chapter),
            )
    }

    *PENDING_DB.lock().unwrap() = Some(db_path);
    let tokens = nsh_base::tokens_of(Some(include_str!("../theme.json"))).expect("tokens");
    let mut cfg = EngineConfig::new(Root::of::<ReaderHarnessApp>().tokens(tokens));
    cfg.viewport = Size::new(Points(390.0), Points(844.0));
    cfg.environment.os = Os::Android;
    cfg.environment.idiom = Idiom::Phone;
    let mut app = Headless::start(cfg).expect("start reader harness");
    app.wait_for("5 / 6").expect("starts at page 5 of ch-01");

    // 1. Scroll gap setting defaults to enabled and is exposed in Quick Settings
    app.press("id:test-open-qs").expect("open quick settings");
    assert!(app.screen().shows("图片间隔"));
    app.press("id:test-toggle-gap").expect("toggle scroll gap off");

    // 2. Switching to cached Chapter 20 in Scroll mode resets page indicator to 1 / 4
    app.press("id:test-switch-ch20").expect("switch to ch-20");
    app.wait_for("1 / 4").expect("page must reset to 1 after chapter switch in scroll mode");
    assert!(app.screen().shows("第 20 话"));

    // 3. Opening chapter picker on Chapter 20 of 25 renders the virtualized picker focused on Chapter 20
    app.press("id:test-open-cp").expect("open chapter picker");
    assert!(app.screen().id("reader-chapter-picker-popup").is_ok());
    assert!(app.screen().shows("第 20 话"));

    // 4. Scrolling/stepping back to previous chapter lands on its last page (6 / 6),
    //    while top HUD previous-chapter button lands on page 1 (1 / 6)
    app.press("id:test-switch-ch02").expect("switch to ch-02");
    app.wait_for("1 / 4").expect("ch-02 opens at page 1");
    app.press("id:test-prev-ch-end").expect("step back to ch-01 at end");
    app.wait_for("6 / 6")
        .expect("previous chapter transition must land on last page of ch-01");
    assert!(app.screen().shows("第 1 话"));

    app.press("id:test-switch-ch02").expect("switch to ch-02 again");
    app.wait_for("1 / 4").expect("ch-02 opens at page 1 again");
    app.press("id:test-prev-ch-hud").expect("top HUD prev chapter opens at page 1");
    app.wait_for("1 / 6")
        .expect("top HUD previous-chapter button must land on page 1 of ch-01");

    drop(app);
    drop(dir);
    drop(guard);
}

#[test]
fn progressive_skeletons_error_retry_per_manga_reading_mode_and_download_export() {
    let guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("matcha-v132-test.redb");

    let img_a = dir.path().join("001.png");
    std::fs::write(&img_a, b"fake-png").unwrap();

    {
        let database = db::open_at(&db_path).expect("open v132 test db");
        operations::upsert_download(
            &database,
            &DownloadTask {
                id: DownloadTask::task_key(ContentType::Manga, "demo-work", "ch-1"),
                content_type: ContentType::Manga,
                path_word: "demo-work".to_owned(),
                work_title: "渐进测试漫画".to_owned(),
                work_cover: String::new(),
                chapter_id: "ch-1".to_owned(),
                chapter_name: "第 1 话".to_owned(),
                status: DownloadStatus::Completed,
                progress: 1,
                total: 1,
                local_dir: dir.path().to_string_lossy().into_owned(),
                local_files: vec![img_a.to_string_lossy().into_owned()],
                novel_blocks_path: None,
                total_bytes: 64,
                error: None,
                created_at: "2026-12-09T00:00:00Z".to_owned(),
                updated_at: "2026-12-09T00:00:00Z".to_owned(),
            },
        )
        .expect("seed completed download");
    }

    static MODE_OPEN_CHECK: Mutex<Option<ReadingMode>> = Mutex::new(None);
    static MODE_AFTER_CHANGE: Mutex<Option<ReadingMode>> = Mutex::new(None);
    static PREF_AFTER_CHANGE: Mutex<Option<Option<ReadingMode>>> = Mutex::new(None);
    static GLOBAL_AFTER_CHANGE: Mutex<Option<ReadingMode>> = Mutex::new(None);

    #[component]
    fn V132HarnessApp() -> impl IntoElement {
        let db_path = PENDING_DB
            .lock()
            .unwrap()
            .take()
            .expect("PENDING_DB must be set");
        store::init_with_db_path(Some(db_path), false);
        store::set_reading_mode(ReadingMode::Scroll);
        store::seed_discover_slots(DiscoverSlots {
            banners: DiscoverSlot::Ready(vec![WorkSummary {
                content_type: ContentType::Manga,
                path_word: "demo-work".to_owned(),
                title: "渐进测试漫画".to_owned(),
                cover: String::new(),
                brief: "用于测试首屏渐进与单部阅读模式".to_owned(),
                authors: vec!["测试作者".to_owned()],
                status_display: "连载中".to_owned(),
                ..Default::default()
            }]),
            recs: DiscoverSlot::Ready(vec![WorkSummary {
                content_type: ContentType::Manga,
                path_word: "demo-work".to_owned(),
                title: "渐进测试漫画".to_owned(),
                cover: String::new(),
                authors: vec!["测试作者".to_owned()],
                ..Default::default()
            }]),
            newest: DiscoverSlot::Loading,
            popular: DiscoverSlot::Error("模拟区块加载失败".to_owned()),
            ..Default::default()
        });

        bento::shell::desktop_window("Matcha", 960.0, 640.0, 48.0, || {
            view()
                .flex_1()
                .relative()
                .bg(move || theme().background)
                .text_color(move || theme().foreground)
                .child(shell::screen())
                .child(
                    view()
                        .test_id("test-open-demo-reader")
                        .absolute()
                        .top_0()
                        .left_0()
                        .w(px(1.0))
                        .h(px(1.0))
                        .on_press(|| {
                            let chs = vec![ChapterItem {
                                id: "ch-1".to_owned(),
                                name: "第 1 话".to_owned(),
                                index: 1,
                                size: 1,
                                group_path_word: "default".to_owned(),
                                prev_id: None,
                                next_id: None,
                                updated_at: String::new(),
                            }];
                            store::open_manga_reader(
                                "demo-work".to_owned(),
                                "渐进测试漫画".to_owned(),
                                String::new(),
                                chs,
                                "ch-1".to_owned(),
                                0,
                            );
                            *MODE_OPEN_CHECK.lock().unwrap() =
                                Some(untracked(store::reader_reading_mode));
                            // Changing reading mode inside reader must NOT alter per-manga pref or global default
                            store::set_reader_reading_mode(ReadingMode::Scroll);
                            *MODE_AFTER_CHANGE.lock().unwrap() =
                                Some(untracked(store::reader_reading_mode));
                            *PREF_AFTER_CHANGE.lock().unwrap() =
                                Some(untracked(|| store::manga_reading_mode_pref("demo-work")));
                            *GLOBAL_AFTER_CHANGE.lock().unwrap() =
                                Some(untracked(store::settings).reading_mode);
                            store::go_back_from_reader();
                        }),
                )
        })
    }

    *PENDING_DB.lock().unwrap() = Some(db_path);
    let tokens = nsh_base::tokens_of(Some(include_str!("../theme.json"))).expect("tokens");
    let mut cfg = EngineConfig::new(Root::of::<V132HarnessApp>().tokens(tokens));
    cfg.viewport = Size::new(Points(1120.0), Points(1000.0));
    cfg.environment.os = Os::Windows;
    cfg.environment.idiom = Idiom::Desktop;
    let mut app = Headless::start(cfg).expect("start v132 harness");
    app.wait_for("本地书架").expect("initial shelf");

    // 1. Discover renders ready slot + skeleton slot + isolated error retry simultaneously
    app.press("label:发现").expect("open Discover");
    assert!(app.screen().shows("渐进测试漫画"));
    assert!(app.screen().id("work-grid-skeleton").is_ok());
    assert!(app.screen().id("discover-section-error").is_ok());
    assert!(app.screen().shows("模拟区块加载失败"));
    assert!(app.screen().shows("重试此区块"));

    // 2. Clicking work card opens Detail instantly with preview hero, chapter skeleton, and reading mode picker
    app.press("渐进测试漫画 >> nth=0").expect("open Detail preview");
    assert!(app.screen().id("detail-reading-mode-row").is_ok());
    assert!(app.screen().shows("阅读模式"));
    assert!(app.screen().shows("默认"));
    assert!(app.screen().shows("条漫滚动"));
    assert!(app.screen().shows("翻页"));
    assert!(
        app.screen().id("detail-chapters-skeleton").is_ok()
            || app.screen().id("detail-chapters-error").is_ok(),
        "Chapters section must show either loading skeleton or isolated chapter error fallback"
    );

    // Select per-manga reading mode = PageFlip
    app.press("翻页").expect("set per-manga reading mode to PageFlip");

    // Open reader -> verifies automatic PageFlip apply; switching inside reader preserves pref & global default
    app.press("id:test-open-demo-reader")
        .expect("exercise reader mode override");
    assert_eq!(*MODE_OPEN_CHECK.lock().unwrap(), Some(ReadingMode::PageFlip));
    assert_eq!(*MODE_AFTER_CHANGE.lock().unwrap(), Some(ReadingMode::Scroll));
    assert_eq!(
        *PREF_AFTER_CHANGE.lock().unwrap(),
        Some(Some(ReadingMode::PageFlip))
    );
    assert_eq!(
        *GLOBAL_AFTER_CHANGE.lock().unwrap(),
        Some(ReadingMode::Scroll)
    );

    // 3. Downloads page exposes all 3 Save to Local actions
    app.press("返回").expect("back from Detail");
    app.press("label:下载").expect("open Downloads");
    assert!(app.screen().shows("保存全部到本地"));
    app.press("批量管理").expect("enter batch manage mode");
    assert!(app.screen().shows("保存已选"));
    app.press("完成").expect("exit batch manage mode");
    app.press("渐进测试漫画").expect("drill into downloaded work");
    assert!(app.screen().shows("保存到本地"));

    drop(app);
    drop(dir);
    drop(guard);
}

#[test]
fn virtualized_bookshelf_and_downloads_handle_large_lists_and_filters() {
    let guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("matcha-virtual-test.redb");

    {
        let database = db::open_at(&db_path).expect("open virtual test db");
        for i in 1..=30 {
            operations::upsert_bookshelf(
                &database,
                &BookshelfItem {
                    content_type: ContentType::Manga,
                    path_word: format!("manga-{i:02}"),
                    title: format!("书架漫画 {i:02}"),
                    cover: String::new(),
                    authors: vec![format!("漫画作者 {i:02}")],
                    status_display: "连载中".to_owned(),
                    last_known_chapter_id: Some(format!("ch-{i:02}")),
                    last_known_chapter_name: Some(format!("第 {i:02} 话")),
                    has_update: i == 1,
                    added_at: format!("2026-12-09T00:{:02}:00Z", i % 60),
                },
            )
            .expect("seed shelf manga");
        }
        for i in 1..=25 {
            operations::upsert_bookshelf(
                &database,
                &BookshelfItem {
                    content_type: ContentType::Novel,
                    path_word: format!("novel-{i:02}"),
                    title: format!("书架轻小说 {i:02}"),
                    cover: String::new(),
                    authors: vec![format!("小说作者 {i:02}")],
                    status_display: "已完结".to_owned(),
                    last_known_chapter_id: Some(format!("vol-{i:02}")),
                    last_known_chapter_name: Some(format!("第 {i:02} 卷")),
                    has_update: false,
                    added_at: format!("2026-12-08T00:{:02}:00Z", i % 60),
                },
            )
            .expect("seed shelf novel");
        }

        for (pw, title, ct, count) in [
            ("dl-work-a", "测试下载漫画 A", ContentType::Manga, 25usize),
            ("dl-work-b", "测试下载轻小说 B", ContentType::Novel, 20usize),
            ("dl-work-c", "测试下载漫画 C", ContentType::Manga, 15usize),
        ] {
            for i in 1..=count {
                let cid = format!("ch-{i:02}");
                let status = if i % 5 == 0 {
                    DownloadStatus::Failed
                } else {
                    DownloadStatus::Completed
                };
                operations::upsert_download(
                    &database,
                    &DownloadTask {
                        id: DownloadTask::task_key(ct, pw, &cid),
                        content_type: ct,
                        path_word: pw.to_owned(),
                        work_title: title.to_owned(),
                        work_cover: String::new(),
                        chapter_id: cid,
                        chapter_name: format!("第 {i:02} 话"),
                        status,
                        progress: if status == DownloadStatus::Completed { 10 } else { 0 },
                        total: 10,
                        local_dir: dir.path().to_string_lossy().into_owned(),
                        local_files: Vec::new(),
                        novel_blocks_path: None,
                        total_bytes: if status == DownloadStatus::Completed { 2048 } else { 0 },
                        error: (status == DownloadStatus::Failed).then(|| "模拟下载失败".to_owned()),
                        created_at: format!("2026-12-09T00:{i:02}:00Z"),
                        updated_at: format!("2026-12-09T00:{i:02}:00Z"),
                    },
                )
                .expect("seed download task");
            }
        }
    }

    *PENDING_DB.lock().unwrap() = Some(db_path);
    *PENDING_MOBILE.lock().unwrap() = false;
    let tokens = nsh_base::tokens_of(Some(include_str!("../theme.json"))).expect("tokens");
    let mut cfg = EngineConfig::new(Root::of::<IsolatedMatchaApp>().tokens(tokens));
    cfg.viewport = Size::new(Points(1120.0), Points(960.0));
    cfg.environment.os = Os::Windows;
    cfg.environment.idiom = Idiom::Desktop;
    let mut app = Headless::start(cfg).expect("start virtualized harness");
    app.wait_for("本地书架").expect("bookshelf ready");

    // 1. Virtualized Bookshelf Grid renders seeded items & supports filtering + Grid/List toggling.
    assert!(app.screen().shows("书架漫画 01"));
    assert!(app.screen().shows("有更新"));

    app.press("轻小说").expect("filter bookshelf to Novel");
    assert!(app.screen().shows("书架轻小说 25"));
    assert!(!app.screen().shows("书架漫画 01"));

    app.press("漫画").expect("filter bookshelf to Manga");
    assert!(app.screen().shows("书架漫画 01"));
    assert!(!app.screen().shows("书架轻小说 01"));

    app.press("全部").expect("reset bookshelf filter to All");
    app.press("id:global-view-mode-toggle")
        .expect("switch bookshelf to virtualized List mode");
    assert!(app.screen().shows("书架漫画 01"));
    assert!(app.screen().shows("开始阅读"));

    app.press("id:global-view-mode-toggle")
        .expect("switch bookshelf back to Grid mode");
    assert!(app.screen().shows("书架漫画 01"));

    // 2. Virtualized Downloads grouped list & per-work chapter detail list.
    app.press("label:下载").expect("open Downloads");
    assert!(app.screen().shows("测试下载漫画 A"));
    assert!(app.screen().shows("测试下载轻小说 B"));

    app.press("批量管理").expect("enter Downloads manage mode");
    app.press("全选").expect("select all visible download groups");
    assert!(app.screen().shows("3"));
    app.press("取消全选").expect("clear selection");
    app.press("完成").expect("exit manage mode");

    app.press("测试下载漫画 A").expect("open work download detail");
    assert!(app.screen().shows("第 01 话 · 10/10"));
    assert!(app.screen().shows("离线阅读"));

    app.press("失败/已取消").expect("filter detail tasks to Failed");
    assert!(app.screen().shows("第 05 话 · 0/10"));
    assert!(app.screen().shows("模拟下载失败"));
    assert!(!app.screen().shows("第 01 话 · 10/10"));

    drop(app);
    drop(dir);
    drop(guard);
}
