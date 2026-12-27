//! HTTP/SOCKS5 client, dual-channel host health circuit breaker, and node speed tester.

use std::collections::HashMap;
use std::io::Read;
use std::net::{IpAddr, ToSocketAddrs};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use crate::SyncMutex as Mutex;
use serde_json::Value;

use crate::db::models::{AppSettings, NodeSpeedResult, ProxyMode};

const MAX_API_BODY_BYTES: u64 = 4 * 1024 * 1024;
const MAX_WEB_HTML_BYTES: u64 = 8 * 1024 * 1024;
const MAX_IMAGE_BODY_BYTES: u64 = 50 * 1024 * 1024;
const MAX_REDIRECT_HOPS: usize = 5;

fn msg(key: &'static str) -> &'static str {
    crate::i18n::t(bento::bento_locale_untracked(), key)
}

fn msgf(key: &'static str, args: &[(&str, &str)]) -> String {
    crate::i18n::tf(bento::bento_locale_untracked(), key, args)
}

/// Validates a custom host (optionally with `:port` or bracketed IPv6 literal).
/// Rejects empty strings, whitespace, control characters, schemes, paths, queries,
/// fragments, and userinfo (`@`).
pub(crate) fn is_valid_host(raw: &str) -> bool {
    let host = raw.trim();
    if host.is_empty() || host.len() > 255 {
        return false;
    }
    if host.contains("://")
        || host.chars().any(|c| {
            c.is_whitespace() || c.is_control() || matches!(c, '/' | '?' | '#' | '@' | '\\')
        })
    {
        return false;
    }
    if let Some(rest) = host.strip_prefix('[') {
        let Some((addr, after)) = rest.split_once(']') else {
            return false;
        };
        if addr.parse::<std::net::Ipv6Addr>().is_err() {
            return false;
        }
        return after.is_empty()
            || after
                .strip_prefix(':')
                .is_some_and(|p| p.parse::<u16>().is_ok_and(|n| n > 0));
    }
    let name = match host.rsplit_once(':') {
        Some((h, p)) if p.parse::<u16>().is_ok_and(|n| n > 0) => h,
        Some(_) => return false,
        None => host,
    };
    !name.is_empty()
        && !name.starts_with('.')
        && !name.ends_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.'))
}

fn is_blocked_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                // 100.64.0.0/10 CGNAT / shared address space
                || (o[0] == 100 && (64..=127).contains(&o[1]))
                // 0.0.0.0/8 "this network"
                || o[0] == 0
        }
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_blocked_ip(IpAddr::V4(mapped));
            }
            let segs = v6.segments();
            // Deprecated IPv4-compatible ::/96 and NAT64 well-known prefix 64:ff9b::/96
            let is_v4_compat = segs[0..6] == [0, 0, 0, 0, 0, 0];
            let is_nat64_well_known =
                segs[0] == 0x0064 && segs[1] == 0xff9b && segs[2..6] == [0, 0, 0, 0];
            if is_v4_compat || is_nat64_well_known {
                let embedded = std::net::Ipv4Addr::new(
                    (segs[6] >> 8) as u8,
                    segs[6] as u8,
                    (segs[7] >> 8) as u8,
                    segs[7] as u8,
                );
                if is_blocked_ip(IpAddr::V4(embedded)) {
                    return true;
                }
            }
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                // 64:ff9b:1::/48 local-use NAT64
                || (segs[0] == 0x0064 && segs[1] == 0xff9b && segs[2] == 0x0001)
                // fc00::/7 unique local
                || (segs[0] & 0xfe00) == 0xfc00
                // fe80::/10 link-local
                || (segs[0] & 0xffc0) == 0xfe80
        }
    }
}

fn split_http_scheme(url: &str) -> Option<(&'static str, &str)> {
    if url.len() >= 8 && url.is_char_boundary(8) && url[..8].eq_ignore_ascii_case("https://") {
        Some(("https", &url[8..]))
    } else if url.len() >= 7 && url.is_char_boundary(7) && url[..7].eq_ignore_ascii_case("http://")
    {
        Some(("http", &url[7..]))
    } else {
        None
    }
}

