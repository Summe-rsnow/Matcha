//! CopyManga dual-channel online source protocol (ported from `sui1559/Copycopy`).
//!
//! - Fast HOT manga mirror channel (6 direct-accessible mirror nodes)
//! - Official CopyManga API v3 channel (light novels, ranks, fallback)
//! - Web HTML + AES-128-CBC fallback for locked/rate-limited manga chapters
//! - Host health circuit breaker (45s cooldown) & one-click node speed tester

use std::collections::HashMap;
use std::io::Read;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, KeyIvInit};
use parking_lot::Mutex;
use regex_lite::Regex;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

use crate::cache::{self, ApiCacheLookup};
use crate::cache::policy::{api_cache_key, novel_volume_cache_key};
use crate::db::models::{
    AppSettings, AudienceType, ChapterGroupMeta, ChapterItem, ContentType, FilterOptions, HomeFeed,
    HomeSection, NodeSpeedResult, PagedWorks, ProxyMode, RankDateType, TagItem, WorkDetail,
    WorkSummary,
};
use crate::novel::{converter, NovelBlock};

type Aes128CbcDec = cbc::Decryptor<aes::Aes128>;

pub const DEFAULT_APP_VERSION: &str = "3.1.1";
pub const DEFAULT_VERSION_CODE: &str = "85";

pub const HOT_MANGA_HOSTS: &[&str] = &[
    "mapi.hotmangasd.com",
    "mapi.fgjfghkkcenter.club",
    "mapi.hotmangasf.com",
    "mapi.fgjfghkk.club",
    "mapi.elfgjfghkk.club",
    "mapi.hotmangasg.com",
];

pub const PRESET_API_HOSTS: &[&str] = &[
    "api.copy202601.com",
    "api.copy2000.online",
    "api.2026copy.com",
    "api.mangacopy.com",
    "api.copy-manga.com",
];

pub const PRESET_WEB_HOSTS: &[&str] = &[
    "copy4000.com",
    "copy5000.com",
    "www.2026copy.com",
    "www.mangacopy.com",
];

const HOT_UA: &str = "Mozilla/5.0 (Linux; Android 15; Pixel 8 Build/AP2A.240805.005; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/131.0.6778.200 Mobile Safari/537.36";
const WEB_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Default)]
struct HostStat {
    latency_ms: u64,
    cooldown_until: Option<Instant>,
}

static HOST_HEALTH: LazyLock<Mutex<HashMap<String, HostStat>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn reset_host_health() {
    HOST_HEALTH.lock().clear();
}

fn mark_host_healthy(host: &str, latency_ms: u64) {
    let mut map = HOST_HEALTH.lock();
    let entry = map.entry(host.to_owned()).or_default();
    entry.latency_ms = latency_ms;
    entry.cooldown_until = None;
}

fn mark_host_failed(host: &str) {
    let mut map = HOST_HEALTH.lock();
    let entry = map.entry(host.to_owned()).or_default();
    entry.cooldown_until = Some(Instant::now() + Duration::from_secs(45));
}

fn ordered_candidates(primary: &str, presets: &[&str]) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    if !primary.trim().is_empty() {
        all.push(primary.trim().to_owned());
    }
    for &h in presets {
        if !all.iter().any(|x| x == h) {
            all.push(h.to_owned());
        }
    }
    let now = Instant::now();
    let map = HOST_HEALTH.lock();
    let mut healthy = Vec::new();
    let mut cooling = Vec::new();
    for h in all {
        if let Some(st) = map.get(&h) {
            if st.cooldown_until.is_some_and(|until| until > now) {
                cooling.push(h);
                continue;
            }
        }
        healthy.push(h);
    }
    healthy.sort_by_key(|h| {
        map.get(h)
            .map(|s| if s.latency_ms == 0 { u64::MAX / 2 } else { s.latency_ms })
            .unwrap_or(u64::MAX / 2)
    });
    healthy.extend(cooling);
    healthy
}

fn build_agent(settings: &AppSettings, timeout_secs: u64) -> ureq::Agent {
    let connect_secs = timeout_secs.clamp(5, 15);
    let recv_resp_secs = timeout_secs.max(20);
    let recv_body_secs = timeout_secs.max(45);
    let mut cfg = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(connect_secs)))
        .timeout_recv_response(Some(Duration::from_secs(recv_resp_secs)))
        .timeout_recv_body(Some(Duration::from_secs(recv_body_secs)))
        .http_status_as_error(false);
    if settings.proxy_mode != ProxyMode::None && !settings.proxy_host.trim().is_empty() {
        let scheme = match settings.proxy_mode {
            ProxyMode::Http => "http",
            ProxyMode::Socks5 => "socks5",
            ProxyMode::None => "",
        };
        let uri = format!("{scheme}://{}:{}", settings.proxy_host.trim(), settings.proxy_port);
        if let Ok(proxy) = ureq::Proxy::new(&uri) {
            cfg = cfg.proxy(Some(proxy));
        }
    }
    cfg.build().into()
}

fn utc8_date_string() -> String {
    let utc = chrono::Utc::now() + chrono::Duration::hours(8);
    utc.format("%Y.%m.%d").to_string()
}

fn encode_query_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn build_url(host: &str, path: &str, params: &[(&str, &str)]) -> String {
    let mut url = format!("https://{host}{path}");
    if !params.is_empty() {
        url.push('?');
        for (i, (k, v)) in params.iter().enumerate() {
            if i > 0 {
                url.push('&');
            }
            url.push_str(&encode_query_component(k));
            url.push('=');
            url.push_str(&encode_query_component(v));
        }
    }
    url
}

/// Decrypts CopyManga web AES-128-CBC hex payload (`raw[0..16]` = IV ASCII, `raw[16..]` = hex ciphertext).
pub fn decrypt_copy_web_aes(raw: &str, key: &str) -> Result<String, String> {
    let key_bytes = key.as_bytes();
    if key_bytes.len() != 16 {
        return Err("Invalid AES key length".to_owned());
    }
    if !raw.is_ascii() || raw.len() <= 16 {
        return Err("Invalid AES payload".to_owned());
    }
    let iv_bytes = &raw.as_bytes()[..16];
    let hex = &raw[16..];
    if hex.len() % 2 != 0 {
        return Err("Invalid hex ciphertext length".to_owned());
    }
    let mut buf = Vec::with_capacity(hex.len() / 2);
    for i in (0..hex.len()).step_by(2) {
        let byte = u8::from_str_radix(&hex[i..i + 2], 16)
            .map_err(|_| "Invalid hex byte in ciphertext".to_owned())?;
        buf.push(byte);
    }
    let dec = Aes128CbcDec::new_from_slices(key_bytes, iv_bytes)
        .map_err(|e| format!("AES init failed: {e}"))?;
    let plain = dec
        .decrypt_padded_vec_mut::<Pkcs7>(&buf)
        .map_err(|e| format!("AES decrypt failed: {e:?}"))?;
    String::from_utf8(plain).map_err(|e| format!("UTF-8 decode failed: {e}"))
}

