//! HTTP/SOCKS5 client, dual-channel host health circuit breaker, and node speed tester.

use std::collections::HashMap;
use std::io::Read;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use crate::SyncMutex as Mutex;
use serde_json::Value;

use crate::db::models::{AppSettings, NodeSpeedResult, ProxyMode};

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
        if let Some(st) = map.get(&h)
            && st.cooldown_until.is_some_and(|until| until > now)
        {
            cooling.push(h);
            continue;
        }
        healthy.push(h);
    }
    healthy.sort_by_key(|h| {
        map.get(h)
            .map(|s| {
                if s.latency_ms == 0 {
                    u64::MAX / 2
                } else {
                    s.latency_ms
                }
            })
            .unwrap_or(u64::MAX / 2)
    });
    healthy.extend(cooling);
    healthy
}

const MAX_CACHED_AGENTS: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct AgentCacheKey {
    proxy_mode: ProxyMode,
    proxy_host: String,
    proxy_port: u16,
    timeout_secs: u64,
}

impl AgentCacheKey {
    fn from_settings(settings: &AppSettings, timeout_secs: u64) -> Self {
        let host = settings.proxy_host.trim();
        if settings.proxy_mode == ProxyMode::None || host.is_empty() {
            Self {
                proxy_mode: ProxyMode::None,
                proxy_host: String::new(),
                proxy_port: 0,
                timeout_secs,
            }
        } else {
            Self {
                proxy_mode: settings.proxy_mode,
                proxy_host: host.to_owned(),
                proxy_port: settings.proxy_port,
                timeout_secs,
            }
        }
    }
}

static AGENT_POOL: LazyLock<Mutex<HashMap<AgentCacheKey, Arc<ureq::Agent>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn build_agent_uncached(key: &AgentCacheKey) -> ureq::Agent {
    let connect_secs = key.timeout_secs.clamp(5, 15);
    let recv_resp_secs = key.timeout_secs.max(20);
    let recv_body_secs = key.timeout_secs.max(45);
    let mut cfg = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(connect_secs)))
        .timeout_recv_response(Some(Duration::from_secs(recv_resp_secs)))
        .timeout_recv_body(Some(Duration::from_secs(recv_body_secs)))
        .http_status_as_error(false);
    if key.proxy_mode != ProxyMode::None && !key.proxy_host.is_empty() {
        let scheme = match key.proxy_mode {
            ProxyMode::Http => "http",
            ProxyMode::Socks5 => "socks5",
            ProxyMode::None => "",
        };
        let uri = format!("{scheme}://{}:{}", key.proxy_host, key.proxy_port);
        if let Ok(proxy) = ureq::Proxy::new(&uri) {
            cfg = cfg.proxy(Some(proxy));
        } else {
            cfg = cfg.proxy(None);
        }
    } else {
        cfg = cfg.proxy(None);
    }
    cfg.build().into()
}

fn get_or_build_agent_arc(settings: &AppSettings, timeout_secs: u64) -> Arc<ureq::Agent> {
    let key = AgentCacheKey::from_settings(settings, timeout_secs);
    if let Some(existing) = AGENT_POOL.lock().get(&key).cloned() {
        return existing;
    }
    let built = Arc::new(build_agent_uncached(&key));
    let mut pool = AGENT_POOL.lock();
    if let Some(existing) = pool.get(&key).cloned() {
        return existing;
    }
    if pool.len() >= MAX_CACHED_AGENTS {
        pool.clear();
    }
    pool.insert(key, Arc::clone(&built));
    built
}

fn get_agent(settings: &AppSettings, timeout_secs: u64) -> ureq::Agent {
    (*get_or_build_agent_arc(settings, timeout_secs)).clone()
}

fn utc8_date_string() -> String {
    let utc = chrono::Utc::now() + chrono::Duration::hours(8);
    utc.format("%Y.%m.%d").to_string()
}

