//! Dual-platform Headless UI integration tests for Matcha (`Desktop` + `Android Mobile`).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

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
    i18n::Locale,
    shell,
    store::{self, DetailTransitionFallback, DetailTransitionKind, DiscoverSlot, DiscoverSlots},
};
use nsh_base::theme;
use nsh_core::platform::{Idiom, Os};
use nsh_core::prelude::*;
use nsh_engine::{EngineConfig, Points, Root, Size};
use nsh_testing::Headless;

static TEST_LOCK: Mutex<()> = Mutex::new(());
static PENDING_DB: Mutex<Option<PathBuf>> = Mutex::new(None);
static PENDING_MOBILE: Mutex<bool> = Mutex::new(false);
static PENDING_ALPHA_COVER: Mutex<Option<String>> = Mutex::new(None);
static PENDING_READER_CHAPTERS: Mutex<Vec<ChapterItem>> = Mutex::new(Vec::new());
static LAST_BACK_HANDLED: AtomicBool = AtomicBool::new(false);
static SHEET_ITEM_TRIGGERED: AtomicBool = AtomicBool::new(false);

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(bytes: &[u8]) -> u32 {
    const MOD_ADLER: u32 = 65521;
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in bytes {
        a = (a + byte as u32) % MOD_ADLER;
        b = (b + a) % MOD_ADLER;
    }
    (b << 16) | a
}

fn push_png_chunk(out: &mut Vec<u8>, chunk_type: [u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(&chunk_type);
    out.extend_from_slice(data);
    let mut crc_input = Vec::with_capacity(4 + data.len());
    crc_input.extend_from_slice(&chunk_type);
    crc_input.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
}

fn make_valid_png(rgb: [u8; 3]) -> Vec<u8> {
    let width = 2u32;
    let height = 2u32;
    let mut out = Vec::new();
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    push_png_chunk(&mut out, *b"IHDR", &ihdr);

    let mut raw = Vec::new();
    for _ in 0..height {
        raw.push(0);
        raw.extend(std::iter::repeat_n(rgb, width as usize).flatten());
    }

    let len = raw.len() as u16;
    let mut zlib = Vec::with_capacity(raw.len() + 11);
    zlib.extend_from_slice(&[0x78, 0x01, 0x01]);
    zlib.extend_from_slice(&len.to_le_bytes());
    zlib.extend_from_slice(&(!len).to_le_bytes());
    zlib.extend_from_slice(&raw);
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());
    push_png_chunk(&mut out, *b"IDAT", &zlib);

    push_png_chunk(&mut out, *b"IEND", &[]);
    out
}

