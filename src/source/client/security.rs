//! Host/IP validation, SSRF redirect guarding, and DNS-pinning [SafeResolver].

use std::io::Read;
use std::net::{IpAddr, ToSocketAddrs};

use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::NextTimeout;

pub(super) const MAX_API_BODY_BYTES: u64 = 4 * 1024 * 1024;
pub(super) const MAX_WEB_HTML_BYTES: u64 = 8 * 1024 * 1024;
pub(super) const MAX_IMAGE_BODY_BYTES: u64 = 50 * 1024 * 1024;
const MAX_REDIRECT_HOPS: usize = 5;

pub(super) fn msg(key: &'static str) -> &'static str {
    crate::i18n::t(bento::bento_locale_untracked(), key)
}

pub(super) fn msgf(key: &'static str, args: &[(&str, &str)]) -> String {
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

pub(super) fn is_blocked_ip(ip: IpAddr) -> bool {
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
                // 192.0.2.0/24 TEST-NET-1, 198.51.100.0/24 TEST-NET-2, 203.0.113.0/24 TEST-NET-3
                || (o[0] == 192 && o[1] == 0 && o[2] == 2)
                || (o[0] == 198 && o[1] == 51 && o[2] == 100)
                || (o[0] == 203 && o[1] == 0 && o[2] == 113)
                // 198.18.0.0/15 benchmarking
                || (o[0] == 198 && (18..=19).contains(&o[1]))
                // 240.0.0.0/4 reserved for future use
                || o[0] >= 240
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
                // 2001:0000::/32 Teredo, 2001:0db8::/32 documentation, 2002::/16 6to4
                || (segs[0] == 0x2001 && segs[1] == 0x0000)
                || (segs[0] == 0x2001 && segs[1] == 0x0db8)
                || segs[0] == 0x2002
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

pub(super) fn validate_outbound_url(url: &str, check_dns: bool) -> Result<(), String> {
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

/// Authoritative DNS resolver for direct (non-proxied) `ureq` agents.
///
/// Resolves hostnames via `DefaultResolver` and rejects the entire resolution if *any*
/// returned address matches [`is_blocked_ip`] (preventing dual-record bypass). The exact
/// validated `SocketAddr` list is handed straight to `DefaultConnector`, eliminating the
/// DNS rebinding TOCTOU window between pre-flight check and connect.
///
/// Caveat: `ureq::unversioned::resolver` does not yet follow semver; guarded by unit tests
/// and the exact `~3.5.2` dependency pin in `Cargo.toml`.
#[derive(Debug, Default)]
pub(super) struct SafeResolver;

/// Returns `true` for virtual Fake-IP ranges commonly assigned by mobile/desktop
/// TUN VPN clients (Clash/Mihomo/sing-box/Shadowrocket): `198.18.0.0/15` (RFC 2544)
/// and `fc00::/18` (default IPv6 Fake-IP pool).
///
/// Only permitted when returned by OS DNS for a hostname inside [`SafeResolver`];
/// literal URLs targeting these ranges remain rejected by [`is_blocked_ip`].
pub(super) fn is_fake_ip_tun_addr(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            o[0] == 198 && (18..=19).contains(&o[1])
        }
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_fake_ip_tun_addr(IpAddr::V4(mapped));
            }
            let segs = v6.segments();
            segs[0] == 0xfc00 && (segs[1] & 0xc000) == 0
        }
    }
}

pub(super) fn validate_resolved_addrs(
    addrs: ResolvedSocketAddrs,
) -> Result<ResolvedSocketAddrs, ureq::Error> {
    if addrs.is_empty() {
        return Err(ureq::Error::HostNotFound);
    }
    for addr in addrs.iter() {
        let ip = addr.ip();
        if is_blocked_ip(ip) && !is_fake_ip_tun_addr(ip) {
            return Err(ureq::Error::Io(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                format!("{} ({ip})", msg("ErrBlockedTargetHost")),
            )));
        }
    }
    Ok(addrs)
}

