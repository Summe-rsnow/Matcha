//! HTTP/SOCKS5 client, dual-channel host health circuit breaker, and node speed tester.

mod health;
mod security;

#[cfg(test)]
mod tests;

use std::io::Read;
use std::time::Instant;

use serde_json::Value;

use crate::db::models::{AppSettings, NodeSpeedResult};

pub use health::reset_host_health;
pub(super) use health::{encode_query_component, unwrap_results};
pub(crate) use security::is_valid_host;

use health::{
    build_url, get_agent_no_redirect, mark_host_failed, mark_host_healthy, ordered_candidates,
    utc8_date_string,
};
use security::{
    MAX_API_BODY_BYTES, MAX_IMAGE_BODY_BYTES, MAX_WEB_HTML_BYTES, get_with_validated_redirects,
    msg, msgf, read_body_string_capped,
};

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

pub(super) fn hot_get(
    settings: &AppSettings,
    path: &str,
    params: &[(&str, &str)],
) -> Result<Value, String> {
    let agent = get_agent_no_redirect(settings, 12)?;
    let candidates = ordered_candidates(HOT_MANGA_HOSTS[0], HOT_MANGA_HOSTS);
    let mut last_err = msg("ErrAllHotMirrorsDown").to_owned();
    let headers = [
        ("Accept", "application/json"),
        ("platform", "3"),
        ("User-Agent", HOT_UA),
        ("webp", "1"),
        ("version", "2024.04.28"),
        ("X-Requested-With", "com.manga2020.app"),
    ];
    for host in candidates.into_iter().take(3) {
        let url = build_url(&host, path, params);
        let start = Instant::now();
        let resp = get_with_validated_redirects(&agent, &url, &headers, false);
        match resp {
            Ok(mut r) => {
                let status = r.status().as_u16();
                let body = match read_body_string_capped(&mut r, MAX_API_BODY_BYTES) {
                    Ok(b) => b,
                    Err(e) => {
                        mark_host_failed(&host);
                        last_err = e;
                        continue;
                    }
                };
                if status == 429
                    || status >= 500
                    || (status >= 400 && body.trim_start().starts_with('<'))
                {
                    mark_host_failed(&host);
                    let status_s = status.to_string();
                    last_err = msgf(
                        "ErrMirrorRateLimited",
                        &[("host", &host), ("status", &status_s)],
                    );
                    continue;
                }
                match unwrap_results(&body) {
                    Ok(v) => {
                        mark_host_healthy(&host, start.elapsed().as_millis() as u64);
                        return Ok(v);
                    }
                    Err(e) => {
                        // Do not cool down the mirror or hammer fallback mirrors for definitive API errors.
                        if status == 404
                            || matches!(e.as_str(), s if s.contains("(code=404)")
                                || s.contains("(code=400)")
                                || s.contains("(code=401)")
                                || s.contains("(code=403)")
                                || s.contains("(code=410)"))
                        {
                            return Err(e);
                        }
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
    let agent = get_agent_no_redirect(settings, 15)?;
    let candidates = ordered_candidates(&settings.api_host, PRESET_API_HOSTS);
    let dt = utc8_date_string();
    let region = settings.cdn_region.to_string();
    let ua = format!("COPY/{DEFAULT_APP_VERSION}");
    let referer = format!("com.copymanga.app-{DEFAULT_APP_VERSION}");
    let mut last_err = msg("ErrAllApiNodesDown").to_owned();

    let mut full_params: Vec<(&str, &str)> = params.to_vec();
    if !full_params.iter().any(|(k, _)| *k == "platform") {
        full_params.push(("platform", "3"));
    }

    let headers = [
        ("User-Agent", ua.as_str()),
        ("Accept", "application/json"),
        ("source", "copyApp"),
        ("platform", "3"),
        ("version", DEFAULT_APP_VERSION),
        ("versioncode", DEFAULT_VERSION_CODE),
        ("region", region.as_str()),
        ("webp", "1"),
        ("Referer", referer.as_str()),
        ("dt", dt.as_str()),
        ("Authorization", "Token "),
    ];

    for host in candidates.into_iter().take(3) {
        let url = build_url(&host, path, &full_params);
        let start = Instant::now();
        let resp = get_with_validated_redirects(&agent, &url, &headers, false);
        match resp {
            Ok(mut r) => {
                let status = r.status().as_u16();
                let body = match read_body_string_capped(&mut r, MAX_API_BODY_BYTES) {
                    Ok(b) => b,
                    Err(e) => {
                        mark_host_failed(&host);
                        last_err = e;
                        continue;
                    }
                };
                if status == 429
                    || status >= 500
                    || (status >= 400 && body.trim_start().starts_with('<'))
                {
                    mark_host_failed(&host);
                    let status_s = status.to_string();
                    last_err = msgf(
                        "ErrApiNodeRateLimited",
                        &[("host", &host), ("status", &status_s)],
                    );
                    continue;
                }
                match unwrap_results(&body) {
                    Ok(v) => {
                        mark_host_healthy(&host, start.elapsed().as_millis() as u64);
                        return Ok(v);
                    }
                    Err(e) => {
                        // Do not cool down the node or hammer fallback nodes for definitive API errors.
                        if status == 404
                            || matches!(e.as_str(), s if s.contains("(code=404)")
                                || s.contains("(code=400)")
                                || s.contains("(code=401)")
                                || s.contains("(code=403)")
                                || s.contains("(code=410)"))
                        {
                            return Err(e);
                        }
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
    let agent = get_agent_no_redirect(settings, 25)?;
    let ua = format!("COPY/{DEFAULT_APP_VERSION}");
    let headers = [("User-Agent", ua.as_str()), ("Accept", "*/*")];
    let mut resp = get_with_validated_redirects(&agent, url, &headers, true)?;
    let status = resp.status().as_u16();
    if status >= 400 {
        let status_s = status.to_string();
        return Err(msgf("ErrDownloadHttpStatus", &[("status", &status_s)]));
    }
    let mut buf = Vec::new();
    resp.body_mut()
        .as_reader()
        .take(MAX_IMAGE_BODY_BYTES.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|e| msgf("ErrReadResponse", &[("err", &e.to_string())]))?;
    if buf.len() as u64 > MAX_IMAGE_BODY_BYTES {
        return Err(msg("ErrResponseTooLarge").to_owned());
    }
    Ok(buf)
}

pub(super) fn fetch_web_html(settings: &AppSettings, path: &str) -> Result<String, String> {
    let agent = get_agent_no_redirect(settings, 15)?;
    let candidates = ordered_candidates(&settings.web_host, PRESET_WEB_HOSTS);
    let headers = [
        ("User-Agent", WEB_UA),
        ("Accept", "text/html,application/xhtml+xml,*/*;q=0.8"),
    ];
    let mut last_err: Option<String> = None;
    for host in candidates.into_iter().take(4) {
        let url = format!("https://{host}{path}");
        match get_with_validated_redirects(&agent, &url, &headers, false) {
            Ok(mut r) => {
                let status = r.status().as_u16();
                if status >= 400 {
                    if status == 429 || status >= 500 {
                        mark_host_failed(&host);
                    }
                    last_err = Some(format!("{host}: HTTP {status}"));
                    continue;
                }
                match read_body_string_capped(&mut r, MAX_WEB_HTML_BYTES) {
                    Ok(html) if html.len() > 500 => return Ok(html),
                    Ok(_) => last_err = Some(format!("{host}: empty web response")),
                    Err(e) => {
                        mark_host_failed(&host);
                        last_err = Some(format!("{host}: {e}"));
                    }
                }
            }
            Err(e) => {
                mark_host_failed(&host);
                last_err = Some(format!("{host}: {e}"));
            }
        }
    }
    match last_err {
        Some(detail) => Err(format!("{} ({detail})", msg("ErrWebUnreachable"))),
        None => Err(msg("ErrWebUnreachable").to_owned()),
    }
}

/// Tests latency of HOT manga mirrors and official API hosts concurrently for the Network Toolbox.
pub fn test_all_nodes(settings: &AppSettings) -> Vec<NodeSpeedResult> {
    let agent = match get_agent_no_redirect(settings, 6) {
        Ok(a) => a,
        Err(e) => {
            return vec![NodeSpeedResult {
                host: settings.proxy_host.trim().to_owned(),
                channel: msg("NodeChannelApi"),
                latency_ms: None,
                error: Some(e),
            }];
        }
    };
    let mut targets: Vec<(&'static str, String, &'static str)> = Vec::new();
    for &h in HOT_MANGA_HOSTS {
        targets.push((
            msg("NodeChannelHot"),
            h.to_owned(),
            "/api/v3/comics?free_type=1&limit=1&offset=0",
        ));
    }
    let custom_api = settings.api_host.trim();
    if is_valid_host(custom_api) && !PRESET_API_HOSTS.contains(&custom_api) {
        targets.push((
            msg("NodeChannelApi"),
            custom_api.to_owned(),
            "/api/v3/books?limit=1&offset=0&platform=3",
        ));
    }
    for &h in PRESET_API_HOSTS {
        targets.push((
            msg("NodeChannelApi"),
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
                let headers = [
                    ("User-Agent", HOT_UA),
                    ("Accept", "application/json"),
                    ("platform", "3"),
                ];
                let res = get_with_validated_redirects(&agent, &url, &headers, false);
                match res {
                    Ok(mut r) if r.status().as_u16() < 400 => {
                        let status = r.status().as_u16();
                        let body = read_body_string_capped(&mut r, MAX_API_BODY_BYTES);
                        match body {
                            Ok(body) => match unwrap_results(&body) {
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
                                Err(e) => NodeSpeedResult {
                                    host,
                                    channel,
                                    latency_ms: None,
                                    error: Some(format!("HTTP {status}: {e}")),
                                },
                            },
                            Err(e) => {
                                mark_host_failed(&host);
                                NodeSpeedResult {
                                    host,
                                    channel,
                                    latency_ms: None,
                                    error: Some(e),
                                }
                            }
                        }
                    }
                    Ok(r) => {
                        let status = r.status().as_u16();
                        if status == 429 || status >= 500 {
                            mark_host_failed(&host);
                        }
                        NodeSpeedResult {
                            host,
                            channel,
                            latency_ms: None,
                            error: Some(format!("HTTP {status}")),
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