fn unwrap_results(body: &str) -> Result<Value, String> {
    let root: Value =
        serde_json::from_str(body).map_err(|e| format!("JSON 解析失败: {e}"))?;
    let code = root.get("code").and_then(Value::as_i64).unwrap_or(-1);
    if code != 200 {
        let msg = root
            .get("message")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                root.get("results")
                    .and_then(|r| r.get("detail"))
                    .and_then(Value::as_str)
            })
            .unwrap_or("接口返回错误");
        return Err(format!("{msg} (code={code})"));
    }
    root.get("results")
        .cloned()
        .ok_or_else(|| "接口返回空 results".to_owned())
}

fn hot_get(settings: &AppSettings, path: &str, params: &[(&str, &str)]) -> Result<Value, String> {
    let agent = build_agent(settings, 12);
    let candidates = ordered_candidates(HOT_MANGA_HOSTS[0], HOT_MANGA_HOSTS);
    let mut last_err = String::from("所有热漫镜像节点不可达");
    for host in candidates.into_iter().take(3) {
        let url = build_url(&host, path, params);
        let start = Instant::now();
        let resp = agent
            .get(&url)
            .header("Accept", "application/json")
            .header("platform", "3")
            .header("User-Agent", HOT_UA)
            .header("webp", "1")
            .header("version", "2024.04.28")
            .header("X-Requested-With", "com.manga2020.app")
            .call();
        match resp {
            Ok(mut r) => {
                let status = r.status().as_u16();
                let body = r.body_mut().read_to_string().unwrap_or_default();
                if status >= 400 && body.trim_start().starts_with('<') {
                    mark_host_failed(&host);
                    last_err = format!("节点 {host} 限流 (HTTP {status})");
                    continue;
                }
                match unwrap_results(&body) {
                    Ok(v) => {
                        mark_host_healthy(&host, start.elapsed().as_millis() as u64);
                        return Ok(v);
                    }
                    Err(e) => {
                        mark_host_failed(&host);
                        last_err = e;
                    }
                }
            }
            Err(e) => {
                mark_host_failed(&host);
                last_err = format!("{host}: {e}");
            }
        }
    }
    Err(last_err)
}

fn api_get(settings: &AppSettings, path: &str, params: &[(&str, &str)]) -> Result<Value, String> {
    let agent = build_agent(settings, 15);
    let candidates = ordered_candidates(&settings.api_host, PRESET_API_HOSTS);
    let dt = utc8_date_string();
    let region = settings.cdn_region.to_string();
    let ua = format!("COPY/{DEFAULT_APP_VERSION}");
    let referer = format!("com.copymanga.app-{DEFAULT_APP_VERSION}");
    let mut last_err = String::from("所有主站 API 节点不可达");

    let mut full_params: Vec<(&str, &str)> = params.to_vec();
    if !full_params.iter().any(|(k, _)| *k == "platform") {
        full_params.push(("platform", "3"));
    }

    for host in candidates.into_iter().take(3) {
        let url = build_url(&host, path, &full_params);
        let start = Instant::now();
        let resp = agent
            .get(&url)
            .header("User-Agent", &ua)
            .header("Accept", "application/json")
            .header("source", "copyApp")
            .header("platform", "3")
            .header("version", DEFAULT_APP_VERSION)
            .header("versioncode", DEFAULT_VERSION_CODE)
            .header("region", &region)
            .header("webp", "1")
            .header("Referer", &referer)
            .header("dt", &dt)
            .header("Authorization", "Token ")
            .call();
        match resp {
            Ok(mut r) => {
                let status = r.status().as_u16();
                let body = r.body_mut().read_to_string().unwrap_or_default();
                if status >= 400 && body.trim_start().starts_with('<') {
                    mark_host_failed(&host);
                    last_err = format!("API 节点 {host} 维护或限流 (HTTP {status})");
                    continue;
                }
                match unwrap_results(&body) {
                    Ok(v) => {
                        mark_host_healthy(&host, start.elapsed().as_millis() as u64);
                        return Ok(v);
                    }
                    Err(e) => {
                        mark_host_failed(&host);
                        last_err = e;
                    }
                }
            }
            Err(e) => {
                mark_host_failed(&host);
                last_err = format!("{host}: {e}");
            }
        }
    }
    Err(last_err)
}

pub fn fetch_bytes(settings: &AppSettings, url: &str) -> Result<Vec<u8>, String> {
    let agent = build_agent(settings, 25);
    let ua = format!("COPY/{DEFAULT_APP_VERSION}");
    let mut resp = agent
        .get(url)
        .header("User-Agent", &ua)
        .header("Accept", "*/*")
        .call()
        .map_err(|e| format!("下载失败: {e}"))?;
    if resp.status().as_u16() >= 400 {
        return Err(format!("下载失败 (HTTP {})", resp.status().as_u16()));
    }
    let mut buf = Vec::new();
    resp.body_mut()
        .as_reader()
        .take(50 * 1024 * 1024)
        .read_to_end(&mut buf)
        .map_err(|e| format!("读取响应失败: {e}"))?;
    Ok(buf)
}

fn fetch_web_html(settings: &AppSettings, path: &str) -> Result<String, String> {
    let agent = build_agent(settings, 15);
    let candidates = ordered_candidates(&settings.web_host, PRESET_WEB_HOSTS);
    for host in candidates {
        let url = format!("https://{host}{path}");
        if let Ok(mut r) = agent
            .get(&url)
            .header("User-Agent", WEB_UA)
            .header("Accept", "text/html,application/xhtml+xml,*/*;q=0.8")
            .call()
        {
            if r.status().as_u16() < 400 {
                if let Ok(html) = r.body_mut().read_to_string() {
                    if html.len() > 500 {
                        return Ok(html);
                    }
                }
            }
        }
    }
    Err("无法访问拷贝网页端".to_owned())
}

// ── JSON Parsing Helpers ──────────────────────────────────────────────────────

fn s_val(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(|x| match x {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        })
        .unwrap_or_default()
}

fn i_val(v: &Value, key: &str) -> i64 {
    v.get(key)
        .and_then(|x| match x {
            Value::Number(n) => n.as_i64(),
            Value::String(s) => s.parse::<i64>().ok(),
            _ => None,
        })
        .unwrap_or(0)
}