fn is_numeric_ipv4_label(label: &str) -> bool {
    if label.is_empty() {
        return false;
    }
    if let Some(hex) = label
        .strip_prefix("0x")
        .or_else(|| label.strip_prefix("0X"))
    {
        return !hex.is_empty() && u64::from_str_radix(hex, 16).is_ok();
    }
    label.bytes().all(|b| b.is_ascii_digit())
}

fn is_nonstandard_ipv4_alias(host: &str) -> bool {
    let parts: Vec<&str> = host.split('.').collect();
    !parts.is_empty() && parts.len() <= 4 && parts.iter().all(|p| is_numeric_ipv4_label(p))
}

fn parse_http_url_host_port(url: &str) -> Result<(String, String, u16), String> {
    let trimmed = url.trim();
    let (scheme, rest) =
        split_http_scheme(trimmed).ok_or_else(|| msg("ErrInvalidUrlScheme").to_owned())?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') || authority.chars().any(char::is_whitespace)
    {
        return Err(msg("ErrInvalidUrlHost").to_owned());
    }
    let default_port = if scheme == "https" { 443 } else { 80 };
    let (host, port) = if let Some(after_open) = authority.strip_prefix('[') {
        let (addr, tail) = after_open
            .split_once(']')
            .ok_or_else(|| msg("ErrInvalidUrlHost").to_owned())?;
        let port = if tail.is_empty() {
            default_port
        } else if let Some(p) = tail.strip_prefix(':') {
            p.parse::<u16>()
                .ok()
                .filter(|&n| n > 0)
                .ok_or_else(|| msg("ErrInvalidUrlHost").to_owned())?
        } else {
            return Err(msg("ErrInvalidUrlHost").to_owned());
        };
        (addr.to_owned(), port)
    } else if let Some((h, p)) = authority.rsplit_once(':') {
        let port = p
            .parse::<u16>()
            .ok()
            .filter(|&n| n > 0)
            .ok_or_else(|| msg("ErrInvalidUrlHost").to_owned())?;
        (h.to_owned(), port)
    } else {
        (authority.to_owned(), default_port)
    };
    if host.is_empty() {
        return Err(msg("ErrInvalidUrlHost").to_owned());
    }
    Ok((scheme.to_owned(), host, port))
}

fn validate_outbound_url(url: &str, check_dns: bool) -> Result<(), String> {
    let (_scheme, host, port) = parse_http_url_host_port(url)?;
    let host_trimmed = host.trim_end_matches('.');
    if host_trimmed.is_empty() {
        return Err(msg("ErrInvalidUrlHost").to_owned());
    }
    if let Ok(ip) = host_trimmed.parse::<IpAddr>() {
        if is_blocked_ip(ip) {
            return Err(msg("ErrBlockedTargetHost").to_owned());
        }
        return Ok(());
    }
    if host_trimmed.eq_ignore_ascii_case("localhost")
        || host_trimmed.to_ascii_lowercase().ends_with(".localhost")
        || is_nonstandard_ipv4_alias(host_trimmed)
    {
        return Err(msg("ErrBlockedTargetHost").to_owned());
    }
    if check_dns && let Ok(addrs) = (host_trimmed, port).to_socket_addrs() {
        for addr in addrs {
            if is_blocked_ip(addr.ip()) {
                return Err(msg("ErrBlockedTargetHost").to_owned());
            }
        }
    }
    Ok(())
}