#[component]
fn IsolatedMatchaApp() -> impl IntoElement {
    let db_path = PENDING_DB
        .lock()
        .unwrap()
        .take()
        .expect("PENDING_DB must be set");
    let mobile = *PENDING_MOBILE.lock().unwrap();
    let alpha_cover = PENDING_ALPHA_COVER
        .lock()
        .unwrap()
        .take()
        .unwrap_or_default();
    let reader_chapters = std::mem::take(&mut *PENDING_READER_CHAPTERS.lock().unwrap());
    let alpha_cover_fail = alpha_cover.clone();
    let alpha_cover_clear = alpha_cover.clone();
    let alpha_cover_offscreen = alpha_cover.clone();
    let alpha_cover_dup = alpha_cover.clone();
    let alpha_cover_reader = alpha_cover;

    store::init_with_db_path(Some(db_path), false);
    let content = move || {
        let cf = alpha_cover_fail.clone();
        let cc = alpha_cover_clear.clone();
        let co = alpha_cover_offscreen.clone();
        let cd = alpha_cover_dup.clone();
        let cr = alpha_cover_reader.clone();
        let chs = reader_chapters.clone();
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
                                vec![
                                    ActionSheetItem::new("加入书架", || {
                                        SHEET_ITEM_TRIGGERED.store(true, Ordering::SeqCst);
                                    })
                                    .with_tone(ActionSheetTone::Primary),
                                ]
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
            .child(
                view()
                    .test_id("test-open-about")
                    .absolute()
                    .top_0()
                    .left(px(4.0))
                    .w(px(1.0))
                    .h(px(1.0))
                    .on_press(|| store::set_about_open(true)),
            )
            .child(
                view()
                    .test_id("test-fail-alpha-cover")
                    .absolute()
                    .top_0()
                    .left(px(5.0))
                    .w(px(1.0))
                    .h(px(1.0))
                    .on_press(move || store::mark_image_failed(&cf)),
            )
            .child(
                view()
                    .test_id("test-clear-alpha-cover")
                    .absolute()
                    .top_0()
                    .left(px(6.0))
                    .w(px(1.0))
                    .h(px(1.0))
                    .on_press(move || {
                        store::clear_image_failed(&cc);
                        store::set_grid_viewport_metrics(
                            "bookshelf",
                            0.0,
                            900.0,
                            4,
                            240.0,
                            12.0,
                            0.0,
                        );
                    }),
            )
            .child(
                view()
                    .test_id("test-open-offscreen-alpha")
                    .absolute()
                    .top_0()
                    .left(px(7.0))
                    .w(px(1.0))
                    .h(px(1.0))
                    .on_press(move || {
                        store::set_grid_viewport_metrics(
                            "bookshelf",
                            4800.0,
                            600.0,
                            4,
                            240.0,
                            12.0,
                            0.0,
                        );
                        store::open_detail_from_card(
                            WorkSummary {
                                content_type: ContentType::Manga,
                                path_word: "alpha-manga".to_owned(),
                                title: "Alpha Test Manga".to_owned(),
                                cover: co.clone(),
                                authors: vec!["测试作者".to_owned()],
                                popular: 100,
                                status_display: "连载中".to_owned(),
                                last_chapter_name: Some("第 01 话".to_owned()),
                                ..Default::default()
                            },
                            "bookshelf",
                            0,
                            1,
                        );
                    }),
            )
            .child(
                view()
                    .test_id("test-open-dup-card")
                    .absolute()
                    .top_0()
                    .left(px(8.0))
                    .w(px(1.0))
                    .h(px(1.0))
                    .on_press(move || {
                        store::open_detail_from_card(
                            WorkSummary {
                                content_type: ContentType::Manga,
                                path_word: "alpha-manga".to_owned(),
                                title: "Alpha Test Manga".to_owned(),
                                cover: cd.clone(),
                                authors: vec!["测试作者".to_owned()],
                                popular: 100,
                                status_display: "连载中".to_owned(),
                                last_chapter_name: Some("第 01 话".to_owned()),
                                ..Default::default()
                            },
                            "discover",
                            0,
                            2,
                        );
                    }),
            )
            .child(
                view()
                    .test_id("test-open-manga-reader")
                    .absolute()
                    .top_0()
                    .left(px(9.0))
                    .w(px(1.0))
                    .h(px(1.0))
                    .on_press(move || {
                        store::open_manga_reader(
                            "offline-manga".to_owned(),
                            "Offline Reader Manga".to_owned(),
                            cr.clone(),
                            chs.clone(),
                            "ch-1".to_owned(),
                            0,
                        );
                    }),
            )
            .child(
                view()
                    .test_id("test-next-chapter")
                    .absolute()
                    .top_0()
                    .left(px(10.0))
                    .w(px(1.0))
                    .h(px(1.0))
                    .on_press(store::manga_next_chapter),
            )
            .child(
                view()
                    .test_id("test-set-en-us")
                    .absolute()
                    .top_0()
                    .left(px(11.0))
                    .w(px(1.0))
                    .h(px(1.0))
                    .on_press(|| store::set_locale(Locale::EnUs)),
            )
            .child(
                view()
                    .test_id("test-set-zh-cn")
                    .absolute()
                    .top_0()
                    .left(px(12.0))
                    .w(px(1.0))
                    .h(px(1.0))
                    .on_press(|| store::set_locale(Locale::ZhCn)),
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
    let (_guard, _dir, mut app) =
        mount_matcha(Os::Windows, Idiom::Desktop, 1120.0, 1080.0, "Matcha");

    // Both platforms start on Bookshelf with dedicated Last Read banner and Discover CTA when empty.
    assert!(app.screen().shows("本地书架"));
    assert!(app.screen().id("bookshelf-check-updates").is_ok());
    assert!(app.screen().shows("去发现找好书"));
    assert!(app.screen().id("bookshelf-last-read").is_ok());
    assert!(app.screen().shows("最后阅读"));
    assert!(app.screen().shows("最近阅读测试漫画"));
    assert!(app.screen().shows("第 12 话"));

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
    app.press("Network")
        .expect("switch back to Network in English");
    assert!(app.screen().shows("Network Toolbox"));
    assert!(app.screen().shows("Test All Nodes"));
}

#[test]
fn android_compact_shell_floating_dock_segmented_settings_and_back_stack() {
    let (_guard, _dir, mut app) = mount_matcha(Os::Android, Idiom::Phone, 390.0, 844.0, "书架");

    // Default root screen is Bookshelf with Last Read banner; redundant hamburger drawer is gone.
    assert!(app.screen().shows("书架"));
    assert!(app.screen().id("bookshelf-check-updates").is_ok());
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
    assert!(
        app.screen().id("category-filter-button").is_ok(),
        "mobile category screen must expose pure-icon filter trigger"
    );
    assert!(
        !app.screen().shows("筛选条件"),
        "mobile category filter button must be icon-only without visible text label"
    );
    let filter_btn_b = app
        .screen()
        .layout("id:category-filter-button")
        .expect("layout query category-filter-button")
        .expect("category-filter-button bounds")
        .bounds;
    assert!(
        filter_btn_b.size.width.0 <= 34.0 && filter_btn_b.size.height.0 <= 34.0,
        "mobile category filter button should be visually compact, got {:?}",
        filter_btn_b.size
    );
    app.press("id:mobile-bottom-dock >> 发现")
        .expect("return to Discover via bottom dock");
    assert!(app.screen().id("explore-flowing-indicator").is_ok());

    app.press("排行").expect("switch to Rank subtab");
    let day_b = app
        .screen()
        .layout("日榜")
        .expect("layout query Day")
        .expect("Day bounds")
        .bounds;
    let female_b = app
        .screen()
        .layout("女频")
        .expect("layout query Female")
        .expect("Female bounds")
        .bounds;
    assert!(
        female_b.origin.x.0 + female_b.size.width.0 > day_b.origin.x.0 + day_b.size.width.0 + 40.0,
        "expected Male/Female toggle aligned to the right on mobile rank screen, day={day_b:?}, female={female_b:?}"
    );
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

    app.press("存储与缓存")
        .expect("press Storage segment on mobile");
    assert!(app.screen().shows("缓存管理"));

    // Verify top-bar History navigation and real back-stack popping.
    app.press("label:历史").expect("press History icon");
    assert!(app.screen().shows("最近阅读测试漫画"));
    assert!(app.screen().id("history-type-badge").is_ok());
    assert!(!app.screen().shows("漫画"));
    assert!(!app.screen().shows("轻小说"));

    // Verify mobile bottom Action Sheet opens and dismisses via handle_mobile_back().
    app.press("id:test-open-sheet")
        .expect("open mobile action sheet");
    assert!(app.screen().shows("示例作品"));
    assert!(app.screen().shows("加入书架"));

    // Back press closes the action sheet dialog first without leaving History.
    app.back().expect("back press to close sheet");
    assert!(!app.screen().shows("示例作品"));
    assert!(app.screen().shows("最近阅读测试漫画"));

    // Next back presses pop History -> Settings -> Bookshelf -> false (hand off to Android OS).
    app.press("id:test-mobile-back")
        .expect("back press History -> Settings");
    assert!(LAST_BACK_HANDLED.load(Ordering::SeqCst));
    assert!(app.screen().shows("缓存管理"));

    app.press("id:test-mobile-back")
        .expect("back press Settings -> Bookshelf");
    assert!(LAST_BACK_HANDLED.load(Ordering::SeqCst));
    assert!(app.screen().id("bookshelf-check-updates").is_ok());

    app.press("id:test-mobile-back")
        .expect("back press on root Bookshelf");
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
    app.press("label:图片间隔").expect("toggle scroll gap off");
    app.press_key("escape").expect("close quick settings");

    // 2. Switching to cached Chapter 20 in Scroll mode resets page indicator to 1 / 4
    app.press("id:test-switch-ch20").expect("switch to ch-20");
    app.wait_for("1 / 4")
        .expect("page must reset to 1 after chapter switch in scroll mode");
    assert!(app.screen().shows("第 20 话"));

    // 3. Opening chapter picker on Chapter 20 of 25 renders the virtualized picker focused on Chapter 20
    app.press("id:test-open-cp").expect("open chapter picker");
    assert!(app.screen().id("reader-chapter-picker-popup").is_ok());
    assert!(app.screen().shows("第 20 话"));
    app.press_key("escape").expect("close chapter picker");
    app.wait_for_gone("id:reader-chapter-picker-popup", Duration::from_secs(2))
        .expect("chapter picker must dismiss before switching chapter");

    // 4. Scrolling/stepping back to previous chapter lands on its last page (6 / 6),
    //    while top HUD previous-chapter button lands on page 1 (1 / 6)
    app.press("id:test-switch-ch02").expect("switch to ch-02");
    app.wait_for("1 / 4").expect("ch-02 opens at page 1");
    app.press("id:test-prev-ch-end")
        .expect("step back to ch-01 at end");
    app.wait_for("6 / 6")
        .expect("previous chapter transition must land on last page of ch-01");
    assert!(app.screen().shows("第 1 话"));

    app.press("id:test-switch-ch02")
        .expect("switch to ch-02 again");
    app.wait_for("1 / 4").expect("ch-02 opens at page 1 again");
    app.press("id:test-prev-ch-hud")
        .expect("top HUD prev chapter opens at page 1");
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
    app.press("渐进测试漫画 >> nth=0")
        .expect("open Detail preview");
    assert!(app.screen().id("detail-reading-mode-row").is_ok());
    assert!(app.screen().shows("阅读模式"));
    assert!(app.screen().shows("默认"));
    assert!(app.screen().shows("滚动"));
    assert!(app.screen().shows("翻页"));
    assert!(
        app.screen().id("detail-chapters-skeleton").is_ok()
            || app.screen().id("detail-chapters-error").is_ok(),
        "Chapters section must show either loading skeleton or isolated chapter error fallback"
    );

    // Select per-manga reading mode = PageFlip
    app.press("翻页")
        .expect("set per-manga reading mode to PageFlip");

    // Open reader -> verifies automatic PageFlip apply; switching inside reader preserves pref & global default
    app.press("id:test-open-demo-reader")
        .expect("exercise reader mode override");
    assert_eq!(
        *MODE_OPEN_CHECK.lock().unwrap(),
        Some(ReadingMode::PageFlip)
    );
    assert_eq!(
        *MODE_AFTER_CHANGE.lock().unwrap(),
        Some(ReadingMode::Scroll)
    );
    assert_eq!(
        *PREF_AFTER_CHANGE.lock().unwrap(),
        Some(Some(ReadingMode::PageFlip))
    );
    assert_eq!(
        *GLOBAL_AFTER_CHANGE.lock().unwrap(),
        Some(ReadingMode::Scroll)
    );

    // 3. Downloads page keeps grouped rows quiet and exposes Save to Local in batch bar & detail
    app.press("返回").expect("back from Detail");
    app.press("label:下载").expect("open Downloads");
    assert!(!app.screen().shows("保存全部到本地"));
    app.press("id:downloads-more-menu")
        .expect("open Downloads overflow menu");
    app.wait_for("批量管理").expect("overflow menu visible");
    app.press("批量管理").expect("enter batch manage mode");
    assert!(app.screen().shows("保存已选"));
    app.press("完成").expect("exit batch manage mode");
    app.press("渐进测试漫画")
        .expect("drill into downloaded work");
    assert!(app.screen().shows("保存全部到本地"));
    app.press("id:download-task-more")
        .expect("open chapter overflow menu");
    app.wait_for("保存到本地")
        .expect("chapter menu save option");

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
                        progress: if status == DownloadStatus::Completed {
                            10
                        } else {
                            0
                        },
                        total: 10,
                        local_dir: dir.path().to_string_lossy().into_owned(),
                        local_files: Vec::new(),
                        novel_blocks_path: None,
                        total_bytes: if status == DownloadStatus::Completed {
                            2048
                        } else {
                            0
                        },
                        error: (status == DownloadStatus::Failed)
                            .then(|| "模拟下载失败".to_owned()),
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
    assert!(
        app.screen()
            .matches("label:开始阅读")
            .expect("match play icon a11y")
    );

    app.press("id:global-view-mode-toggle")
        .expect("switch bookshelf back to Grid mode");
    assert!(app.screen().shows("书架漫画 01"));

    // 2. Virtualized Downloads grouped list & per-work chapter detail list.
    app.press("label:下载").expect("open Downloads");
    assert!(app.screen().shows("测试下载漫画 A"));
    assert!(app.screen().shows("测试下载轻小说 B"));
    assert!(app.screen().shows("5 项异常"));
    assert!(
        app.screen().id("downloads-detail-filter-bar").is_err(),
        "status filter bar must not appear on the outer grouped download list"
    );

    app.press("id:downloads-more-menu")
        .expect("open Downloads overflow menu");
    app.wait_for("批量管理").expect("overflow menu visible");
    app.press("批量管理").expect("enter Downloads manage mode");
    assert!(app.screen().id("downloads-batch-bar").is_ok());
    app.press("全选")
        .expect("select all visible download groups");
    assert!(app.screen().shows("已选 3"));
    app.press("完成").expect("exit manage mode");
    assert!(app.screen().id("downloads-batch-bar").is_err());

    app.press("测试下载漫画 A")
        .expect("open work download detail");
    assert!(app.screen().id("downloads-detail-filter-bar").is_ok());
    assert!(app.screen().shows("第 01 话 · 10/10"));
    assert!(
        app.screen()
            .matches("id:download-task-more")
            .expect("match task overflow button")
    );

    app.press("失败/已取消")
        .expect("filter detail tasks to Failed");
    assert!(app.screen().shows("第 05 话 · 0/10"));
    assert!(app.screen().shows("模拟下载失败"));
    assert!(!app.screen().shows("第 01 话 · 10/10"));

    drop(app);
    drop(dir);
    drop(guard);
}

#[test]
fn shared_element_x_bidirectional_and_n_i_fallbacks() -> Result<(), String> {
    let guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("matcha-shared-x.redb");
    let cover_dir = dir.path().join("cache");
    std::fs::create_dir_all(&cover_dir).unwrap();
    let cover_alpha = cover_dir.join("alpha-cover.png");
    std::fs::write(&cover_alpha, make_valid_png([220, 40, 40])).unwrap();
    let cover_alpha_str = cover_alpha.to_string_lossy().into_owned();

    {
        let database = db::open_at(&db_path).expect("open db");
        operations::upsert_bookshelf(
            &database,
            &BookshelfItem {
                content_type: ContentType::Manga,
                path_word: "alpha-manga".to_owned(),
                title: "Alpha Test Manga".to_owned(),
                cover: cover_alpha_str.clone(),
                authors: vec!["测试作者".to_owned()],
                status_display: "连载中".to_owned(),
                last_known_chapter_id: Some("ch-1".to_owned()),
                last_known_chapter_name: Some("第 01 话".to_owned()),
                has_update: false,
                added_at: "2026-12-09T00:00:00Z".to_owned(),
            },
        )
        .expect("seed bookshelf item");
    }

    *PENDING_DB.lock().unwrap() = Some(db_path);
    *PENDING_MOBILE.lock().unwrap() = false;
    *PENDING_ALPHA_COVER.lock().unwrap() = Some(cover_alpha_str);
    let tokens = nsh_base::tokens_of(Some(include_str!("../theme.json"))).expect("tokens");
    let mut cfg = EngineConfig::new(Root::of::<IsolatedMatchaApp>().tokens(tokens));
    cfg.viewport = Size::new(Points(1120.0), Points(860.0));
    cfg.environment.os = Os::Windows;
    cfg.environment.idiom = Idiom::Desktop;
    cfg.clock = nsh_core::time::Clock::manual(std::time::SystemTime::now());
    let mut app = Headless::start(cfg).map_err(|e| e.to_string())?;
    app.wait_for("Alpha Test Manga")?;

    // 1. Happy path: cover -> detail -> back SharedElement (`X`)
    app.pause_clock()?;
    app.press("label:Alpha Test Manga")?;
    app.wait_for("id:detail-hero-cover")?;
    app.fast_forward(Duration::from_millis(360))?;
    app.resume_clock()?;

    let enter_tel = store::detail_transition_telemetry();
    assert_eq!(enter_tel.kind, DetailTransitionKind::SharedElement);
    assert_eq!(enter_tel.fallback, DetailTransitionFallback::None);
    assert!(!enter_tel.in_flight);
    assert_eq!(
        enter_tel.shared_key.as_deref(),
        Some("matcha:cover:bookshelf:grid:manga:alpha-manga")
    );

    app.press("返回")?;
    app.wait_for_gone("id:detail-hero-cover", Duration::from_secs(2))?;
    let back_tel = store::detail_transition_telemetry();
    assert_eq!(back_tel.back_kind, DetailTransitionKind::SharedElement);
    assert_eq!(back_tel.back_fallback, DetailTransitionFallback::None);

    // 2. Mid-flight back interruption (<300ms) falls back to `N`
    app.pause_clock()?;
    app.press("label:Alpha Test Manga")?;
    app.wait_for("id:detail-hero-cover")?;
    app.fast_forward(Duration::from_millis(100))?;
    assert!(store::detail_transition_telemetry().in_flight);
    app.press("返回")?;
    app.fast_forward(Duration::from_millis(450))?;
    app.resume_clock()?;
    app.wait_for_gone("id:detail-hero-cover", Duration::from_secs(2))?;
    let intr_tel = store::detail_transition_telemetry();
    assert_eq!(intr_tel.back_kind, DetailTransitionKind::Navigation);
    assert_eq!(
        intr_tel.back_fallback,
        DetailTransitionFallback::Interrupted
    );
    assert!(app.screen().shows("Alpha Test Manga"));

    // 3. Runtime `reduce_motion` -> Instant (`I`), restoring false re-enables `X`
    app.set_environment("enable reduce motion", |env| {
        env.reduce_motion = true;
    })?;
    app.press("label:Alpha Test Manga")?;
    app.wait_for("id:detail-hero-cover")?;
    let rm_tel = store::detail_transition_telemetry();
    assert_eq!(rm_tel.kind, DetailTransitionKind::Instant);
    assert_eq!(rm_tel.fallback, DetailTransitionFallback::ReducedMotion);
    assert_eq!(rm_tel.shared_key, None);
    app.press("返回")?;
    app.wait_for_gone("id:detail-hero-cover", Duration::from_secs(2))?;
    assert_eq!(
        store::detail_transition_telemetry().back_kind,
        DetailTransitionKind::Instant
    );
    app.set_environment("disable reduce motion", |env| {
        env.reduce_motion = false;
    })?;

    // 4. Image failure -> Navigation (`N`)
    app.press("id:test-fail-alpha-cover")?;
    app.press("label:Alpha Test Manga")?;
    app.wait_for("id:detail-hero-cover")?;
    let fail_tel = store::detail_transition_telemetry();
    assert_eq!(fail_tel.kind, DetailTransitionKind::Navigation);
    assert_eq!(fail_tel.fallback, DetailTransitionFallback::ImageFailed);
    assert_eq!(fail_tel.shared_key, None);
    app.press("返回")?;
    app.wait_for_gone("id:detail-hero-cover", Duration::from_secs(2))?;
    app.press("id:test-clear-alpha-cover")?;

    // 5. Duplicate IDs -> Navigation (`N`)
    app.press("id:test-open-dup-card")?;
    app.wait_for("id:detail-hero-cover")?;
    let dup_tel = store::detail_transition_telemetry();
    assert_eq!(dup_tel.kind, DetailTransitionKind::Navigation);
    assert_eq!(dup_tel.fallback, DetailTransitionFallback::DuplicateId);
    assert_eq!(dup_tel.shared_key, None);
    app.press("返回")?;
    app.wait_for_gone("id:detail-hero-cover", Duration::from_secs(2))?;

    // 6. Offscreen source -> Navigation (`N`)
    app.press("id:test-open-offscreen-alpha")?;
    app.wait_for("id:detail-hero-cover")?;
    let off_tel = store::detail_transition_telemetry();
    assert_eq!(off_tel.kind, DetailTransitionKind::Navigation);
    assert_eq!(off_tel.fallback, DetailTransitionFallback::SourceOffscreen);
    assert_eq!(off_tel.shared_key, None);

    drop(app);
    drop(dir);
    drop(guard);
    Ok(())
}

#[test]
fn mochi_reader_image_hooks_chapter_cancel_priority_and_background_trim() -> Result<(), String> {
    let guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("matcha-mochi-hooks.redb");

    let mut ch1_files = Vec::new();
    for p in 1..=4 {
        let path = dir.path().join(format!("ch1-{p}.png"));
        std::fs::write(&path, make_valid_png([40 * p as u8, 120, 200])).unwrap();
        ch1_files.push(path.to_string_lossy().into_owned());
    }
    let mut ch2_files = Vec::new();
    for p in 1..=2 {
        let path = dir.path().join(format!("ch2-{p}.png"));
        std::fs::write(&path, make_valid_png([200, 40 * p as u8, 100])).unwrap();
        ch2_files.push(path.to_string_lossy().into_owned());
    }

    {
        let database = db::open_at(&db_path).expect("open db");
        let mut s = operations::get_settings(&database).expect("get settings");
        s.reading_mode = ReadingMode::Scroll;
        operations::save_settings(&database, &s).expect("save settings");

        for (cid, cname, files) in [
            ("ch-1", "第 01 话", ch1_files),
            ("ch-2", "第 02 话", ch2_files),
        ] {
            let total = files.len();
            operations::upsert_download(
                &database,
                &DownloadTask {
                    id: DownloadTask::task_key(ContentType::Manga, "offline-manga", cid),
                    content_type: ContentType::Manga,
                    path_word: "offline-manga".to_owned(),
                    work_title: "Offline Reader Manga".to_owned(),
                    work_cover: String::new(),
                    chapter_id: cid.to_owned(),
                    chapter_name: cname.to_owned(),
                    status: DownloadStatus::Completed,
                    progress: total,
                    total,
                    local_dir: dir.path().to_string_lossy().into_owned(),
                    local_files: files,
                    novel_blocks_path: None,
                    total_bytes: 2048,
                    error: None,
                    created_at: "2026-12-09T00:00:00Z".to_owned(),
                    updated_at: "2026-12-09T00:00:00Z".to_owned(),
                },
            )
            .expect("seed download chapter");
        }
    }

    *PENDING_DB.lock().unwrap() = Some(db_path);
    *PENDING_MOBILE.lock().unwrap() = false;
    *PENDING_READER_CHAPTERS.lock().unwrap() = vec![
        ChapterItem {
            id: "ch-1".to_owned(),
            name: "第 01 话".to_owned(),
            index: 0,
            size: 4,
            ..Default::default()
        },
        ChapterItem {
            id: "ch-2".to_owned(),
            name: "第 02 话".to_owned(),
            index: 1,
            size: 2,
            ..Default::default()
        },
    ];
    let tokens = nsh_base::tokens_of(Some(include_str!("../theme.json"))).expect("tokens");
    let mut cfg = EngineConfig::new(Root::of::<IsolatedMatchaApp>().tokens(tokens));
    cfg.viewport = Size::new(Points(1024.0), Points(768.0));
    cfg.environment.os = Os::Windows;
    cfg.environment.idiom = Idiom::Desktop;
    let mut app = Headless::start(cfg).map_err(|e| e.to_string())?;
    app.wait_for("本地书架")?;

    app.press("id:test-open-manga-reader")?;
    app.wait_for("1 / 4")?;
    app.press_key("n")?;
    app.wait_for("2 / 4")?;
    let s1 = store::reader_hook_stats();
    // Reading the mount notification is not a chapter switch; count stays unchanged.
    assert!(s1.prioritize_calls >= 1);
    assert!(!s1.last_prioritized_indices.is_empty());
    assert!(!s1.prefetch_paused);

    // Chapter switch advances ChapterRequestGate epoch
    app.press("id:test-next-chapter")?;
    app.wait_for("1 / 2")?;
    let s2 = store::reader_hook_stats();
    assert!(s2.chapter_gate_epoch > s1.chapter_gate_epoch);
    assert!(s2.chapter_change_count > s1.chapter_change_count);

    // Lifecycle::Background pauses prefetch and trims image cache
    app.set_environment("lifecycle background", |env| {
        env.lifecycle = nsh_core::platform::Lifecycle::Background;
    })?;
    let s3 = store::reader_hook_stats();
    assert!(s3.prefetch_paused);
    assert!(s3.prefetch_pause_events >= 1);
    assert!(s3.background_trims >= 1);

    // Returning to Active resumes prefetch
    app.set_environment("lifecycle active", |env| {
        env.lifecycle = nsh_core::platform::Lifecycle::Active;
    })?;
    assert!(!store::reader_hook_stats().prefetch_paused);

    drop(app);
    drop(dir);
    drop(guard);
    Ok(())
}

#[test]
fn desktop_keymap_ime_safety_modal_isolation_reader_actions_and_settings_rebind()
-> Result<(), String> {
    let guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("matcha-keymap.redb");

    let mut ch1_files = Vec::new();
    for p in 1..=4 {
        let path = dir.path().join(format!("km-ch1-{p}.png"));
        std::fs::write(&path, make_valid_png([20 * p as u8, 180, 90])).unwrap();
        ch1_files.push(path.to_string_lossy().into_owned());
    }
    {
        let database = db::open_at(&db_path).expect("open db");
        let mut s = operations::get_settings(&database).expect("get settings");
        s.reading_mode = ReadingMode::Scroll;
        operations::save_settings(&database, &s).expect("save settings");
        operations::upsert_download(
            &database,
            &DownloadTask {
                id: DownloadTask::task_key(ContentType::Manga, "offline-manga", "ch-1"),
                content_type: ContentType::Manga,
                path_word: "offline-manga".to_owned(),
                work_title: "Offline Reader Manga".to_owned(),
                work_cover: String::new(),
                chapter_id: "ch-1".to_owned(),
                chapter_name: "第 01 话".to_owned(),
                status: DownloadStatus::Completed,
                progress: 4,
                total: 4,
                local_dir: dir.path().to_string_lossy().into_owned(),
                local_files: ch1_files,
                novel_blocks_path: None,
                total_bytes: 2048,
                error: None,
                created_at: "2026-12-09T00:00:00Z".to_owned(),
                updated_at: "2026-12-09T00:00:00Z".to_owned(),
            },
        )
        .expect("seed download");
    }

    *PENDING_DB.lock().unwrap() = Some(db_path);
    *PENDING_MOBILE.lock().unwrap() = false;
    *PENDING_READER_CHAPTERS.lock().unwrap() = vec![ChapterItem {
        id: "ch-1".to_owned(),
        name: "第 01 话".to_owned(),
        index: 0,
        size: 4,
        ..Default::default()
    }];

    let tokens = nsh_base::tokens_of(Some(include_str!("../theme.json"))).expect("tokens");
    let mut cfg = EngineConfig::new(Root::of::<IsolatedMatchaApp>().tokens(tokens));
    cfg.viewport = Size::new(Points(1120.0), Points(900.0));
    cfg.environment.os = Os::Windows;
    cfg.environment.idiom = Idiom::Desktop;
    let mut app = Headless::start(cfg).map_err(|e| e.to_string())?;
    app.wait_for("本地书架")?;

    // 1. Modal isolation: About modal blocks `ctrl+,`
    app.press("id:test-open-about")?;
    app.wait_for("版本更新")?;
    app.press_key("ctrl+,")?;
    assert!(!app.screen().shows("设置与网络工具箱"));
    app.press_key("escape")?;
    app.wait_for_gone("版本更新", Duration::from_secs(2))?;

    // 2. `ctrl+,` opens Settings -> switch to Appearance & Keymap -> verify Alt+Enter and NO F11
    app.press_key("ctrl+,")?;
    app.wait_for("设置与网络工具箱")?;
    app.press("外观与通用")?;
    app.wait_for("应用内快捷键 (Keymap)")?;
    assert!(app.screen().shows("Alt") && app.screen().shows("Enter"));

    // Toggle recording mode on/off via keycap recorder pill (`Bento` ISSUE-004)
    app.press("id:keymap-row-window.fullscreen >> label:Alt+Enter")?;
    app.wait_for("请按下快捷键，Esc 取消")?;
    app.press("id:keymap-row-window.fullscreen >> label:Alt+Enter")?;
    app.wait_for_gone("请按下快捷键，Esc 取消", Duration::from_secs(2))?;
    assert!(app.screen().shows("应用内快捷键 (Keymap)"));

    // Explicit UI unbind via clear icon (`清除快捷键`), then Reset all restores defaults
    app.press("id:keymap-row-app.refresh >> label:清除快捷键")?;
    app.wait_for("未设置")?;

    // Reset all opens confirm dialog; confirming restores defaults (`Ctrl+R`)
    app.press("恢复全部默认")?;
    app.wait_for("恢复默认快捷键")?;
    app.press("恢复全部默认 >> nth=0")?;
    app.wait_for_gone("未设置", Duration::from_secs(2))?;

    // 3. IME safety on search input (`ctrl+f` focuses search, `compose` & typing stay in input)
    app.press_key("ctrl+f")?;
    app.wait_for("id:desktop-search-input")?;
    app.compose("id:desktop-search-input", "漫")?;
    app.type_text("id:desktop-search-input", "Test")?;
    assert!(app.screen().shows("应用内快捷键 (Keymap)"));
    app.press_key("escape")?;
    app.press("label:书架")?;
    app.wait_for("本地书架")?;

    // 4. Reader scoped shortcuts (`n`, `p`, `h`)
    app.press("id:test-open-manga-reader")?;
    app.wait_for("1 / 4")?;
    app.press_key("n")?;
    app.wait_for("2 / 4")?;
    app.press_key("p")?;
    app.wait_for("1 / 4")?;
    app.press_key("h")?;
    app.wait_for_gone("返回", Duration::from_secs(2))?;
    app.press_key("h")?;
    app.wait_for("返回")?;

    drop(app);
    drop(dir);
    drop(guard);
    Ok(())
}

#[test]
fn android_orientation_soft_keyboard_runtime_reduce_motion_and_long_copy() -> Result<(), String> {
    let guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("matcha-android-edge.redb");
    {
        let database = db::open_at(&db_path).expect("open db");
        operations::upsert_bookshelf(
            &database,
            &BookshelfItem {
                content_type: ContentType::Manga,
                path_word: "long-copy".to_owned(),
                title: "A Very Long Manga Title Designed To Stress Ellipsis And Multi Line Wrapping Across Compact Android Portrait And Landscape Viewports 1234567890".to_owned(),
                cover: String::new(),
                authors: vec!["VeryLongAuthorNameWithoutBreaks_ABCDEFGHIJKLMNOPQRSTUVWXYZ".to_owned()],
                status_display: "连载中".to_owned(),
                last_known_chapter_id: Some("ch-999".to_owned()),
                last_known_chapter_name: Some("第 999 话 超长副标题测试内容不会溢出或遮挡按钮".to_owned()),
                has_update: true,
                added_at: "2026-12-09T00:00:00Z".to_owned(),
            },
        )
        .expect("seed long copy item");
    }

    *PENDING_DB.lock().unwrap() = Some(db_path);
    *PENDING_MOBILE.lock().unwrap() = true;
    let tokens = nsh_base::tokens_of(Some(include_str!("../theme.json"))).expect("tokens");
    let mut cfg = EngineConfig::new(Root::of::<IsolatedMatchaApp>().tokens(tokens));
    cfg.viewport = Size::new(Points(390.0), Points(844.0));
    cfg.environment.os = Os::Android;
    cfg.environment.idiom = Idiom::Phone;
    let mut app = Headless::start(cfg).map_err(|e| e.to_string())?;
    app.wait_for("书架")?;

    const LONG_TITLE: &str = "A Very Long Manga Title Designed To Stress Ellipsis And Multi Line Wrapping Across Compact Android Portrait And Landscape Viewports 1234567890";
    // Soft keyboard / IME search interaction + toggle close + back stack
    app.press("label:搜索")?;
    app.wait_for("label:搜索漫画或轻小说...")?;
    app.compose("label:搜索漫画或轻小说...", "轻小说")?;
    app.type_text("label:搜索漫画或轻小说...", "ZzSearchToken")?;
    app.wait_for(LONG_TITLE)?;
    app.press("label:清空搜索")?;
    app.press_key("escape")?;
    app.press("label:搜索")?;
    assert!(!app.screen().shows("ZzSearchToken"));

    app.press("id:mobile-bottom-dock >> 下载")?;
    app.wait_for("暂无下载任务")?;
    app.press("id:test-mobile-back")?;
    assert!(LAST_BACK_HANDLED.load(Ordering::SeqCst));
    app.wait_for(LONG_TITLE)?;

    // Portrait (compact) -> Landscape (expanded adaptive sidebar) -> Portrait (compact dock restored)
    assert!(app.screen().id("mobile-bottom-dock").is_ok());
    app.set_viewport(Size::new(Points(844.0), Points(390.0)))?;
    app.wait_for("分类")?;
    assert!(app.screen().shows("排行"));
    app.set_viewport(Size::new(Points(390.0), Points(844.0)))?;
    app.wait_for("书架")?;
    assert!(app.screen().id("mobile-bottom-dock").is_ok());

    // Runtime reduce_motion toggle while navigating & switching locales for long copy
    app.set_environment("mobile reduce_motion on", |env| {
        env.reduce_motion = true;
    })?;
    app.press("id:test-set-en-us")?;
    app.wait_for("Bookshelf")?;
    assert!(app.screen().shows(LONG_TITLE));

    app.set_environment("mobile reduce_motion off", |env| {
        env.reduce_motion = false;
    })?;
    app.press("id:test-set-zh-cn")?;
    app.wait_for("书架")?;

    drop(app);
    drop(dir);
    drop(guard);
    Ok(())
}

#[test]
fn mobile_cards_use_long_press_instead_of_more_button() -> Result<(), String> {
    let guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("matcha-long-press.redb");
    let cover = dir.path().join("lp-cover.png");
    std::fs::write(&cover, make_valid_png([30, 120, 200])).unwrap();
    {
        let database = db::open_at(&db_path).expect("open db");
        operations::upsert_bookshelf(
            &database,
            &BookshelfItem {
                content_type: ContentType::Manga,
                path_word: "long-press-manga".to_owned(),
                title: "长按测试漫画".to_owned(),
                cover: cover.to_string_lossy().into_owned(),
                authors: vec!["测试作者".to_owned()],
                status_display: "连载中".to_owned(),
                last_known_chapter_id: Some("ch-1".to_owned()),
                last_known_chapter_name: Some("第 01 话".to_owned()),
                has_update: false,
                added_at: "2026-12-09T00:00:00Z".to_owned(),
            },
        )
        .expect("seed bookshelf item");
    }

    *PENDING_DB.lock().unwrap() = Some(db_path);
    *PENDING_MOBILE.lock().unwrap() = true;
    let tokens = nsh_base::tokens_of(Some(include_str!("../theme.json"))).expect("tokens");
    let mut cfg = EngineConfig::new(Root::of::<IsolatedMatchaApp>().tokens(tokens));
    cfg.viewport = Size::new(Points(390.0), Points(844.0));
    cfg.environment.os = Os::Android;
    cfg.environment.idiom = Idiom::Phone;
    let mut app = Headless::start(cfg).map_err(|e| e.to_string())?;
    app.wait_for("长按测试漫画")?;

    // The `...` trigger is gone, so the title column owns the full card width.
    assert!(app.screen().id("card-touch-action-btn").is_err());

    // Long press opens the action sheet without entering Detail.
    app.long_press("id:card-press-region")?;
    app.wait_for("移出书架")?;
    assert!(app.screen().id("detail-screen").is_err());

    app.press("取消")?;
    app.wait_for_gone("移出书架", Duration::from_secs(2))?;

    // Short press still opens Detail.
    app.press("id:card-press-region")?;
    app.wait_for("id:detail-hero-cover")?;

    drop(app);
    drop(dir);
    drop(guard);
    Ok(())
}

#[test]
fn mobile_downloads_hides_dock_in_batch_mode_and_moves_filters_to_detail() -> Result<(), String> {
    let guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("matcha-mobile-dl.redb");
    {
        let database = db::open_at(&db_path).expect("open db");
        for (cid, status) in [
            ("ch-1", DownloadStatus::Completed),
            ("ch-2", DownloadStatus::Failed),
        ] {
            operations::upsert_download(
                &database,
                &DownloadTask {
                    id: DownloadTask::task_key(ContentType::Manga, "mob-dl-work", cid),
                    content_type: ContentType::Manga,
                    path_word: "mob-dl-work".to_owned(),
                    work_title: "移动端下载作品".to_owned(),
                    work_cover: String::new(),
                    chapter_id: cid.to_owned(),
                    chapter_name: format!("第 {cid}"),
                    status,
                    progress: if status == DownloadStatus::Completed {
                        5
                    } else {
                        0
                    },
                    total: 5,
                    local_dir: dir.path().to_string_lossy().into_owned(),
                    local_files: Vec::new(),
                    novel_blocks_path: None,
                    total_bytes: if status == DownloadStatus::Completed {
                        1024
                    } else {
                        0
                    },
                    error: (status == DownloadStatus::Failed).then(|| "failed".to_owned()),
                    created_at: format!("2026-12-09T00:0{}:00Z", if cid == "ch-1" { 1 } else { 2 }),
                    updated_at: "2026-12-09T00:02:00Z".to_owned(),
                },
            )
            .expect("seed download task");
        }
    }

    *PENDING_DB.lock().unwrap() = Some(db_path);
    *PENDING_MOBILE.lock().unwrap() = true;
    let tokens = nsh_base::tokens_of(Some(include_str!("../theme.json"))).expect("tokens");
    let mut cfg = EngineConfig::new(Root::of::<IsolatedMatchaApp>().tokens(tokens));
    cfg.viewport = Size::new(Points(390.0), Points(844.0));
    cfg.environment.os = Os::Android;
    cfg.environment.idiom = Idiom::Phone;
    let mut app = Headless::start(cfg).map_err(|e| e.to_string())?;
    app.wait_for("id:mobile-bottom-dock")?;

    app.press("id:mobile-bottom-dock >> 下载")?;
    app.wait_for("移动端下载作品")?;

    // Outer grouped list must NOT show status filter chips.
    assert!(app.screen().id("downloads-detail-filter-bar").is_err());
    assert!(app.screen().id("mobile-bottom-dock").is_ok());

    // Enter batch manage mode -> floating dock MUST hide so batch bar is unobstructed.
    app.press("id:downloads-more-menu")?;
    app.wait_for("批量管理")?;
    app.press("批量管理")?;
    app.wait_for("id:downloads-batch-bar")?;
    assert!(
        app.screen().id("mobile-bottom-dock").is_err(),
        "floating bottom dock must be hidden during downloads batch manage mode"
    );

    // Exit batch manage mode -> floating dock returns.
    app.press("完成")?;
    app.wait_for_gone("id:downloads-batch-bar", Duration::from_secs(2))?;
    assert!(app.screen().id("mobile-bottom-dock").is_ok());

    // Drill into work detail -> status filter bar appears.
    app.press("移动端下载作品")?;
    app.wait_for("id:downloads-detail-filter-bar")?;
    app.wait_for("失败/已取消")?;

    drop(app);
    drop(dir);
    drop(guard);
    Ok(())
}

#[test]
fn reader_chapter_change_hook_advances_gate_without_mount_skip_workaround() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let hooks = store::reader_image_hooks();
    let notify = hooks.on_chapter_change.as_ref().expect("chapter hook");
    let before = store::reader_hook_stats();

    // Mochi v2.3.0 suppresses initial-mount firing upstream, so every callback
    // delivered to Matcha's hook is a real chapter switch that advances the gate.
    notify(1);
    let after_switch = store::reader_hook_stats();
    assert!(after_switch.chapter_gate_epoch > before.chapter_gate_epoch);
    assert!(after_switch.chapter_change_count > before.chapter_change_count);
}

#[test]
fn view_mode_toggle_separates_shared_element_keys_and_list_card_renders_cleanly()
-> Result<(), String> {
    let guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("matcha-view-mode.redb");
    let cover_dir = dir.path().join("cache");
    std::fs::create_dir_all(&cover_dir).unwrap();
    let cover_alpha = cover_dir.join("alpha-cover.png");
    std::fs::write(&cover_alpha, make_valid_png([40, 180, 120])).unwrap();
    let cover_alpha_str = cover_alpha.to_string_lossy().into_owned();

    {
        let database = db::open_at(&db_path).expect("open db");
        operations::upsert_bookshelf(
            &database,
            &BookshelfItem {
                content_type: ContentType::Novel,
                path_word: "alpha-novel".to_owned(),
                title: "为美好的世界献上祝福！".to_owned(),
                cover: cover_alpha_str.clone(),
                authors: vec!["晓夏目".to_owned()],
                status_display: "已完结".to_owned(),
                last_known_chapter_id: Some("ch-1".to_owned()),
                last_known_chapter_name: Some("短篇集 绕道而行".to_owned()),
                has_update: false,
                added_at: "2026-12-14T04:37:00Z".to_owned(),
            },
        )
        .expect("seed bookshelf item");
    }

    *PENDING_DB.lock().unwrap() = Some(db_path);
    *PENDING_MOBILE.lock().unwrap() = true;
    *PENDING_ALPHA_COVER.lock().unwrap() = Some(cover_alpha_str);
    let tokens = nsh_base::tokens_of(Some(include_str!("../theme.json"))).expect("tokens");
    let mut cfg = EngineConfig::new(Root::of::<IsolatedMatchaApp>().tokens(tokens));
    cfg.viewport = Size::new(Points(360.0), Points(800.0));
    cfg.environment.os = Os::Android;
    cfg.environment.idiom = Idiom::Phone;
    let mut app = Headless::start(cfg).map_err(|e| e.to_string())?;
    app.wait_for("为美好的世界献上祝福！")?;

    // Grid and List use distinct shared-element key namespaces so toggling view mode never
    // triggers partial cover morph animations only for previously mounted items.
    let grid_key = store::shared_cover_key_for_mode(
        "bookshelf",
        nsh_app_matcha::db::models::WorkViewMode::Grid,
        ContentType::Novel,
        "alpha-novel",
    );
    let list_key = store::shared_cover_key_for_mode(
        "bookshelf",
        nsh_app_matcha::db::models::WorkViewMode::List,
        ContentType::Novel,
        "alpha-novel",
    );
    assert_ne!(grid_key, list_key);
    assert_eq!(grid_key, "matcha:cover:bookshelf:grid:novel:alpha-novel");
    assert_eq!(list_key, "matcha:cover:bookshelf:list:novel:alpha-novel");

    // Toggle to List mode via the top-bar button and verify metadata + status badge + play icon render.
    app.press("id:global-view-mode-toggle")?;
    app.wait_for("已完结")?;
    assert!(app.screen().shows("晓夏目"));
    assert!(app.screen().matches("label:开始阅读")?);
    assert!(app.screen().shows("短篇集 绕道而行"));

    // Opening Detail from List mode uses the `list` shared-element key cleanly.
    app.press("id:card-press-region")?;
    app.wait_for("id:detail-hero-cover")?;
    let list_tel = store::detail_transition_telemetry();
    assert_eq!(list_tel.kind, DetailTransitionKind::SharedElement);
    assert_eq!(
        list_tel.shared_key.as_deref(),
        Some("matcha:cover:bookshelf:list:novel:alpha-novel")
    );

    drop(app);
    drop(dir);
    drop(guard);
    Ok(())
}

#[test]
fn settings_about_motion_pref_search_history_and_narrow_detail_overflow() -> Result<(), String> {
    let guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("matcha-issues-reg.redb");
    let long_author = "SuperLongUnspacedAuthorNameForNarrowViewportOverflowCheck_1234567890";
    let long_brief =
        "第一段非常长的作品简介用于测试详情页简介默认三行折叠以及点击展开按钮后的布局过渡效果；"
            .repeat(4);

    {
        let database = db::open_at(&db_path).expect("open db");
        let meta = db::models::CachedWorkMeta {
            detail: db::models::WorkDetail {
                content_type: ContentType::Manga,
                path_word: "narrow-edge".to_owned(),
                title: "Narrow Overflow Test Manga".to_owned(),
                cover: String::new(),
                brief: long_brief,
                authors: vec![db::models::TagItem {
                    name: long_author.to_owned(),
                    path_word: String::new(),
                    count: 0,
                }],
                status_display: "连载中".to_owned(),
                ..Default::default()
            },
            default_group: "default".to_owned(),
            chapters: vec![ChapterItem {
                id: "ch-1".to_owned(),
                name: "第 01 话".to_owned(),
                index: 0,
                size: 4,
                ..Default::default()
            }],
            cached_at: "2026-12-18T00:00:00Z".to_owned(),
        };
        operations::upsert_shelf_meta(&database, &meta).expect("seed shelf meta");
        operations::upsert_bookshelf(
            &database,
            &BookshelfItem {
                content_type: ContentType::Manga,
                path_word: "narrow-edge".to_owned(),
                title: "Narrow Overflow Test Manga".to_owned(),
                cover: String::new(),
                authors: vec![long_author.to_owned()],
                status_display: "连载中".to_owned(),
                last_known_chapter_id: Some("ch-1".to_owned()),
                last_known_chapter_name: Some("第 01 话".to_owned()),
                has_update: false,
                added_at: "2026-12-18T00:00:00Z".to_owned(),
            },
        )
        .expect("seed bookshelf");
    }

    *PENDING_DB.lock().unwrap() = Some(db_path.clone());
    *PENDING_MOBILE.lock().unwrap() = true;
    let tokens = nsh_base::tokens_of(Some(include_str!("../theme.json"))).expect("tokens");
    let mut cfg = EngineConfig::new(Root::of::<IsolatedMatchaApp>().tokens(tokens));
    cfg.viewport = Size::new(Points(360.0), Points(780.0));
    cfg.environment.os = Os::Android;
    cfg.environment.idiom = Idiom::Phone;
    let mut app = Headless::start(cfg).map_err(|e| e.to_string())?;
    app.wait_for("Narrow Overflow Test Manga")?;

    // 1. ISSUE-014 & PLAN-002: Narrow 360dp mobile Detail with long author & collapsible brief
    assert!(!app.screen().shows("2 列") && !app.screen().shows("3 列"));
    app.press("label:Narrow Overflow Test Manga")?;
    app.wait_for("id:detail-hero-cover")?;
    app.wait_for("展开简介")?;
    app.press("展开简介")?;
    app.wait_for("收起简介")?;
    // Verify `更多操作` bottom sheet renders body content (not blank) and controls are clickable.
    app.press("label:更多操作")?;
    app.wait_for("选择章节下载")?;
    app.press("选择章节下载")?;
    app.wait_for_gone("选择章节下载", Duration::from_secs(2))?;
    // Offline test runs can emit a top-anchored DNS error toast over the Back button.
    if app.screen().matches("label:关闭提示")? {
        app.press("label:关闭提示")?;
        app.wait_for_gone("label:关闭提示", Duration::from_secs(2))?;
    }
    app.press("返回")?;
    app.wait_for_gone("id:detail-hero-cover", Duration::from_secs(2))?;

    // 2. ISSUE-012: About lives in Settings About tab (not mobile top bar); MotionPreference & System Accent work
    app.press("label:设置")?;
    app.wait_for("外观与通用")?;
    assert!(app.screen().shows("关于"));
    app.press("关于")?;
    app.wait_for("检测更新")?;
    app.press("外观与通用")?;
    app.wait_for("动效偏好")?;
    app.wait_for("卡片大小")?;
    assert!(app.screen().shows("触感震动反馈"));
    app.press("大")?;
    app.press("label:触感震动反馈")?;
    app.press("减弱动效")?;
    app.press("id:accent-chip-system")?;
    app.press("跟随系统")?;

    // 3. ISSUE-013: Search history persistence, display, and confirm-gated clear
    app.press("label:搜索")?;
    app.type_text("label:搜索漫画或轻小说...", "SpiceAndWolf")?;
    app.press_key("enter")?;
    app.wait_for("id:search-history-bar")?;
    assert!(app.screen().shows("SpiceAndWolf"));
    app.press("清空历史")?;
    app.wait_for("清空搜索历史")?;
    app.press("清空历史 >> nth=0")?;
    app.wait_for_gone("id:search-history-bar", Duration::from_secs(2))?;

    drop(app);
    {
        let database = db::open_at(&db_path).expect("reopen db");
        let saved = operations::get_settings(&database).expect("read saved settings");
        assert_eq!(saved.accent_color, "system");
        assert_eq!(saved.card_size, bento::responsive::CardSize::Large);
        assert!(saved.haptics_enabled);
    }
    drop(dir);
    drop(guard);
    Ok(())
}

#[test]
fn android_tablet_detail_sidebar_clears_status_bar() -> Result<(), String> {
    let guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("matcha-tablet-inset.redb");
    {
        let database = db::open_at(&db_path).expect("open db");
        operations::upsert_bookshelf(
            &database,
            &BookshelfItem {
                content_type: ContentType::Manga,
                path_word: "tablet-inset-manga".to_owned(),
                title: "Tablet Inset Manga".to_owned(),
                cover: String::new(),
                authors: vec!["Author".to_owned()],
                status_display: "连载中".to_owned(),
                last_known_chapter_id: Some("ch-1".to_owned()),
                last_known_chapter_name: Some("第 01 话".to_owned()),
                has_update: false,
                added_at: "2026-12-27T00:00:00Z".to_owned(),
            },
        )
        .expect("seed bookshelf");
    }

    *PENDING_DB.lock().unwrap() = Some(db_path);
    *PENDING_MOBILE.lock().unwrap() = true;
    let tokens = nsh_base::tokens_of(Some(include_str!("../theme.json"))).expect("tokens");
    let mut cfg = EngineConfig::new(Root::of::<IsolatedMatchaApp>().tokens(tokens));
    cfg.viewport = Size::new(Points(1024.0), Points(768.0));
    cfg.environment.os = Os::Android;
    cfg.environment.idiom = Idiom::Pad;
    cfg.environment.safe_area.top = Points(48.0);
    cfg.environment.safe_area.bottom = Points(24.0);
    cfg.environment.safe_area.left = Points(20.0);
    let mut app = Headless::start(cfg).map_err(|e| e.to_string())?;
    app.wait_for("Tablet Inset Manga")?;

    let shelf_before = app
        .screen()
        .layout("label:书架")?
        .expect("sidebar Bookshelf button layout")
        .bounds;
    assert!(
        shelf_before.origin.y.0 >= 60.0,
        "sidebar should clear mobile top bar on Bookshelf, got y={}",
        shelf_before.origin.y.0
    );

    app.press("label:Tablet Inset Manga")?;
    app.wait_for("id:detail-screen")?;

    let shelf_detail = app
        .screen()
        .layout("label:书架")?
        .expect("sidebar Bookshelf button layout on Detail")
        .bounds;
    assert!(
        shelf_detail.origin.y.0 >= 60.0,
        "sidebar should clear status bar (48pt) + 12pt padding on Detail, got y={}",
        shelf_detail.origin.y.0
    );
    assert!(
        shelf_detail.origin.x.0 >= 20.0,
        "sidebar should clear left safe area (20pt) on Detail, got x={}",
        shelf_detail.origin.x.0
    );
    let settings_detail = app
        .screen()
        .layout("label:设置")?
        .expect("sidebar Settings button layout on Detail")
        .bounds;
    assert!(
        settings_detail.origin.y.0 + settings_detail.size.height.0 <= 768.0 - 24.0 + 0.5,
        "sidebar bottom item should clear bottom safe area (24pt), got bottom={}",
        settings_detail.origin.y.0 + settings_detail.size.height.0
    );

    app.press("返回")?;
    app.wait_for_gone("id:detail-screen", Duration::from_secs(2))?;
    let shelf_after = app
        .screen()
        .layout("label:书架")?
        .expect("sidebar Bookshelf button layout after back")
        .bounds;
    assert!(
        shelf_after.origin.y.0 >= shelf_before.origin.y.0 - 0.5,
        "sidebar should sit back below mobile top bar after leaving Detail, before={} after={}",
        shelf_before.origin.y.0,
        shelf_after.origin.y.0
    );

    drop(app);
    drop(dir);
    drop(guard);
    Ok(())
}