impl Resolver for SafeResolver {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        if let Err(reason) = validate_outbound_url(&uri.to_string(), false) {
            return Err(ureq::Error::Io(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                reason,
            )));
        }
        let addrs = DefaultResolver::default().resolve(uri, config, timeout)?;
        validate_resolved_addrs(addrs)
    }
}
fn normalize_redirect_path(raw_path: &str) -> String {
    let (path_only, query) = match raw_path.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (raw_path, None),
    };
    let trailing_slash = path_only.ends_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for seg in path_only.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    let mut out = if parts.is_empty() {
        "/".to_owned()
    } else {
        let mut s = String::from("/");
        s.push_str(&parts.join("/"));
        if trailing_slash {
            s.push('/');
        }
        s
    };
    if let Some(q) = query {
        out.push('?');
        out.push_str(q);
    }
    out
}

pub(super) fn resolve_redirect_url(current_url: &str, location: &str) -> Result<String, String> {
    let loc_raw = location.trim();
    let loc = loc_raw.split('#').next().unwrap_or("").trim();
    if loc.is_empty() {
        return Err(msg("ErrInvalidRedirect").to_owned());
    }
    let (cur_scheme, cur_rest) = split_http_scheme(current_url.trim())
        .ok_or_else(|| msg("ErrInvalidUrlScheme").to_owned())?;
    let next_url = if let Some((loc_scheme, loc_rest)) = split_http_scheme(loc) {
        if cur_scheme == "https" && loc_scheme == "http" {
            return Err(msg("ErrInvalidRedirect").to_owned());
        }
        format!("{loc_scheme}://{loc_rest}")
    } else if loc.starts_with("//") {
        format!("{cur_scheme}:{loc}")
    } else {
        let authority = cur_rest.split(['/', '?', '#']).next().unwrap_or("");
        let origin = format!("{cur_scheme}://{authority}");
        if loc.starts_with('/') {
            format!("{origin}{}", normalize_redirect_path(loc))
        } else if loc.starts_with('?') {
            let path_part = cur_rest.get(authority.len()..).unwrap_or("/");
            let path_no_q = path_part.split(['?', '#']).next().unwrap_or("/");
            format!("{origin}{path_no_q}{loc}")
        } else {
            let path_part = cur_rest.get(authority.len()..).unwrap_or("/");
            let path_no_q = path_part.split(['?', '#']).next().unwrap_or("/");
            let base_dir = path_no_q.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
            format!(
                "{origin}{}",
                normalize_redirect_path(&format!("{base_dir}/{loc}"))
            )
        }
    };
    Ok(next_url)
}

pub(super) fn is_sensitive_redirect_header(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "authorization" | "cookie" | "proxy-authorization" | "referer" | "x-requested-with"
    )
}

pub(super) fn get_with_validated_redirects(
    agent: &ureq::Agent,
    initial_url: &str,
    headers: &[(&str, &str)],
    wrap_transport_err: bool,
) -> Result<ureq::http::Response<ureq::Body>, String> {
    let mut current_url = initial_url.trim().to_owned();
    let initial_origin = parse_http_url_host_port(&current_url).ok();
    let mut cross_origin = false;
    for _hop in 0..=MAX_REDIRECT_HOPS {
        validate_outbound_url(&current_url, false)?;
        let mut req = agent.get(&current_url);
        for &(k, v) in headers {
            if cross_origin && is_sensitive_redirect_header(k) {
                continue;
            }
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
            let next_url = resolve_redirect_url(&current_url, loc)?;
            if let (Some((s0, h0, p0)), Ok((s1, h1, p1))) =
                (&initial_origin, parse_http_url_host_port(&next_url))
                && (!s0.eq_ignore_ascii_case(&s1) || !h0.eq_ignore_ascii_case(&h1) || *p0 != p1)
            {
                cross_origin = true;
            }
            current_url = next_url;
            continue;
        }
        return Ok(resp);
    }
    Err(msg("ErrTooManyRedirects").to_owned())
}

pub(super) fn read_body_string_capped(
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