fn resolve_redirect_url(current_url: &str, location: &str) -> Result<String, String> {
    let loc = location.trim();
    if loc.is_empty() {
        return Err(msg("ErrInvalidRedirect").to_owned());
    }
    if let Some((loc_scheme, loc_rest)) = split_http_scheme(loc) {
        return Ok(format!("{loc_scheme}://{loc_rest}"));
    }
    if loc.starts_with("//") {
        let (scheme, _, _) = parse_http_url_host_port(current_url)?;
        return Ok(format!("{scheme}:{loc}"));
    }
    let (scheme, rest) = split_http_scheme(current_url.trim())
        .ok_or_else(|| msg("ErrInvalidUrlScheme").to_owned())?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let origin = format!("{scheme}://{authority}");
    if loc.starts_with('/') {
        Ok(format!("{origin}{loc}"))
    } else {
        let path_part = rest.get(authority.len()..).unwrap_or("/");
        let path_no_q = path_part.split(['?', '#']).next().unwrap_or("/");
        let base_dir = path_no_q.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
        Ok(format!("{origin}{base_dir}/{loc}"))
    }
}

fn get_with_validated_redirects(
    agent: &ureq::Agent,
    initial_url: &str,
    check_dns: bool,
    headers: &[(&str, &str)],
    wrap_transport_err: bool,
) -> Result<ureq::http::Response<ureq::Body>, String> {
    let mut current_url = initial_url.trim().to_owned();
    for _hop in 0..=MAX_REDIRECT_HOPS {
        validate_outbound_url(&current_url, check_dns)?;
        let mut req = agent.get(&current_url);
        for &(k, v) in headers {
            req = req.header(k, v);
        }
        let resp = req.call().map_err(|e| {
            if wrap_transport_err {
                msgf("ErrDownloadFailed", &[("err", &e.to_string())])
            } else {
                e.to_string()
            }
        })?;
        let status = resp.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let loc = resp
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| msg("ErrInvalidRedirect").to_owned())?;
            current_url = resolve_redirect_url(&current_url, loc)?;
            continue;
        }
        return Ok(resp);
    }
    Err(msg("ErrTooManyRedirects").to_owned())
}

fn read_body_string_capped(
    resp: &mut ureq::http::Response<ureq::Body>,
    max_bytes: u64,
) -> Result<String, String> {
    let mut buf = Vec::new();
    resp.body_mut()
        .as_reader()
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|e| msgf("ErrReadResponse", &[("err", &e.to_string())]))?;
    if buf.len() as u64 > max_bytes {
        return Err(msg("ErrResponseTooLarge").to_owned());
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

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
    let trimmed = primary.trim();
    if is_valid_host(trimmed) {
        all.push(trimmed.to_owned());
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
    follow_redirects: bool,
}

impl AgentCacheKey {
    fn from_settings(settings: &AppSettings, timeout_secs: u64, follow_redirects: bool) -> Self {
        let host = settings.proxy_host.trim();
        if settings.proxy_mode == ProxyMode::None {
            Self {
                proxy_mode: ProxyMode::None,
                proxy_host: String::new(),
                proxy_port: 0,
                timeout_secs,
                follow_redirects,
            }
        } else {
            Self {
                proxy_mode: settings.proxy_mode,
                proxy_host: host.to_owned(),
                proxy_port: settings.proxy_port,
                timeout_secs,
                follow_redirects,
            }
        }
    }
}

static AGENT_POOL: LazyLock<Mutex<HashMap<AgentCacheKey, Arc<ureq::Agent>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn build_proxy_uri(mode: ProxyMode, host: &str, port: u16) -> Result<String, String> {
    let trimmed = host.trim();
    if trimmed.is_empty() || port == 0 {
        return Err(msg("ErrInvalidProxyConfig").to_owned());
    }
    if trimmed.contains("://")
        || trimmed
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '/' | '?' | '#' | '@'))
    {
        return Err(msg("ErrInvalidProxyConfig").to_owned());
    }
    let scheme = match mode {
        ProxyMode::Http => "http",
        ProxyMode::Socks5 => "socks5",
        ProxyMode::None => return Err(msg("ErrInvalidProxyConfig").to_owned()),
    };
    let host_part = if trimmed.contains(':') && !trimmed.starts_with('[') {
        if trimmed.parse::<std::net::Ipv6Addr>().is_err() {
            return Err(msg("ErrInvalidProxyConfig").to_owned());
        }
        format!("[{trimmed}]")
    } else {
        trimmed.to_owned()
    };
    Ok(format!("{scheme}://{host_part}:{port}"))
}