fn cv(s: &str, t2s: bool) -> String {
    converter::to_simplified(s, t2s)
}

fn parse_summary(obj: &Value, ct: ContentType, t2s: bool) -> Option<WorkSummary> {
    let path_word = s_val(obj, "path_word");
    if path_word.is_empty() {
        return None;
    }
    let authors: Vec<String> = obj
        .get("author")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|a| {
                    let n = s_val(a, "name");
                    if n.is_empty() { None } else { Some(cv(&n, t2s)) }
                })
                .collect()
        })
        .unwrap_or_default();
    let status_display = obj
        .get("status")
        .map(|st| cv(&s_val(st, "display"), t2s))
        .unwrap_or_default();
    let last_obj = obj.get("last_chapter");
    let last_chapter_id = last_obj
        .and_then(|o| {
            let u = s_val(o, "uuid");
            if !u.is_empty() {
                Some(u)
            } else {
                let id = s_val(o, "id");
                if id.is_empty() { None } else { Some(id) }
            }
        })
        .or_else(|| {
            let id = s_val(obj, "last_chapter_id");
            if id.is_empty() { None } else { Some(id) }
        });
    let last_chapter_name = last_obj
        .and_then(|o| {
            let n = s_val(o, "name");
            if n.is_empty() { None } else { Some(cv(&n, t2s)) }
        })
        .or_else(|| {
            let n = s_val(obj, "last_chapter_name");
            if n.is_empty() { None } else { Some(cv(&n, t2s)) }
        });
    Some(WorkSummary {
        content_type: ct,
        path_word,
        title: cv(&s_val(obj, "name"), t2s),
        cover: s_val(obj, "cover"),
        brief: cv(&s_val(obj, "brief"), t2s),
        authors,
        popular: i_val(obj, "popular"),
        updated_at: s_val(obj, "datetime_updated"),
        last_chapter_id,
        last_chapter_name,
        status_display,
    })
}

fn parse_paged(
    results: &Value,
    ct: ContentType,
    nested_key: Option<&str>,
    offset: usize,
    limit: usize,
    t2s: bool,
) -> PagedWorks {
    let items: Vec<WorkSummary> = results
        .get("list")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|e| {
                    let target = nested_key.and_then(|k| e.get(k)).unwrap_or(e);
                    parse_summary(target, ct, t2s)
                })
                .collect()
        })
        .unwrap_or_default();
    let total = i_val(results, "total").max(items.len() as i64) as usize;
    PagedWorks {
        items,
        total,
        offset,
        limit,
    }
}

