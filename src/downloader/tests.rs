use std::path::Path;

use bento::sanitize_filename_segment;

use crate::db::models::{AppSettings, ContentType, DownloadStatus, DownloadTask};

use super::export::{delete_task_files, export_tasks_to_dir};
use super::is_transient_network_error;
use super::tasks::write_file_atomic;

#[test]
fn sanitize_strips_illegal_path_chars() {
    assert_eq!(
        sanitize_filename_segment("第1话: 测试/标题?*"),
        "第1话_ 测试_标题__"
    );
    assert_eq!(sanitize_filename_segment("   ...   "), "untitled");
    assert_eq!(sanitize_filename_segment("CON"), "_CON");
}

#[test]
fn export_tasks_copies_manga_and_novel_preserving_mango_layout() {
    let src_tmp = tempfile::tempdir().unwrap();
    let dest_tmp = tempfile::tempdir().unwrap();

    // Seed a downloaded manga chapter + cover
    let manga_work = src_tmp.path().join("测试漫画");
    let manga_ch = manga_work.join("第1话");
    std::fs::create_dir_all(&manga_ch).unwrap();
    std::fs::write(manga_work.join("cover.jpg"), b"cover-img").unwrap();
    let p1 = manga_ch.join("001.jpg");
    let p2 = manga_ch.join("002.webp");
    std::fs::write(&p1, b"page-1").unwrap();
    std::fs::write(&p2, b"page-2").unwrap();

    let manga_task = DownloadTask {
        id: DownloadTask::task_key(ContentType::Manga, "test-manga", "ch-1"),
        content_type: ContentType::Manga,
        path_word: "test-manga".to_owned(),
        work_title: "测试漫画".to_owned(),
        work_cover: String::new(),
        chapter_id: "ch-1".to_owned(),
        chapter_name: "第1话".to_owned(),
        status: DownloadStatus::Completed,
        progress: 2,
        total: 2,
        local_dir: manga_ch.to_string_lossy().into_owned(),
        local_files: vec![
            p1.to_string_lossy().into_owned(),
            p2.to_string_lossy().into_owned(),
        ],
        novel_blocks_path: None,
        total_bytes: 12,
        error: None,
        created_at: String::new(),
        updated_at: String::new(),
    };

    // Seed a downloaded novel volume + illustrations + hidden blocks json
    let novel_work = src_tmp.path().join("测试轻小说");
    let novel_assets = novel_work.join("第一卷_assets");
    std::fs::create_dir_all(&novel_assets).unwrap();
    std::fs::write(novel_work.join("cover.png"), b"novel-cover").unwrap();
    let txt = novel_work.join("第一卷.txt");
    let hidden = novel_work.join(".matcha_blocks_第一卷.json");
    std::fs::write(&txt, "正文内容").unwrap();
    std::fs::write(&hidden, "[]").unwrap();
    std::fs::write(novel_assets.join("001.jpg"), b"illus-1").unwrap();

    let novel_task = DownloadTask {
        id: DownloadTask::task_key(ContentType::Novel, "test-novel", "vol-1"),
        content_type: ContentType::Novel,
        path_word: "test-novel".to_owned(),
        work_title: "测试轻小说".to_owned(),
        work_cover: String::new(),
        chapter_id: "vol-1".to_owned(),
        chapter_name: "第一卷".to_owned(),
        status: DownloadStatus::Completed,
        progress: 2,
        total: 2,
        local_dir: novel_work.to_string_lossy().into_owned(),
        local_files: vec![txt.to_string_lossy().into_owned()],
        novel_blocks_path: Some(hidden.to_string_lossy().into_owned()),
        total_bytes: 20,
        error: None,
        created_at: String::new(),
        updated_at: String::new(),
    };

    let summary = export_tasks_to_dir(&[manga_task, novel_task], dest_tmp.path()).unwrap();
    assert_eq!(summary.exported_chapters, 2);
    assert_eq!(summary.exported_files, 6); // 2 manga pages + 1 manga cover + 1 novel txt + 1 novel illus + 1 novel cover

    assert!(dest_tmp.path().join("测试漫画/cover.jpg").is_file());
    assert!(dest_tmp.path().join("测试漫画/第1话/001.jpg").is_file());
    assert!(dest_tmp.path().join("测试漫画/第1话/002.webp").is_file());
    assert!(dest_tmp.path().join("测试轻小说/cover.png").is_file());
    assert!(dest_tmp.path().join("测试轻小说/第一卷.txt").is_file());
    assert!(
        dest_tmp
            .path()
            .join("测试轻小说/第一卷_assets/001.jpg")
            .is_file()
    );
    assert!(
        !dest_tmp
            .path()
            .join("测试轻小说/.matcha_blocks_第一卷.json")
            .exists()
    );
}