fn build_agent_uncached(key: &AgentCacheKey) -> Result<ureq::Agent, String> {
    let base_secs = key.timeout_secs.max(1);
    let connect_secs = base_secs.min(15);
    let recv_resp_secs = base_secs.min(60);
    let recv_body_secs = base_secs.saturating_mul(2).clamp(base_secs, 60);
    let mut cfg = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(connect_secs)))
        .timeout_recv_response(Some(Duration::from_secs(recv_resp_secs)))
        .timeout_recv_body(Some(Duration::from_secs(recv_body_secs)))
        .http_status_as_error(false);
    if !key.follow_redirects {
        cfg = cfg.max_redirects(0);
    }
    if key.proxy_mode != ProxyMode::None {
        let uri = build_proxy_uri(key.proxy_mode, &key.proxy_host, key.proxy_port)?;
        let proxy = ureq::Proxy::new(&uri)
            .map_err(|e| msgf("ErrInvalidProxyConfigDetail", &[("err", &e.to_string())]))?;
        cfg = cfg.proxy(Some(proxy));
    } else {
        cfg = cfg.proxy(None);
    }
    Ok(cfg.build().into())
}

#[cfg(test)]
fn get_or_build_agent_arc(
    settings: &AppSettings,
    timeout_secs: u64,
) -> Result<Arc<ureq::Agent>, String> {
    get_or_build_agent_arc_ex(settings, timeout_secs, true)
}

fn get_or_build_agent_arc_ex(
    settings: &AppSettings,
    timeout_secs: u64,
    follow_redirects: bool,
) -> Result<Arc<ureq::Agent>, String> {
    let key = AgentCacheKey::from_settings(settings, timeout_secs, follow_redirects);
    if let Some(existing) = AGENT_POOL.lock().get(&key).cloned() {
        return Ok(existing);
    }
    let built = Arc::new(build_agent_uncached(&key)?);
    let mut pool = AGENT_POOL.lock();
    if let Some(existing) = pool.get(&key).cloned() {
        return Ok(existing);
    }
    if pool.len() >= MAX_CACHED_AGENTS {
        pool.clear();
    }
    pool.insert(key, Arc::clone(&built));
    Ok(built)
}

fn get_agent_no_redirect(settings: &AppSettings, timeout_secs: u64) -> Result<ureq::Agent, String> {
    Ok((*get_or_build_agent_arc_ex(settings, timeout_secs, false)?).clone())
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
    let root: Value =
        serde_json::from_str(body).map_err(|e| msgf("ErrJsonParse", &[("err", &e.to_string())]))?;
    let code = root.get("code").and_then(Value::as_i64).unwrap_or(-1);
    if code != 200 {
        let msg_text = root
            .get("message")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                root.get("results")
                    .and_then(|r| r.get("detail"))
                    .and_then(Value::as_str)
            })
            .unwrap_or_else(|| msg("ErrApiError"));
        return Err(format!("{msg_text} (code={code})"));
    }
    root.get("results")
        .cloned()
        .ok_or_else(|| msg("ErrApiEmptyResults").to_owned())
}