fn parse_tags(results: &Value, t2s: bool) -> Vec<TagItem> {
    results
        .get("list")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|e| {
                    let name = s_val(e, "name");
                    if name.is_empty() {
                        return None;
                    }
                    Some(TagItem {
                        name: cv(&name, t2s),
                        path_word: s_val(e, "path_word"),
                        count: i_val(e, "count"),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

// ── Public High-Level Source API ──────────────────────────────────────────────

/// Outcome of a cache-aware source fetch, indicating whether stale cached data
/// was returned as a fallback during a network error.
#[derive(Debug, Clone)]
pub struct FetchOutcome<T> {
    pub data: T,
    pub from_stale_cache: bool,
}

fn cached_api_fetch<T, F>(
    method: &str,
    params: &[(&str, &str)],
    force_refresh: bool,
    fetcher: F,
) -> Result<FetchOutcome<T>, String>
where
    T: Serialize + DeserializeOwned,
    F: FnOnce() -> Result<T, String>,
{
    let key = api_cache_key(method, params);
    let mut stale_fallback: Option<Vec<u8>> = None;

    if let Some(c) = cache::global() {
        match c.get_api(&key) {
            ApiCacheLookup::Fresh(bytes) if !force_refresh => {
                if let Ok(data) = serde_json::from_slice::<T>(&bytes) {
                    return Ok(FetchOutcome {
                        data,
                        from_stale_cache: false,
                    });
                }
            }
            ApiCacheLookup::Fresh(bytes) | ApiCacheLookup::Stale(bytes) => {
                stale_fallback = Some(bytes);
            }
            ApiCacheLookup::Miss => {}
        }
    }

    match fetcher() {
        Ok(data) => {
            if let Some(c) = cache::global() {
                if let Ok(bytes) = serde_json::to_vec(&data) {
                    c.put_api(method, &key, &bytes);
                }
            }
            Ok(FetchOutcome {
                data,
                from_stale_cache: false,
            })
        }
        Err(err) => {
            if let Some(bytes) = stale_fallback {
                if let Ok(data) = serde_json::from_slice::<T>(&bytes) {
                    return Ok(FetchOutcome {
                        data,
                        from_stale_cache: true,
                    });
                }
            }
            Err(err)
        }
    }
}

fn bool_flag(v: bool) -> &'static str {
    if v { "1" } else { "0" }
}

pub fn get_home_cached(
    settings: &AppSettings,
    ct: ContentType,
    force_refresh: bool,
) -> Result<FetchOutcome<HomeFeed>, String> {
    cached_api_fetch(
        "home",
        &[("ct", ct.key_prefix()), ("t2s", bool_flag(settings.convert_t2s))],
        force_refresh,
        || fetch_home_network(settings, ct),
    )
}

pub fn get_home(settings: &AppSettings, ct: ContentType) -> Result<HomeFeed, String> {
    get_home_cached(settings, ct, false).map(|o| o.data)
}

fn fetch_home_network(settings: &AppSettings, ct: ContentType) -> Result<HomeFeed, String> {
    let t2s = settings.convert_t2s;
    match ct {
        ContentType::Manga => {
            let mut banners = Vec::new();
            let mut sections = Vec::new();

            if let Ok(r) = hot_get(
                settings,
                "/api/v3/h5/discoverIndex/freeComic",
                &[("platform", "3"), ("_update", "true")],
            ) {
                if let Some(arr) = r.get("banners").and_then(Value::as_array) {
                    for elem in arr {
                        let comic = elem.get("comic").unwrap_or(elem);
                        let pw = s_val(comic, "path_word");
                        if pw.is_empty() {
                            continue;
                        }
                        let title = {
                            let n = s_val(comic, "name");
                            if n.is_empty() { s_val(elem, "brief") } else { n }
                        };
                        let cover = {
                            let c = s_val(elem, "cover");
                            if c.is_empty() { s_val(comic, "cover") } else { c }
                        };
                        banners.push(WorkSummary {
                            content_type: ContentType::Manga,
                            path_word: pw,
                            title: cv(&title, t2s),
                            cover,
                            brief: cv(&s_val(elem, "brief"), t2s),
                            ..Default::default()
                        });
                    }
                }
            }

            let recs = hot_get(
                settings,
                "/api/v3/recs",
                &[("pos", "2201202"), ("limit", "12"), ("offset", "0"), ("free_type", "1")],
            )
            .or_else(|_| {
                api_get(
                    settings,
                    "/api/v3/recs",
                    &[("pos", "3200102"), ("limit", "12"), ("offset", "0")],
                )
            })
            .map(|r| parse_paged(&r, ContentType::Manga, Some("comic"), 0, 12, t2s).items)
            .unwrap_or_default();

            let newest = hot_get(
                settings,
                "/api/v3/comics",
                &[("free_type", "1"), ("ordering", "-datetime_updated"), ("limit", "12"), ("offset", "0")],
            )
            .or_else(|_| {
                api_get(
                    settings,
                    "/api/v3/comics",
                    &[("free_type", "1"), ("ordering", "-datetime_updated"), ("limit", "12"), ("offset", "0")],
                )
            })
            .map(|r| parse_paged(&r, ContentType::Manga, None, 0, 12, t2s).items)
            .unwrap_or_default();

            let popular = hot_get(
                settings,
                "/api/v3/comics",
                &[("free_type", "1"), ("ordering", "-popular"), ("limit", "12"), ("offset", "0")],
            )
            .or_else(|_| {
                api_get(
                    settings,
                    "/api/v3/comics",
                    &[("free_type", "1"), ("ordering", "-popular"), ("limit", "12"), ("offset", "0")],
                )
            })
            .map(|r| parse_paged(&r, ContentType::Manga, None, 0, 12, t2s).items)
            .unwrap_or_default();

            if !recs.is_empty() {
                sections.push(HomeSection {
                    key: "manga_recs".into(),
                    title: "推荐漫画".into(),
                    items: recs.clone(),
                });
            }
            if !newest.is_empty() {
                sections.push(HomeSection {
                    key: "manga_newest".into(),
                    title: "最新更新".into(),
                    items: newest,
                });
            }
            if !popular.is_empty() {
                sections.push(HomeSection {
                    key: "manga_popular".into(),
                    title: "热门人气".into(),
                    items: popular.clone(),
                });
            }
            if sections.is_empty() {
                return Err("首页加载失败，请在「设置 -> 网络工具箱」测速或配置代理".to_owned());
            }
            if banners.is_empty() {
                banners = recs.into_iter().chain(popular).take(6).collect();
            }
            Ok(HomeFeed { banners, sections })
        }
        ContentType::Novel => {
            let pop_r = api_get(
                settings,
                "/api/v3/books",
                &[("ordering", "-popular"), ("limit", "18"), ("offset", "0")],
            )?;
            let latest_r = api_get(
                settings,
                "/api/v3/books",
                &[("ordering", "-datetime_updated"), ("limit", "18"), ("offset", "0")],
            )?;
            let pop = parse_paged(&pop_r, ContentType::Novel, None, 0, 18, t2s).items;
            let latest = parse_paged(&latest_r, ContentType::Novel, None, 0, 18, t2s).items;
            let banners = pop.iter().take(6).cloned().collect();
            Ok(HomeFeed {
                banners,
                sections: vec![
                    HomeSection {
                        key: "novel_popular".into(),
                        title: "人气轻小说".into(),
                        items: pop,
                    },
                    HomeSection {
                        key: "novel_latest".into(),
                        title: "最近更新".into(),
                        items: latest,
                    },
                ],
            })
        }
    }
}

pub fn get_filter_options_cached(
    settings: &AppSettings,
    ct: ContentType,
    force_refresh: bool,
) -> Result<FetchOutcome<FilterOptions>, String> {
    cached_api_fetch(
        "filter_options",
        &[("ct", ct.key_prefix()), ("t2s", bool_flag(settings.convert_t2s))],
        force_refresh,
        || fetch_filter_options_network(settings, ct),
    )
}

pub fn get_filter_options(settings: &AppSettings, ct: ContentType) -> Result<FilterOptions, String> {
    get_filter_options_cached(settings, ct, false).map(|o| o.data)
}

fn fetch_filter_options_network(
    settings: &AppSettings,
    ct: ContentType,
) -> Result<FilterOptions, String> {
    let t2s = settings.convert_t2s;
    let all_tag = TagItem {
        name: "全部".into(),
        path_word: String::new(),
        count: 0,
    };
    let orderings = vec![
        TagItem { name: "最热门".into(), path_word: "-popular".into(), count: 0 },
        TagItem { name: "最新更新".into(), path_word: "-datetime_updated".into(), count: 0 },
    ];
    match ct {
        ContentType::Manga => {
            let r = hot_get(
                settings,
                "/api/v3/theme/comic/count",
                &[("free_type", "1"), ("limit", "200"), ("offset", "0"), ("_update", "true")],
            )
            .or_else(|_| {
                api_get(
                    settings,
                    "/api/v3/theme/comic/count",
                    &[("free_type", "1"), ("limit", "200"), ("offset", "0")],
                )
            })?;
            let mut themes = vec![all_tag.clone()];
            themes.extend(parse_tags(&r, t2s).into_iter().take(30));
            let regions = vec![
                all_tag,
                TagItem { name: "已完结".into(), path_word: "finish".into(), count: 0 },
                TagItem { name: "韩漫".into(), path_word: "korea".into(), count: 0 },
                TagItem { name: "欧美".into(), path_word: "west".into(), count: 0 },
            ];
            Ok(FilterOptions { themes, regions, orderings })
        }
        ContentType::Novel => {
            let r = api_get(
                settings,
                "/api/v3/theme/book/count",
                &[("free_type", "1"), ("limit", "200"), ("offset", "0")],
            )?;
            let mut themes = vec![all_tag.clone()];
            themes.extend(parse_tags(&r, t2s).into_iter().take(30));
            Ok(FilterOptions {
                themes,
                regions: vec![all_tag],
                orderings,
            })
        }
    }
}

pub fn filter_works_cached(
    settings: &AppSettings,
    ct: ContentType,
    theme: &str,
    top: &str,
    ordering: &str,
    offset: usize,
    limit: usize,
    force_refresh: bool,
) -> Result<FetchOutcome<PagedWorks>, String> {
    let off_s = offset.to_string();
    let lim_s = limit.to_string();
    cached_api_fetch(
        "filter_works",
        &[
            ("ct", ct.key_prefix()),
            ("theme", theme),
            ("top", top),
            ("ordering", ordering),
            ("offset", &off_s),
            ("limit", &lim_s),
            ("t2s", bool_flag(settings.convert_t2s)),
        ],
        force_refresh,
        || fetch_filter_works_network(settings, ct, theme, top, ordering, offset, limit),
    )
}

pub fn filter_works(
    settings: &AppSettings,
    ct: ContentType,
    theme: &str,
    top: &str,
    ordering: &str,
    offset: usize,
    limit: usize,
) -> Result<PagedWorks, String> {
    filter_works_cached(settings, ct, theme, top, ordering, offset, limit, false).map(|o| o.data)
}

fn fetch_filter_works_network(
    settings: &AppSettings,
    ct: ContentType,
    theme: &str,
    top: &str,
    ordering: &str,
    offset: usize,
    limit: usize,
) -> Result<PagedWorks, String> {
    let t2s = settings.convert_t2s;
    let lim_s = limit.to_string();
    let off_s = offset.to_string();
    let mut params: Vec<(&str, &str)> = vec![
        ("ordering", ordering),
        ("limit", &lim_s),
        ("offset", &off_s),
    ];
    if !theme.is_empty() {
        params.push(("theme", theme));
    }
    match ct {
        ContentType::Manga => {
            params.push(("free_type", "1"));
            let r = if top.is_empty() {
                hot_get(settings, "/api/v3/comics", &params)
                    .or_else(|_| api_get(settings, "/api/v3/comics", &params))?
            } else {
                params.push(("top", top));
                api_get(settings, "/api/v3/comics", &params)?
            };
            Ok(parse_paged(&r, ContentType::Manga, None, offset, limit, t2s))
        }
        ContentType::Novel => {
            let r = api_get(settings, "/api/v3/books", &params)?;
            Ok(parse_paged(&r, ContentType::Novel, None, offset, limit, t2s))
        }
    }
}

pub fn get_ranks_cached(
    settings: &AppSettings,
    ct: ContentType,
    date_type: RankDateType,
    audience: AudienceType,
    offset: usize,
    limit: usize,
    force_refresh: bool,
) -> Result<FetchOutcome<PagedWorks>, String> {
    let off_s = offset.to_string();
    let lim_s = limit.to_string();
    cached_api_fetch(
        "ranks",
        &[
            ("ct", ct.key_prefix()),
            ("date", date_type.api_value()),
            ("aud", audience.api_value()),
            ("offset", &off_s),
            ("limit", &lim_s),
            ("t2s", bool_flag(settings.convert_t2s)),
        ],
        force_refresh,
        || fetch_ranks_network(settings, ct, date_type, audience, offset, limit),
    )
}

pub fn get_ranks(
    settings: &AppSettings,
    ct: ContentType,
    date_type: RankDateType,
    audience: AudienceType,
    offset: usize,
    limit: usize,
) -> Result<PagedWorks, String> {
    get_ranks_cached(settings, ct, date_type, audience, offset, limit, false).map(|o| o.data)
}

fn fetch_ranks_network(
    settings: &AppSettings,
    ct: ContentType,
    date_type: RankDateType,
    audience: AudienceType,
    offset: usize,
    limit: usize,
) -> Result<PagedWorks, String> {
    let t2s = settings.convert_t2s;
    let lim_s = limit.to_string();
    let off_s = offset.to_string();
    match ct {
        ContentType::Manga => {
            let r = api_get(
                settings,
                "/api/v3/ranks",
                &[
                    ("type", "1"),
                    ("date_type", date_type.api_value()),
                    ("audience_type", audience.api_value()),
                    ("limit", &lim_s),
                    ("offset", &off_s),
                ],
            )?;
            Ok(parse_paged(&r, ContentType::Manga, Some("comic"), offset, limit, t2s))
        }
        ContentType::Novel => {
            let ord = if matches!(date_type, RankDateType::Day | RankDateType::Week) {
                "-datetime_updated"
            } else {
                "-popular"
            };
            let r = api_get(
                settings,
                "/api/v3/books",
                &[("ordering", ord), ("limit", &lim_s), ("offset", &off_s)],
            )?;
            Ok(parse_paged(&r, ContentType::Novel, None, offset, limit, t2s))
        }
    }
}

pub fn search_works_cached(
    settings: &AppSettings,
    ct: ContentType,
    keyword: &str,
    offset: usize,
    limit: usize,
    force_refresh: bool,
) -> Result<FetchOutcome<PagedWorks>, String> {
    let q = keyword.trim();
    if q.is_empty() {
        return Ok(FetchOutcome {
            data: PagedWorks::default(),
            from_stale_cache: false,
        });
    }
    let off_s = offset.to_string();
    let lim_s = limit.to_string();
    cached_api_fetch(
        "search_works",
        &[
            ("ct", ct.key_prefix()),
            ("q", q),
            ("offset", &off_s),
            ("limit", &lim_s),
            ("t2s", bool_flag(settings.convert_t2s)),
        ],
        force_refresh,
        || fetch_search_works_network(settings, ct, q, offset, limit),
    )
}

pub fn search_works(
    settings: &AppSettings,
    ct: ContentType,
    keyword: &str,
    offset: usize,
    limit: usize,
) -> Result<PagedWorks, String> {
    search_works_cached(settings, ct, keyword, offset, limit, false).map(|o| o.data)
}

fn fetch_search_works_network(
    settings: &AppSettings,
    ct: ContentType,
    keyword: &str,
    offset: usize,
    limit: usize,
) -> Result<PagedWorks, String> {
    let q = keyword.trim();
    if q.is_empty() {
        return Ok(PagedWorks::default());
    }
    let t2s = settings.convert_t2s;
    let lim_s = limit.to_string();
    let off_s = offset.to_string();
    match ct {
        ContentType::Manga => {
            let params = [
                ("platform", "3"),
                ("q", q),
                ("limit", &lim_s),
                ("offset", &off_s),
                ("free_type", "1"),
                ("_update", "true"),
            ];
            let r = hot_get(settings, "/api/v3/search/comic", &params)
                .or_else(|_| api_get(settings, "/api/v3/search/comic", &params))?;
            Ok(parse_paged(&r, ContentType::Manga, None, offset, limit, t2s))
        }
        ContentType::Novel => {
            let r = api_get(
                settings,
                "/api/v3/search/books",
                &[("q", q), ("q_type", ""), ("limit", &lim_s), ("offset", &off_s)],
            )?;
            Ok(parse_paged(&r, ContentType::Novel, None, offset, limit, t2s))
        }
    }
}

pub fn get_work_detail_cached(
    settings: &AppSettings,
    ct: ContentType,
    path_word: &str,
    force_refresh: bool,
) -> Result<FetchOutcome<WorkDetail>, String> {
    cached_api_fetch(
        "work_detail",
        &[
            ("ct", ct.key_prefix()),
            ("pw", path_word),
            ("t2s", bool_flag(settings.convert_t2s)),
        ],
        force_refresh,
        || fetch_work_detail_network(settings, ct, path_word),
    )
}

pub fn get_work_detail(
    settings: &AppSettings,
    ct: ContentType,
    path_word: &str,
) -> Result<WorkDetail, String> {
    get_work_detail_cached(settings, ct, path_word, false).map(|o| o.data)
}

fn fetch_work_detail_network(
    settings: &AppSettings,
    ct: ContentType,
    path_word: &str,
) -> Result<WorkDetail, String> {
    let t2s = settings.convert_t2s;
    let enc = encode_query_component(path_word);
    match ct {
        ContentType::Manga => {
            let r = hot_get(settings, &format!("/api/v3/comic2/{enc}"), &[("platform", "3")])
                .or_else(|_| api_get(settings, &format!("/api/v3/comic2/{enc}"), &[]))?;
            let comic = r.get("comic").unwrap_or(&r);
            let mut groups: Vec<ChapterGroupMeta> = r
                .get("groups")
                .and_then(Value::as_object)
                .map(|m| {
                    m.iter()
                        .map(|(k, v)| ChapterGroupMeta {
                            path_word: {
                                let pw = s_val(v, "path_word");
                                if pw.is_empty() { k.clone() } else { pw }
                            },
                            name: cv(
                                &{
                                    let n = s_val(v, "name");
                                    if n.is_empty() { k.clone() } else { n }
                                },
                                t2s,
                            ),
                            count: i_val(v, "count"),
                        })
                        .collect()
                })
                .unwrap_or_default();
            if groups.is_empty() {
                groups.push(ChapterGroupMeta {
                    path_word: "default".into(),
                    name: "默认".into(),
                    count: 0,
                });
            }
            let last_obj = comic.get("last_chapter");
            Ok(WorkDetail {
                content_type: ContentType::Manga,
                path_word: s_val(comic, "path_word"),
                title: cv(&s_val(comic, "name"), t2s),
                alias: cv(&s_val(comic, "alias"), t2s),
                cover: s_val(comic, "cover"),
                brief: cv(&s_val(comic, "brief"), t2s),
                authors: comic
                    .get("author")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .map(|o| TagItem {
                                name: cv(&s_val(o, "name"), t2s),
                                path_word: s_val(o, "path_word"),
                                count: 0,
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                themes: comic
                    .get("theme")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .map(|o| TagItem {
                                name: cv(&s_val(o, "name"), t2s),
                                path_word: s_val(o, "path_word"),
                                count: 0,
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                status_display: comic
                    .get("status")
                    .map(|o| cv(&s_val(o, "display"), t2s))
                    .unwrap_or_default(),
                region_display: comic
                    .get("region")
                    .map(|o| cv(&s_val(o, "display"), t2s))
                    .unwrap_or_default(),
                popular: i_val(comic, "popular"),
                updated_at: s_val(comic, "datetime_updated"),
                last_chapter_id: last_obj.map(|o| s_val(o, "uuid")).filter(|s| !s.is_empty()),
                last_chapter_name: last_obj
                    .map(|o| cv(&s_val(o, "name"), t2s))
                    .filter(|s| !s.is_empty()),
                groups,
            })
        }
        ContentType::Novel => {
            let r = api_get(settings, &format!("/api/v3/book/{enc}"), &[])?;
            let book = r.get("book").unwrap_or(&r);
            let last_obj = book.get("last_chapter");
            Ok(WorkDetail {
                content_type: ContentType::Novel,
                path_word: s_val(book, "path_word"),
                title: cv(&s_val(book, "name"), t2s),
                alias: String::new(),
                cover: s_val(book, "cover"),
                brief: cv(&s_val(book, "brief"), t2s),
                authors: book
                    .get("author")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .map(|o| TagItem {
                                name: cv(&s_val(o, "name"), t2s),
                                path_word: s_val(o, "path_word"),
                                count: 0,
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                themes: book
                    .get("theme")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .map(|o| TagItem {
                                name: cv(&s_val(o, "name"), t2s),
                                path_word: s_val(o, "path_word"),
                                count: 0,
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                status_display: book
                    .get("status")
                    .map(|o| cv(&s_val(o, "display"), t2s))
                    .unwrap_or_default(),
                region_display: book
                    .get("region")
                    .map(|o| cv(&s_val(o, "display"), t2s))
                    .unwrap_or_default(),
                popular: i_val(book, "popular"),
                updated_at: s_val(book, "datetime_updated"),
                last_chapter_id: last_obj.map(|o| s_val(o, "id")).filter(|s| !s.is_empty()),
                last_chapter_name: last_obj
                    .map(|o| cv(&s_val(o, "name"), t2s))
                    .filter(|s| !s.is_empty()),
                groups: vec![ChapterGroupMeta {
                    path_word: "volumes".into(),
                    name: "分卷目录".into(),
                    count: 0,
                }],
            })
        }
    }
}

pub fn get_chapters_cached(
    settings: &AppSettings,
    ct: ContentType,
    path_word: &str,
    group: &str,
    force_refresh: bool,
) -> Result<FetchOutcome<Vec<ChapterItem>>, String> {
    let g = if group.is_empty() { "default" } else { group };
    cached_api_fetch(
        "chapters",
        &[
            ("ct", ct.key_prefix()),
            ("pw", path_word),
            ("group", g),
            ("t2s", bool_flag(settings.convert_t2s)),
        ],
        force_refresh,
        || fetch_chapters_network(settings, ct, path_word, group),
    )
}

pub fn get_chapters(
    settings: &AppSettings,
    ct: ContentType,
    path_word: &str,
    group: &str,
) -> Result<Vec<ChapterItem>, String> {
    get_chapters_cached(settings, ct, path_word, group, false).map(|o| o.data)
}

fn fetch_chapters_network(
    settings: &AppSettings,
    ct: ContentType,
    path_word: &str,
    group: &str,
) -> Result<Vec<ChapterItem>, String> {
    let t2s = settings.convert_t2s;
    let enc = encode_query_component(path_word);
    match ct {
        ContentType::Manga => {
            let enc_g = encode_query_component(if group.is_empty() { "default" } else { group });
            let path = format!("/api/v3/comic/{enc}/group/{enc_g}/chapters");
            let mut all = Vec::new();
            let mut offset = 0usize;
            let limit = 100usize;
            for _ in 0..20 {
                let lim_s = limit.to_string();
                let off_s = offset.to_string();
                let r = hot_get(settings, &path, &[("limit", &lim_s), ("offset", &off_s)])
                    .or_else(|_| api_get(settings, &path, &[("limit", &lim_s), ("offset", &off_s)]))?;
                let list = r.get("list").and_then(Value::as_array).cloned().unwrap_or_default();
                let total = i_val(&r, "total") as usize;
                let batch_len = list.len();
                for o in list {
                    let id = s_val(&o, "uuid");
                    if id.is_empty() {
                        continue;
                    }
                    all.push(ChapterItem {
                        id,
                        name: cv(&s_val(&o, "name"), t2s),
                        index: i_val(&o, "index"),
                        size: i_val(&o, "size"),
                        group_path_word: group.to_owned(),
                        prev_id: Some(s_val(&o, "prev")).filter(|s| !s.is_empty()),
                        next_id: Some(s_val(&o, "next")).filter(|s| !s.is_empty()),
                        updated_at: s_val(&o, "datetime_created"),
                    });
                }
                if batch_len == 0 || all.len() >= total || batch_len < limit {
                    break;
                }
                offset += batch_len;
            }
            Ok(all)
        }
        ContentType::Novel => {
            let r = api_get(settings, &format!("/api/v3/book/{enc}/volumes"), &[])?;
            let list = r
                .get("list")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|o| {
                            let id = s_val(o, "id");
                            if id.is_empty() {
                                return None;
                            }
                            Some(ChapterItem {
                                id,
                                name: cv(&s_val(o, "name"), t2s),
                                index: i_val(o, "index"),
                                size: i_val(o, "count"),
                                group_path_word: "volumes".into(),
                                prev_id: Some(s_val(o, "prev")).filter(|s| !s.is_empty()),
                                next_id: Some(s_val(o, "next")).filter(|s| !s.is_empty()),
                                updated_at: String::new(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            Ok(list)
        }
    }
}

pub fn get_manga_chapter_pages_cached(
    settings: &AppSettings,
    path_word: &str,
    chapter_id: &str,
    force_refresh: bool,
) -> Result<FetchOutcome<Vec<String>>, String> {
    let cdn = settings.cdn_region.to_string();
    cached_api_fetch(
        "manga_chapter_pages",
        &[("pw", path_word), ("cid", chapter_id), ("cdn", &cdn)],
        force_refresh,
        || fetch_manga_chapter_pages_network(settings, path_word, chapter_id),
    )
}

pub fn get_manga_chapter_pages(
    settings: &AppSettings,
    path_word: &str,
    chapter_id: &str,
) -> Result<Vec<String>, String> {
    get_manga_chapter_pages_cached(settings, path_word, chapter_id, false).map(|o| o.data)
}

fn fetch_manga_chapter_pages_network(
    settings: &AppSettings,
    path_word: &str,
    chapter_id: &str,
) -> Result<Vec<String>, String> {
    let enc = encode_query_component(path_word);
    let chap = encode_query_component(chapter_id);

    let parse_pages = |r: &Value| -> Vec<String> {
        let ch = r.get("chapter").unwrap_or(r);
        let raw_urls: Vec<String> = ch
            .get("contents")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|o| s_val(o, "url"))
                    .filter(|u| !u.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let words: Vec<i64> = ch
            .get("words")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_i64).collect())
            .unwrap_or_default();
        if words.len() == raw_urls.len() && !words.is_empty() {
            let mut paired: Vec<(i64, String)> = words.into_iter().zip(raw_urls).collect();
            paired.sort_by_key(|(w, _)| *w);
            paired.into_iter().map(|(_, u)| u).collect()
        } else {
            raw_urls
        }
    };

    // 1) Fast HOT mirror
    if let Ok(r) = hot_get(
        settings,
        &format!("/api/v3/comic/{enc}/chapter/{chap}"),
        &[("platform", "3")],
    ) {
        let pages = parse_pages(&r);
        if !pages.is_empty() {
            return Ok(pages);
        }
    }

    // 2) Copy API v3
    if let Ok(r) = api_get(settings, &format!("/api/v3/comic/{enc}/chapter2/{chap}"), &[])
        .or_else(|_| api_get(settings, &format!("/api/v3/comic/{enc}/chapter/{chap}"), &[]))
    {
        let pages = parse_pages(&r);
        if !pages.is_empty() {
            return Ok(pages);
        }
    }

    // 3) Web AES decrypt fallback
    let html = fetch_web_html(settings, &format!("/comic/{enc}/chapter/{chap}"))?;
    let cct = Regex::new(r#"var\s+cct\s*=\s*['"]([^'"]+)['"]"#)
        .ok()
        .and_then(|re| re.captures(&html))
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_owned())
        .ok_or_else(|| "网页缺少章节密钥 cct".to_owned())?;
    let content_key = Regex::new(r#"var\s+contentKey\s*=\s*['"]([^'"]+)['"]"#)
        .ok()
        .and_then(|re| re.captures(&html))
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_owned())
        .ok_or_else(|| "网页缺少章节密文 contentKey".to_owned())?;
    let plain = decrypt_copy_web_aes(&content_key, &cct)?;
    let arr: Value =
        serde_json::from_str(&plain).map_err(|e| format!("解密后章节 JSON 解析失败: {e}"))?;
    let pages: Vec<String> = arr
        .as_array()
        .map(|a| {
            a.iter()
                .map(|o| s_val(o, "url"))
                .filter(|u| !u.is_empty())
                .collect()
        })
        .unwrap_or_default();
    if pages.is_empty() {
        return Err("未能获取漫画章节图片".to_owned());
    }
    Ok(pages)
}

fn decode_numeric_refs(input: &str) -> String {
    if !input.contains("&#") {
        return input.to_owned();
    }
    let re = Regex::new(r"&#(?:([0-9]+)|[xX]([0-9a-fA-F]+));").expect("valid ref regex");
    re.replace_all(input, |caps: &regex_lite::Captures<'_>| {
        let cp = caps
            .get(1)
            .and_then(|m| m.as_str().parse::<u32>().ok())
            .or_else(|| caps.get(2).and_then(|m| u32::from_str_radix(m.as_str(), 16).ok()));
        match cp.and_then(char::from_u32) {
            Some(c) if (c as u32) >= 0x20 => c.to_string(),
            _ => caps.get(0).map(|m| m.as_str()).unwrap_or("").to_owned(),
        }
    })
    .into_owned()
}

pub fn get_novel_volume_content(
    settings: &AppSettings,
    path_word: &str,
    volume_id: &str,
) -> Result<Vec<NovelBlock>, String> {
    let cache_key = novel_volume_cache_key(path_word, volume_id, settings.convert_t2s);
    if let Some(c) = cache::global() {
        if let Some(bytes) = c.get_content(&cache_key) {
            if let Ok(blocks) = serde_json::from_slice::<Vec<NovelBlock>>(&bytes) {
                return Ok(blocks);
            }
        }
    }
    let blocks = fetch_novel_volume_content_network(settings, path_word, volume_id)?;
    if let Some(c) = cache::global() {
        if let Ok(bytes) = serde_json::to_vec(&blocks) {
            c.put_content(&cache_key, "json", &bytes);
        }
    }
    Ok(blocks)
}

fn fetch_novel_volume_content_network(
    settings: &AppSettings,
    path_word: &str,
    volume_id: &str,
) -> Result<Vec<NovelBlock>, String> {
    let enc = encode_query_component(path_word);
    let vid = encode_query_component(volume_id);
    let r = api_get(settings, &format!("/api/v3/book/{enc}/volume/{vid}"), &[])?;
    let vol = r.get("volume").unwrap_or(&r);
    let txt_addr = s_val(vol, "txt_addr");
    if txt_addr.is_empty() {
        return Err("该轻小说分卷暂不可用或需要登录解锁".to_owned());
    }
    let enc_name = s_val(vol, "txt_encoding").to_ascii_lowercase();
    let bytes = fetch_bytes(settings, &txt_addr)?;
    let decoded = if enc_name.contains("gb") || enc_name.contains("936") {
        let (cow, _, _) = encoding_rs::GB18030.decode(&bytes);
        cow.into_owned()
    } else if let Ok(s) = std::str::from_utf8(&bytes) {
        s.trim_start_matches('\u{FEFF}').to_owned()
    } else {
        let (cow, _, _) = encoding_rs::GB18030.decode(&bytes);
        cow.into_owned()
    };

    let normalized = decoded.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalized.lines().collect();
    let entries = vol.get("contents").and_then(Value::as_array);

    let mut blocks = Vec::new();
    let mut offset = 0usize;

    if let Some(arr) = entries.filter(|a| !a.is_empty()) {
        for e in arr {
            let name = s_val(e, "name").trim().to_owned();
            if !name.is_empty() {
                let len = name.chars().count();
                blocks.push(NovelBlock::Heading {
                    text: name,
                    char_offset: offset,
                });
                offset += len;
            }
            let ctype = i_val(e, "content_type");
            if ctype == 1 {
                let start = (i_val(e, "start_lines").max(0) as usize).min(lines.len());
                let end = (i_val(e, "end_lines").max(0) as usize).clamp(start, lines.len());
                for &raw in &lines[start..end] {
                    let clean = decode_numeric_refs(raw).trim().to_owned();
                    if !clean.is_empty() {
                        let len = clean.chars().count();
                        blocks.push(NovelBlock::Paragraph {
                            text: clean,
                            char_offset: offset,
                        });
                        offset += len + 1;
                    }
                }
            } else if ctype == 2 {
                let img_url = s_val(e, "content").trim().to_owned();
                if !img_url.is_empty() {
                    blocks.push(NovelBlock::Illustration {
                        src: img_url,
                        char_offset: offset,
                    });
                    offset += 1;
                }
            }
        }
    } else {
        for raw in lines {
            let clean = decode_numeric_refs(raw).trim().to_owned();
            if !clean.is_empty() {
                let len = clean.chars().count();
                blocks.push(NovelBlock::Paragraph {
                    text: clean,
                    char_offset: offset,
                });
                offset += len + 1;
            }
        }
    }

    Ok(blocks)
}

/// Tests latency of HOT manga mirrors and official API hosts sequentially/quickly for the Network Toolbox.
pub fn test_all_nodes(settings: &AppSettings) -> Vec<NodeSpeedResult> {
    let agent = build_agent(settings, 6);
    let mut targets: Vec<(&'static str, String, &'static str)> = Vec::new();
    for &h in HOT_MANGA_HOSTS {
        targets.push(("HOT 镜像", h.to_owned(), "/api/v3/comics?free_type=1&limit=1&offset=0"));
    }
    if !settings.api_host.trim().is_empty()
        && !PRESET_API_HOSTS.contains(&settings.api_host.trim())
    {
        targets.push(("主站 API", settings.api_host.trim().to_owned(), "/api/v3/books?limit=1&offset=0&platform=3"));
    }
    for &h in PRESET_API_HOSTS {
        targets.push(("主站 API", h.to_owned(), "/api/v3/books?limit=1&offset=0&platform=3"));
    }

    let handles: Vec<_> = targets
        .into_iter()
        .map(|(channel, host, path)| {
            let agent = agent.clone();
            std::thread::spawn(move || {
                let url = format!("https://{host}{path}");
                let start = Instant::now();
                let res = agent
                    .get(&url)
                    .header("User-Agent", HOT_UA)
                    .header("Accept", "application/json")
                    .header("platform", "3")
                    .call();
                match res {
                    Ok(r) if r.status().as_u16() < 500 => {
                        let ms = start.elapsed().as_millis() as u64;
                        mark_host_healthy(&host, ms);
                        NodeSpeedResult {
                            host,
                            channel,
                            latency_ms: Some(ms),
                            error: None,
                        }
                    }
                    Ok(r) => NodeSpeedResult {
                        host,
                        channel,
                        latency_ms: None,
                        error: Some(format!("HTTP {}", r.status().as_u16())),
                    },
                    Err(e) => NodeSpeedResult {
                        host,
                        channel,
                        latency_ms: None,
                        error: Some(e.to_string()),
                    },
                }
            })
        })
        .collect();

    let mut results: Vec<NodeSpeedResult> = handles
        .into_iter()
        .filter_map(|h| h.join().ok())
        .collect();
    results.sort_by_key(|r| r.latency_ms.unwrap_or(u64::MAX));
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numeric_refs_decode_cleanly() {
        assert_eq!(decode_numeric_refs("Hello &#x4E16;&#30028;!"), "Hello 世界!");
    }

    #[test]
    fn unwrap_results_validates_code() {
        let ok = unwrap_results(r#"{"code":200,"results":{"total":1}}"#).unwrap();
        assert_eq!(i_val(&ok, "total"), 1);
        assert!(unwrap_results(r#"{"code":210,"message":"rate limit"}"#).is_err());
    }
}