#[test]
fn classifies_transient_vs_fatal_download_errors() {
    assert!(is_transient_network_error("request timed out after 20s"));
    assert!(is_transient_network_error(
        "transport error: Connection reset by peer (os error 10054)"
    ));
    assert!(is_transient_network_error("节点 foo 限流 (HTTP 429)"));
    assert!(is_transient_network_error("读取响应失败: unexpected eof"));
    assert!(is_transient_network_error("Empty image payload on page 3"));

    assert!(!is_transient_network_error("Cancelled"));
    assert!(!is_transient_network_error("Chapter contains no images"));
    assert!(!is_transient_network_error("下载失败 (HTTP 404)"));
    assert!(!is_transient_network_error(
        "Failed to write page 1: disk full"
    ));
    assert!(!is_transient_network_error("代理配置无效: bad port"));
    assert!(!is_transient_network_error(
        "该轻小说分卷暂不可用或需要登录解锁"
    ));
}

#[test]
fn classifies_localized_zh_and_en_errors_consistently() {
    use crate::i18n::{self, Locale};

    for loc in [Locale::ZhCn, Locale::EnUs] {
        assert!(
            is_transient_network_error(i18n::t(loc, "ErrAllApiNodesDown")),
            "ErrAllApiNodesDown should be transient in {loc:?}"
        );
        assert!(
            is_transient_network_error(i18n::t(loc, "ErrAllHotMirrorsDown")),
            "ErrAllHotMirrorsDown should be transient in {loc:?}"
        );
        assert!(
            is_transient_network_error(i18n::t(loc, "ErrWebUnreachable")),
            "ErrWebUnreachable should be transient in {loc:?}"
        );
        assert!(
            is_transient_network_error(&i18n::tf(
                loc,
                "ErrDownloadFailed",
                &[("err", "socket hangup")]
            )),
            "ErrDownloadFailed should be transient in {loc:?}"
        );
        assert!(
            is_transient_network_error(&i18n::tf(
                loc,
                "ErrReadResponse",
                &[("err", "stream closed")]
            )),
            "ErrReadResponse should be transient in {loc:?}"
        );

        // Fatal errors must stay fatal even if the inner error contains "EOF".
        assert!(
            !is_transient_network_error(&i18n::tf(
                loc,
                "ErrJsonParse",
                &[("err", "EOF while parsing a value at line 1 column 0")]
            )),
            "ErrJsonParse(EOF) must be fatal in {loc:?}"
        );
        assert!(
            !is_transient_network_error(&i18n::tf(
                loc,
                "ErrDecryptedChapterJson",
                &[("err", "EOF while parsing")]
            )),
            "ErrDecryptedChapterJson(EOF) must be fatal in {loc:?}"
        );
        assert!(
            !is_transient_network_error(i18n::t(loc, "ErrApiError")),
            "ErrApiError must be fatal in {loc:?}"
        );
        assert!(
            !is_transient_network_error(i18n::t(loc, "ErrWebMissingCct")),
            "ErrWebMissingCct must be fatal in {loc:?}"
        );
        assert!(
            !is_transient_network_error(i18n::t(loc, "ErrWebMissingContentKey")),
            "ErrWebMissingContentKey must be fatal in {loc:?}"
        );
        assert!(
            !is_transient_network_error(i18n::t(loc, "ErrNoMangaImages")),
            "ErrNoMangaImages must be fatal in {loc:?}"
        );
        assert!(
            !is_transient_network_error(i18n::t(loc, "ErrNovelVolumeUnavailable")),
            "ErrNovelVolumeUnavailable must be fatal in {loc:?}"
        );
    }
}