pub(super) fn hot_get(
    settings: &AppSettings,
    path: &str,
    params: &[(&str, &str)],
) -> Result<Value, String> {
    let check_dns = settings.proxy_mode == ProxyMode::None;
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
        let resp = get_with_validated_redirects(&agent, &url, check_dns, &headers, false);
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
                        // Do not cool down the mirror for API-level errors (e.g., 404).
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
    let check_dns = settings.proxy_mode == ProxyMode::None;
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
        let resp = get_with_validated_redirects(&agent, &url, check_dns, &headers, false);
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
                        // Do not cool down the node for API-level errors (e.g., 404).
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
    let check_dns = settings.proxy_mode == ProxyMode::None;
    let agent = get_agent_no_redirect(settings, 25)?;
    let ua = format!("COPY/{DEFAULT_APP_VERSION}");
    let headers = [("User-Agent", ua.as_str()), ("Accept", "*/*")];
    let mut resp = get_with_validated_redirects(&agent, url, check_dns, &headers, true)?;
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
    let check_dns = settings.proxy_mode == ProxyMode::None;
    let agent = get_agent_no_redirect(settings, 15)?;
    let candidates = ordered_candidates(&settings.web_host, PRESET_WEB_HOSTS);
    let headers = [
        ("User-Agent", WEB_UA),
        ("Accept", "text/html,application/xhtml+xml,*/*;q=0.8"),
    ];
    for host in candidates {
        let url = format!("https://{host}{path}");
        if let Ok(mut r) = get_with_validated_redirects(&agent, &url, check_dns, &headers, false)
            && r.status().as_u16() < 400
            && let Ok(html) = read_body_string_capped(&mut r, MAX_WEB_HTML_BYTES)
            && html.len() > 500
        {
            return Ok(html);
        }
    }
    Err(msg("ErrWebUnreachable").to_owned())
}