pub(super) fn encode_query_component(s: &str) -> String {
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

pub(super) fn unwrap_results(body: &str) -> Result<Value, String> {
    let root: Value = serde_json::from_str(body).map_err(|e| format!("JSON 解析失败: {e}"))?;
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

pub(super) fn hot_get(
    settings: &AppSettings,
    path: &str,
    params: &[(&str, &str)],
) -> Result<Value, String> {
    let agent = get_agent(settings, 12);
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

pub(super) fn api_get(
    settings: &AppSettings,
    path: &str,
    params: &[(&str, &str)],
) -> Result<Value, String> {
    let agent = get_agent(settings, 15);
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
    let agent = get_agent(settings, 25);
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

pub(super) fn fetch_web_html(settings: &AppSettings, path: &str) -> Result<String, String> {
    let agent = get_agent(settings, 15);
    let candidates = ordered_candidates(&settings.web_host, PRESET_WEB_HOSTS);
    for host in candidates {
        let url = format!("https://{host}{path}");
        if let Ok(mut r) = agent
            .get(&url)
            .header("User-Agent", WEB_UA)
            .header("Accept", "text/html,application/xhtml+xml,*/*;q=0.8")
            .call()
            && r.status().as_u16() < 400
            && let Ok(html) = r.body_mut().read_to_string()
            && html.len() > 500
        {
            return Ok(html);
        }
    }
    Err("无法访问拷贝网页端".to_owned())
}

/// Tests latency of HOT manga mirrors and official API hosts concurrently for the Network Toolbox.
pub fn test_all_nodes(settings: &AppSettings) -> Vec<NodeSpeedResult> {
    let agent = get_agent(settings, 6);
    let mut targets: Vec<(&'static str, String, &'static str)> = Vec::new();
    for &h in HOT_MANGA_HOSTS {
        targets.push((
            "HOT 镜像",
            h.to_owned(),
            "/api/v3/comics?free_type=1&limit=1&offset=0",
        ));
    }
    if !settings.api_host.trim().is_empty() && !PRESET_API_HOSTS.contains(&settings.api_host.trim())
    {
        targets.push((
            "主站 API",
            settings.api_host.trim().to_owned(),
            "/api/v3/books?limit=1&offset=0&platform=3",
        ));
    }
    for &h in PRESET_API_HOSTS {
        targets.push((
            "主站 API",
            h.to_owned(),
            "/api/v3/books?limit=1&offset=0&platform=3",
        ));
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
                    Ok(mut r) if r.status().as_u16() < 400 => {
                        let status = r.status().as_u16();
                        let body = r.body_mut().read_to_string().unwrap_or_default();
                        // A low-latency TLS + headers round-trip is not a healthy node:
                        // require a real 200 payload (`code == 200`, non-empty `results`).
                        match unwrap_results(&body) {
                            Ok(_) => {
                                let ms = start.elapsed().as_millis() as u64;
                                mark_host_healthy(&host, ms);
                                NodeSpeedResult {
                                    host,
                                    channel,
                                    latency_ms: Some(ms),
                                    error: None,
                                }
                            }
                            Err(e) => {
                                mark_host_failed(&host);
                                NodeSpeedResult {
                                    host,
                                    channel,
                                    latency_ms: None,
                                    error: Some(format!("HTTP {status}: {e}")),
                                }
                            }
                        }
                    }
                    Ok(r) => {
                        mark_host_failed(&host);
                        NodeSpeedResult {
                            host,
                            channel,
                            latency_ms: None,
                            error: Some(format!("HTTP {}", r.status().as_u16())),
                        }
                    }
                    Err(e) => {
                        mark_host_failed(&host);
                        NodeSpeedResult {
                            host,
                            channel,
                            latency_ms: None,
                            error: Some(e.to_string()),
                        }
                    }
                }
            })
        })
        .collect();

    let mut results: Vec<NodeSpeedResult> =
        handles.into_iter().filter_map(|h| h.join().ok()).collect();
    results.sort_by_key(|r| r.latency_ms.unwrap_or(u64::MAX));
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_pool_reuses_by_normalized_proxy_and_timeout_with_bound() {
        let s1 = AppSettings {
            proxy_mode: ProxyMode::None,
            proxy_host: "ignored.example".to_owned(),
            proxy_port: 1080,
            ..Default::default()
        };

        let s2 = AppSettings {
            proxy_mode: ProxyMode::None,
            proxy_host: String::new(),
            proxy_port: 7890,
            ..Default::default()
        };

        let a1 = get_or_build_agent_arc(&s1, 15);
        let a2 = get_or_build_agent_arc(&s2, 15);
        assert!(
            Arc::ptr_eq(&a1, &a2),
            "direct mode should normalize proxy fields"
        );

        let a_other_timeout = get_or_build_agent_arc(&s1, 25);
        assert!(!Arc::ptr_eq(&a1, &a_other_timeout));

        let s_http = AppSettings {
            proxy_mode: ProxyMode::Http,
            proxy_host: " 127.0.0.1 ".to_owned(),
            proxy_port: 7890,
            ..Default::default()
        };

        let mut s_http_trimmed = s_http.clone();
        s_http_trimmed.proxy_host = "127.0.0.1".to_owned();

        let p1 = get_or_build_agent_arc(&s_http, 15);
        let p2 = get_or_build_agent_arc(&s_http_trimmed, 15);
        assert!(
            Arc::ptr_eq(&p1, &p2),
            "trimmed proxy host should share pooled agent"
        );
        assert!(!Arc::ptr_eq(&a1, &p1));

        for idx in 0..=MAX_CACHED_AGENTS + 4 {
            let s = AppSettings {
                proxy_mode: ProxyMode::Socks5,
                proxy_host: format!("127.0.0.{}", (idx % 200) + 1),
                proxy_port: 10000 + idx as u16,
                ..Default::default()
            };
            let _ = get_or_build_agent_arc(&s, 15);
        }
        assert!(AGENT_POOL.lock().len() <= MAX_CACHED_AGENTS);
    }
}