#[test]
fn write_file_atomic_creates_overwrites_and_leaves_no_tmp() {
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("nested").join("page.jpg");

    write_file_atomic(&target, b"first-version").unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"first-version");

    write_file_atomic(&target, b"second-version-longer").unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"second-version-longer");

    let leftover_tmp: Vec<_> = std::fs::read_dir(target.parent().unwrap())
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(
        leftover_tmp.is_empty(),
        "atomic write left stray .tmp files"
    );
}

#[test]
fn delete_task_files_refuses_paths_outside_download_root() {
    let tmp = tempfile::tempdir().unwrap();
    let download_root = tmp.path().join("downloads");
    let outside_dir = tmp.path().join("outside_secret");
    std::fs::create_dir_all(&download_root).unwrap();
    std::fs::create_dir_all(&outside_dir).unwrap();

    let outside_file = outside_dir.join("keep.txt");
    let outside_blocks = outside_dir.join(".matcha_blocks_keep.json");
    std::fs::write(&outside_file, b"important").unwrap();
    std::fs::write(&outside_blocks, b"[]").unwrap();

    let inside_chapter = download_root.join("WorkA").join("Ch1");
    std::fs::create_dir_all(&inside_chapter).unwrap();
    std::fs::write(inside_chapter.join("001.jpg"), b"img").unwrap();

    let settings = AppSettings {
        download_dir: download_root.to_string_lossy().into_owned(),
        ..Default::default()
    };

    let make_task = |content_type: ContentType,
                     local_dir: &Path,
                     local_files: Vec<String>,
                     novel_blocks_path: Option<String>| DownloadTask {
        id: "test-task".to_owned(),
        content_type,
        path_word: "work".to_owned(),
        work_title: "Work".to_owned(),
        work_cover: String::new(),
        chapter_id: "ch1".to_owned(),
        chapter_name: "Ch1".to_owned(),
        status: DownloadStatus::Completed,
        progress: 1,
        total: 1,
        local_dir: local_dir.to_string_lossy().into_owned(),
        local_files,
        novel_blocks_path,
        total_bytes: 0,
        error: None,
        created_at: String::new(),
        updated_at: String::new(),
    };

    // Attempting to delete outside directory or the download root itself must be refused.
    let outside_manga = make_task(ContentType::Manga, &outside_dir, Vec::new(), None);
    delete_task_files(&settings, &outside_manga);
    assert!(outside_dir.is_dir());
    assert!(outside_file.is_file());

    let root_manga = make_task(ContentType::Manga, &download_root, Vec::new(), None);
    delete_task_files(&settings, &root_manga);
    assert!(download_root.is_dir());
    assert!(inside_chapter.is_dir());

    let outside_novel = make_task(
        ContentType::Novel,
        &outside_dir,
        vec![outside_file.to_string_lossy().into_owned()],
        Some(outside_blocks.to_string_lossy().into_owned()),
    );
    delete_task_files(&settings, &outside_novel);
    assert!(outside_file.is_file());
    assert!(outside_blocks.is_file());

    // Valid path strictly inside download_root IS deleted.
    let inside_manga = make_task(ContentType::Manga, &inside_chapter, Vec::new(), None);
    delete_task_files(&settings, &inside_manga);
    assert!(!inside_chapter.exists());
    assert!(download_root.is_dir());
}