/// Tests latency of HOT manga mirrors and official API hosts concurrently for the Network Toolbox.
pub fn test_all_nodes(settings: &AppSettings) -> Vec<NodeSpeedResult> {
    let check_dns = settings.proxy_mode == ProxyMode::None;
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
                let res = get_with_validated_redirects(&agent, &url, check_dns, &headers, false);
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

        let a1 = get_or_build_agent_arc(&s1, 15).unwrap();
        let a2 = get_or_build_agent_arc(&s2, 15).unwrap();
        assert!(
            Arc::ptr_eq(&a1, &a2),
            "direct mode should normalize proxy fields"
        );

        let a_other_timeout = get_or_build_agent_arc(&s1, 25).unwrap();
        assert!(!Arc::ptr_eq(&a1, &a_other_timeout));

        let s_http = AppSettings {
            proxy_mode: ProxyMode::Http,
            proxy_host: " 127.0.0.1 ".to_owned(),
            proxy_port: 7890,
            ..Default::default()
        };

        let mut s_http_trimmed = s_http.clone();
        s_http_trimmed.proxy_host = "127.0.0.1".to_owned();

        let p1 = get_or_build_agent_arc(&s_http, 15).unwrap();
        let p2 = get_or_build_agent_arc(&s_http_trimmed, 15).unwrap();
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
            let _ = get_or_build_agent_arc(&s, 15).unwrap();
        }
        assert!(AGENT_POOL.lock().len() <= MAX_CACHED_AGENTS);
    }

    #[test]
    fn validates_hosts_proxy_uris_and_ssrf_urls() {
        assert!(is_valid_host("api.copy202601.com"));
        assert!(is_valid_host("example.com:8443"));
        assert!(is_valid_host("[::1]:8080"));
        assert!(is_valid_host("[2001:db8::1]"));
        assert!(is_valid_host("[2001:db8::1]:8443"));
        assert!(!is_valid_host("2001:db8::1"));
        assert!(!is_valid_host("::1"));
        assert!(!is_valid_host(""));
        assert!(!is_valid_host("   "));
        assert!(!is_valid_host("https://api.example.com"));
        assert!(!is_valid_host("api.example.com/path"));
        assert!(!is_valid_host("api.example.com?x=1"));
        assert!(!is_valid_host("api.example.com#frag"));
        assert!(!is_valid_host("user@api.example.com"));
        assert!(!is_valid_host("api example.com"));

        assert_eq!(
            build_proxy_uri(ProxyMode::Http, "::1", 7890).unwrap(),
            "http://[::1]:7890"
        );
        assert_eq!(
            build_proxy_uri(ProxyMode::Socks5, "127.0.0.1", 1080).unwrap(),
            "socks5://127.0.0.1:1080"
        );
        assert!(build_proxy_uri(ProxyMode::Http, "", 7890).is_err());
        assert!(build_proxy_uri(ProxyMode::Http, "127.0.0.1", 0).is_err());

        let bad_proxy = AppSettings {
            proxy_mode: ProxyMode::Http,
            proxy_host: "bad host/path".to_owned(),
            proxy_port: 7890,
            ..Default::default()
        };
        assert!(get_or_build_agent_arc(&bad_proxy, 10).is_err());

        assert!(validate_outbound_url("file:///etc/passwd", false).is_err());
        assert!(validate_outbound_url("http://127.0.0.1/a.png", false).is_err());
        assert!(validate_outbound_url("http://10.0.0.1/a.png", false).is_err());
        assert!(validate_outbound_url("http://169.254.169.254/latest/meta-data", false).is_err());
        assert!(validate_outbound_url("http://[::1]/a.png", false).is_err());
        assert!(validate_outbound_url("http://localhost/a.png", false).is_err());
        assert!(validate_outbound_url("http://localhost./a.png", false).is_err());
        assert!(validate_outbound_url("http://sub.localhost./a.png", false).is_err());
        assert!(validate_outbound_url("https://user@example.com/a.png", false).is_err());
        assert!(validate_outbound_url("https://93.184.216.34/a.png", false).is_ok());

        // Non-standard / numeric / hex / octal / shorthand IPv4 aliases must be blocked
        assert!(validate_outbound_url("http://2130706433/a.png", false).is_err());
        assert!(validate_outbound_url("http://0x7f000001/a.png", false).is_err());
        assert!(validate_outbound_url("http://127.1/a.png", false).is_err());
        assert!(validate_outbound_url("http://0177.0.0.1/a.png", false).is_err());
        assert!(validate_outbound_url("http://0x7f.0.0.1/a.png", false).is_err());

        // IPv6 deprecated IPv4-compatible ::/96 and NAT64 64:ff9b::/96 embedded private IPv4
        assert!(validate_outbound_url("http://[::127.0.0.1]/a.png", false).is_err());
        assert!(validate_outbound_url("http://[::7f00:1]/a.png", false).is_err());
        assert!(validate_outbound_url("http://[64:ff9b::127.0.0.1]/a.png", false).is_err());
        assert!(validate_outbound_url("http://[64:ff9b::169.254.169.254]/a.png", false).is_err());
        assert!(validate_outbound_url("http://[64:ff9b:1::1]/a.png", false).is_err());
        assert!(validate_outbound_url("http://[64:ff9b::93.184.216.34]/a.png", false).is_ok());

        // Case-insensitive HTTP/HTTPS schemes and redirect validation
        assert!(validate_outbound_url("HTTPS://93.184.216.34/a.png", false).is_ok());
        assert!(validate_outbound_url("HTTP://127.0.0.1/a.png", false).is_err());
        assert!(validate_outbound_url("HTTPS://LOCALHOST./a.png", false).is_err());

        let redir_upper = resolve_redirect_url("HTTPS://93.184.216.34/start", "HTTP://127.0.0.1/x")
            .expect("should resolve uppercase scheme redirect");
        assert_eq!(redir_upper, "http://127.0.0.1/x");
        assert!(validate_outbound_url(&redir_upper, false).is_err());

        let redir_rel = resolve_redirect_url("HTTPS://93.184.216.34/a/b", "/c/d")
            .expect("should resolve relative redirect from uppercase scheme");
        assert_eq!(redir_rel, "https://93.184.216.34/c/d");
        assert!(validate_outbound_url(&redir_rel, false).is_ok());

        let redir_proto_rel = resolve_redirect_url("HTTPS://93.184.216.34/a", "//localhost./x")
            .expect("should resolve protocol-relative redirect");
        assert_eq!(redir_proto_rel, "https://localhost./x");
        assert!(validate_outbound_url(&redir_proto_rel, false).is_err());
    }
}
