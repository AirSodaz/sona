use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{OnceLock, RwLock};

use serde::{Deserialize, Serialize};
#[cfg(feature = "specta")]
use specta::Type;

pub const INTERNAL_LOOPBACK_AND_LAN_BYPASS: &str = "localhost,127.0.0.1,::1,10.0.0.0/8,172.16.0.0/12,192.168.0.0/16,169.254.0.0/16,100.64.0.0/10,fc00::/7,fe80::/10,.local,.localdomain,.lan,.home.arpa,.internal";

/// Mode controlling how outbound HTTP/WebSocket traffic uses proxies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "lowercase")]
pub enum NetworkProxyMode {
    #[default]
    System,
    Env,
    Direct,
    Custom,
}

impl NetworkProxyMode {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Env => "env",
            Self::Direct => "direct",
            Self::Custom => "custom",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "env" => Self::Env,
            "direct" | "none" => Self::Direct,
            "custom" => Self::Custom,
            _ => Self::System,
        }
    }
}

/// Client-wide proxy configuration shared across downloads, updates, online AI,
/// cloud sync, and media server integrations.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "camelCase")]
pub struct NetworkProxyConfig {
    #[serde(default)]
    pub mode: NetworkProxyMode,
    #[serde(default)]
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
}

impl Default for NetworkProxyConfig {
    fn default() -> Self {
        Self {
            mode: NetworkProxyMode::System,
            url: String::new(),
            username: None,
            password: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ProxyValidationError {
    #[error("Proxy URL cannot be empty when custom proxy mode is enabled")]
    EmptyUrl,
    #[error(
        "Unsupported proxy scheme '{0}'. Supported schemes: http, https, socks5, socks5h, socks4, socks4a"
    )]
    UnsupportedScheme(String),
    #[error("Proxy URL must include a valid host and port")]
    InvalidAuthority,
    #[error("Proxy port '{0}' is invalid")]
    InvalidPort(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedProxyUrl {
    pub scheme: String,
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
    pub normalized_url: String,
}

fn percent_decode_component(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            )
        {
            out.push(((hi << 4) | lo) as u8);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| raw.to_string())
}

fn parse_proxy_userinfo(raw: &str) -> (Option<String>, Option<String>) {
    if let Some((user, pass)) = raw.split_once(':') {
        let decoded_user = percent_decode_component(user.trim());
        let username = (!decoded_user.is_empty()).then_some(decoded_user);
        let decoded_pass = percent_decode_component(pass);
        let password = (!decoded_pass.is_empty()).then_some(decoded_pass);
        (username, password)
    } else {
        let decoded_user = percent_decode_component(raw.trim());
        let username = (!decoded_user.is_empty()).then_some(decoded_user);
        (username, None)
    }
}

fn default_port_for_proxy_scheme(scheme: &str) -> Option<u16> {
    match scheme {
        "http" => Some(80),
        "https" => Some(443),
        "socks5" | "socks5h" | "socks4" | "socks4a" => Some(1080),
        _ => None,
    }
}

fn validate_proxy_url_inner(
    raw: &str,
    allow_default_port: bool,
) -> Result<ParsedProxyUrl, ProxyValidationError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ProxyValidationError::EmptyUrl);
    }

    let (scheme, rest) = if let Some((scheme, rest)) = trimmed.split_once("://") {
        (scheme.to_ascii_lowercase(), rest)
    } else {
        ("http".to_string(), trimmed)
    };

    if !matches!(
        scheme.as_str(),
        "http" | "https" | "socks5" | "socks5h" | "socks4" | "socks4a"
    ) {
        return Err(ProxyValidationError::UnsupportedScheme(scheme));
    }

    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() || authority.contains(char::is_whitespace) {
        return Err(ProxyValidationError::InvalidAuthority);
    }

    let (username, password, host_port) = if let Some((userinfo, hp)) = authority.rsplit_once('@') {
        let (user, pass) = parse_proxy_userinfo(userinfo);
        (user, pass, hp)
    } else {
        (None, None, authority)
    };

    let (host, port) = if host_port.starts_with('[') {
        let end = host_port
            .find(']')
            .ok_or(ProxyValidationError::InvalidAuthority)?;
        let host = &host_port[1..end];
        if host.is_empty() || host.parse::<Ipv6Addr>().is_err() {
            return Err(ProxyValidationError::InvalidAuthority);
        }
        let remainder = &host_port[end + 1..];
        let port = if remainder.is_empty() && allow_default_port {
            default_port_for_proxy_scheme(&scheme).ok_or(ProxyValidationError::InvalidAuthority)?
        } else {
            let port_str = remainder
                .strip_prefix(':')
                .ok_or(ProxyValidationError::InvalidAuthority)?;
            port_str
                .parse::<u16>()
                .map_err(|_| ProxyValidationError::InvalidPort(port_str.to_string()))?
        };
        (format!("[{host}]"), port)
    } else if let Some((host, port_str)) = host_port.rsplit_once(':') {
        if host.is_empty() || host.contains(':') {
            return Err(ProxyValidationError::InvalidAuthority);
        }
        let port = port_str
            .parse::<u16>()
            .map_err(|_| ProxyValidationError::InvalidPort(port_str.to_string()))?;
        (host.to_string(), port)
    } else if allow_default_port && !host_port.is_empty() {
        let port =
            default_port_for_proxy_scheme(&scheme).ok_or(ProxyValidationError::InvalidAuthority)?;
        (host_port.to_string(), port)
    } else {
        return Err(ProxyValidationError::InvalidAuthority);
    };

    if port == 0 {
        return Err(ProxyValidationError::InvalidPort("0".to_string()));
    }

    let normalized_url = format!("{scheme}://{host}:{port}");
    Ok(ParsedProxyUrl {
        scheme,
        host: host.trim_matches(['[', ']']).to_string(),
        port,
        username,
        password,
        normalized_url,
    })
}

/// Validates a custom proxy URL (`http://`, `https://`, `socks5://`, `socks5h://`, `socks4://`, `socks4a://`).
pub fn validate_proxy_url(raw: &str) -> Result<ParsedProxyUrl, ProxyValidationError> {
    validate_proxy_url_inner(raw, false)
}

/// Validates a proxy URL supplied by environment or OS system settings, falling
/// back to the scheme's default port when `:port` is omitted.
pub fn validate_proxy_url_allowing_default_port(
    raw: &str,
) -> Result<ParsedProxyUrl, ProxyValidationError> {
    validate_proxy_url_inner(raw, true)
}

fn host_matches_bypass_rules(host: &str, rules: &str) -> bool {
    let normalized = host
        .trim()
        .trim_matches(['[', ']'])
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if normalized.is_empty() {
        return false;
    }

    if normalized == "localhost" || normalized.ends_with(".localhost") {
        return true;
    }

    if let Ok(ip) = normalized.parse::<IpAddr>()
        && ip.is_loopback()
    {
        return true;
    }

    for raw in rules.split([',', ';', '\n', '\r', ' ', '\t']) {
        let entry = raw.trim().to_ascii_lowercase();
        if entry.is_empty() {
            continue;
        }
        if entry == "*" {
            return true;
        }
        let pattern = entry.trim_matches(['[', ']']);
        if pattern == normalized {
            return true;
        }
        if let Some(suffix) = pattern.strip_prefix("*.") {
            if normalized == suffix || normalized.ends_with(&format!(".{suffix}")) {
                return true;
            }
            continue;
        }
        if let Some(suffix) = pattern.strip_prefix('.') {
            if normalized == suffix || normalized.ends_with(&format!(".{suffix}")) {
                return true;
            }
            continue;
        }
        if let Some(prefix) = pattern.strip_suffix('*') {
            if normalized.starts_with(prefix) {
                return true;
            }
            continue;
        }
        if let Some((net_str, prefix_len_str)) = pattern.split_once('/')
            && let (Ok(ip), Some(net_ip), Ok(prefix_len)) = (
                normalized
                    .split('%')
                    .next()
                    .unwrap_or(&normalized)
                    .parse::<IpAddr>(),
                parse_cidr_net_ip(net_str),
                prefix_len_str.parse::<u8>(),
            )
            && ip_in_cidr(ip, net_ip, prefix_len)
        {
            return true;
        }
        if !pattern.contains('*')
            && !pattern.contains('/')
            && pattern.parse::<IpAddr>().is_err()
            && normalized.ends_with(&format!(".{pattern}"))
        {
            return true;
        }
    }

    false
}

fn parse_cidr_net_ip(net_str: &str) -> Option<IpAddr> {
    if let Ok(ip) = net_str.parse::<IpAddr>() {
        return Some(ip);
    }
    if net_str.contains(':') || net_str.is_empty() {
        return None;
    }
    // Support shortened IPv4 CIDR notation from macOS scutil (e.g. `169.254/16`, `10/8`).
    let parts: Vec<&str> = net_str.split('.').collect();
    if parts.is_empty() || parts.len() > 4 {
        return None;
    }
    let mut octets = [0u8; 4];
    for (idx, part) in parts.iter().enumerate() {
        octets[idx] = part.parse::<u8>().ok()?;
    }
    Some(IpAddr::V4(Ipv4Addr::from(octets)))
}

/// Returns `true` if `host` is a built-in loopback, private LAN, or local domain target
/// that should bypass custom/system proxies silently.
#[must_use]
pub fn should_bypass_host(host: &str) -> bool {
    crate::runtime::network::is_local_or_lan_host_for_proxy_bypass(host)
        || host_matches_bypass_rules(host, INTERNAL_LOOPBACK_AND_LAN_BYPASS)
}

fn ip_in_cidr(ip: IpAddr, net: IpAddr, prefix_len: u8) -> bool {
    match (ip, net) {
        (IpAddr::V4(ip4), IpAddr::V4(net4)) if prefix_len <= 32 => {
            let mask = if prefix_len == 0 {
                0u32
            } else {
                !0u32 << (32 - u32::from(prefix_len))
            };
            (u32::from(ip4) & mask) == (u32::from(net4) & mask)
        }
        (IpAddr::V6(ip6), IpAddr::V6(net6)) if prefix_len <= 128 => {
            let mask = if prefix_len == 0 {
                0u128
            } else {
                !0u128 << (128 - u32::from(prefix_len))
            };
            (u128::from(ip6) & mask) == (u128::from(net6) & mask)
        }
        _ => false,
    }
}

fn extract_host_from_url(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '\\', '?', '#']).next().unwrap_or_default();
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, hp)| hp);
    if host_port.starts_with('[') {
        host_port
            .split(']')
            .next()
            .unwrap_or_default()
            .trim_start_matches('[')
    } else {
        host_port.split(':').next().unwrap_or_default()
    }
}

/// Convenience helper for extracting host from a URL and checking built-in loopback/LAN bypass rules.
#[must_use]
pub fn should_bypass_url(url: &str) -> bool {
    should_bypass_host(extract_host_from_url(url))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolvedProxyPlan {
    System,
    Env,
    Direct,
    Custom {
        proxy_url: String,
        username: Option<String>,
        password: Option<String>,
        no_proxy: &'static str,
    },
}

impl NetworkProxyConfig {
    /// Resolves the runtime proxy plan for HTTP clients.
    /// Invalid custom proxy URLs fall back cleanly to an error rather than silently
    /// pretending custom proxy succeeded.
    pub fn resolve_plan(&self) -> Result<ResolvedProxyPlan, ProxyValidationError> {
        match self.mode {
            NetworkProxyMode::System => Ok(ResolvedProxyPlan::System),
            NetworkProxyMode::Env => Ok(ResolvedProxyPlan::Env),
            NetworkProxyMode::Direct => Ok(ResolvedProxyPlan::Direct),
            NetworkProxyMode::Custom => {
                let parsed = validate_proxy_url(&self.url)?;
                let explicit_username = self
                    .username
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string);
                let explicit_password = self
                    .password
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string);
                let (username, password) = if explicit_username.is_some() {
                    (explicit_username, explicit_password)
                } else {
                    (parsed.username, explicit_password.or(parsed.password))
                };
                Ok(ResolvedProxyPlan::Custom {
                    proxy_url: parsed.normalized_url,
                    username,
                    password,
                    no_proxy: INTERNAL_LOOPBACK_AND_LAN_BYPASS,
                })
            }
        }
    }

    /// Returns a normalized copy suitable for persistence and FFI exchange:
    /// - Strips embedded `user:pass@` from `url` into `username`/`password` for `Custom` mode
    /// - Trims whitespace and drops empty credentials
    pub fn normalized_for_storage(&self) -> Result<Self, ProxyValidationError> {
        let explicit_username = self
            .username
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let explicit_password = self
            .password
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);

        match self.mode {
            NetworkProxyMode::System | NetworkProxyMode::Env | NetworkProxyMode::Direct => {
                Ok(Self {
                    mode: self.mode,
                    url: self.url.trim().to_string(),
                    username: explicit_username,
                    password: explicit_password,
                })
            }
            NetworkProxyMode::Custom => {
                let parsed = validate_proxy_url(&self.url)?;
                let (username, password) = if explicit_username.is_some() {
                    (explicit_username, explicit_password)
                } else {
                    (parsed.username, explicit_password.or(parsed.password))
                };
                Ok(Self {
                    mode: NetworkProxyMode::Custom,
                    url: parsed.normalized_url,
                    username,
                    password,
                })
            }
        }
    }
}

fn extract_embedded_proxy_passwords(raw_url: &str) -> Vec<String> {
    let mut passwords = Vec::new();
    if let Ok(parsed) = validate_proxy_url(raw_url)
        && let Some(pw) = parsed.password
    {
        passwords.push(pw);
    }
    let trimmed = raw_url.trim();
    let rest = trimmed
        .split_once("://")
        .map_or(trimmed, |(_, after)| after);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if let Some((userinfo, _)) = authority.rsplit_once('@') {
        if let Some((_, raw_pw)) = userinfo.split_once(':')
            && !raw_pw.is_empty()
            && !passwords.iter().any(|existing| existing == raw_pw)
        {
            passwords.push(raw_pw.to_string());
        }
        if let (_, Some(decoded_pw)) = parse_proxy_userinfo(userinfo)
            && !passwords.iter().any(|existing| existing == &decoded_pw)
        {
            passwords.push(decoded_pw);
        }
    }
    passwords
}

/// Redacts embedded URL credentials, explicit proxy password, and bearer/key tokens
/// from error or diagnostic strings before exposing them to logs, IPC, or UI.
#[must_use]
pub fn sanitize_proxy_error_text(input: &str, proxy: &NetworkProxyConfig) -> String {
    let mut sanitized =
        crate::runtime::logging::sanitize_credentials_text(input, proxy.password.as_deref());
    for embedded_pw in extract_embedded_proxy_passwords(&proxy.url) {
        sanitized =
            crate::runtime::logging::sanitize_credentials_text(&sanitized, Some(&embedded_pw));
    }
    sanitized
}

/// Redacts embedded URL credentials, the active global proxy password, and bearer/key
/// tokens from error or diagnostic strings.
#[must_use]
pub fn sanitize_global_proxy_error_text(input: &str) -> String {
    let proxy = global_network_proxy_config();
    sanitize_proxy_error_text(input, &proxy)
}

/// Resolves an environment-configured proxy URL for `target_url`, respecting
/// `NO_PROXY` / `no_proxy` and built-in loopback/LAN bypass rules.
#[must_use]
pub fn env_system_proxy_url_for_target(target_url: &str) -> Option<String> {
    env_system_proxy_url_for_target_with(target_url, |key| std::env::var(key).ok())
}

/// Testable helper resolving an environment proxy URL using a custom env reader.
#[must_use]
pub fn env_system_proxy_url_for_target_with<F>(target_url: &str, mut read_env: F) -> Option<String>
where
    F: FnMut(&str) -> Option<String>,
{
    let host = extract_host_from_url(target_url);
    if should_bypass_host(host) {
        return None;
    }
    let env_no_proxy = read_env("NO_PROXY")
        .filter(|s| !s.trim().is_empty())
        .or_else(|| read_env("no_proxy").filter(|s| !s.trim().is_empty()))
        .unwrap_or_default();
    if !env_no_proxy.is_empty() && host_matches_bypass_rules(host, &env_no_proxy) {
        return None;
    }

    let scheme = target_url
        .split_once("://")
        .map(|(s, _)| s.to_ascii_lowercase())
        .unwrap_or_default();
    let keys: &[&str] = match scheme.as_str() {
        "https" | "wss" => &[
            "HTTPS_PROXY",
            "https_proxy",
            "ALL_PROXY",
            "all_proxy",
            "HTTP_PROXY",
            "http_proxy",
        ],
        _ => &["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"],
    };
    for key in keys {
        if let Some(value) = read_env(key) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

/// Resolves an environment-configured proxy URL normalized with a scheme
/// suitable for `reqwest::Proxy::custom` / `reqwest::Url::parse`.
#[must_use]
pub fn env_proxy_url_for_reqwest(target_url: &str) -> Option<String> {
    normalize_env_proxy_url(env_system_proxy_url_for_target(target_url))
}

#[must_use]
pub fn env_proxy_url_for_reqwest_with<F>(target_url: &str, read_env: F) -> Option<String>
where
    F: FnMut(&str) -> Option<String>,
{
    normalize_env_proxy_url(env_system_proxy_url_for_target_with(target_url, read_env))
}

fn normalize_env_proxy_url(raw: Option<String>) -> Option<String> {
    let raw = raw?;
    let parsed = validate_proxy_url_allowing_default_port(&raw).ok()?;
    let with_scheme = if raw.contains("://") {
        raw
    } else {
        format!("{}://{raw}", parsed.scheme)
    };
    Some(with_scheme)
}

fn target_prefers_secure_proxy(target_url: &str) -> bool {
    target_url
        .split_once("://")
        .map(|(s, _)| matches!(s.to_ascii_lowercase().as_str(), "https" | "wss"))
        .unwrap_or(false)
}

fn normalize_os_proxy_entry(raw: &str, default_scheme: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("{default_scheme}://{trimmed}")
    };
    let parsed = validate_proxy_url_allowing_default_port(&with_scheme).ok()?;
    Some(parsed.normalized_url)
}

/// Resolves a proxy URL for `target_url` from Windows Internet Settings
/// (`ProxyServer` and optional `ProxyOverride`).
#[must_use]
pub fn parse_windows_proxy_server_for_target(
    target_url: &str,
    proxy_server: &str,
    proxy_override: Option<&str>,
) -> Option<String> {
    let host = extract_host_from_url(target_url);
    if should_bypass_host(host) {
        return None;
    }
    if let Some(overrides) = proxy_override.map(str::trim).filter(|s| !s.is_empty()) {
        let mut filtered_rules = Vec::new();
        for token in overrides.split([';', ',', '\n', '\r', ' ', '\t']) {
            let entry = token.trim();
            if entry.is_empty() {
                continue;
            }
            if entry.eq_ignore_ascii_case("<local>") {
                if !host.is_empty() && !host.contains('.') {
                    return None;
                }
                continue;
            }
            filtered_rules.push(entry);
        }
        if !filtered_rules.is_empty() && host_matches_bypass_rules(host, &filtered_rules.join(","))
        {
            return None;
        }
    }

    let trimmed = proxy_server.trim();
    if trimmed.is_empty() {
        return None;
    }
    if !trimmed.contains('=') {
        return normalize_os_proxy_entry(trimmed, "http");
    }

    let mut http_proxy: Option<String> = None;
    let mut https_proxy: Option<String> = None;
    let mut socks_proxy: Option<String> = None;

    for part in trimmed.split(';') {
        let Some((scheme_key, value)) = part.split_once('=') else {
            continue;
        };
        match scheme_key.trim().to_ascii_lowercase().as_str() {
            "http" if http_proxy.is_none() => {
                http_proxy = normalize_os_proxy_entry(value, "http");
            }
            "https" if https_proxy.is_none() => {
                https_proxy = normalize_os_proxy_entry(value, "http");
            }
            "socks" | "socks5" if socks_proxy.is_none() => {
                socks_proxy = normalize_os_proxy_entry(value, "socks5h");
            }
            _ => {}
        }
    }

    if target_prefers_secure_proxy(target_url) {
        https_proxy.or(socks_proxy).or(http_proxy)
    } else {
        http_proxy.or(socks_proxy)
    }
}

/// Resolves a proxy URL for `target_url` from macOS `scutil --proxy` output.
#[must_use]
pub fn parse_macos_scutil_proxy_for_target(
    target_url: &str,
    scutil_output: &str,
) -> Option<String> {
    let host = extract_host_from_url(target_url);
    if should_bypass_host(host) {
        return None;
    }

    let mut http_enabled = false;
    let mut http_host: Option<String> = None;
    let mut http_port: Option<u16> = None;
    let mut https_enabled = false;
    let mut https_host: Option<String> = None;
    let mut https_port: Option<u16> = None;
    let mut socks_enabled = false;
    let mut socks_host: Option<String> = None;
    let mut socks_port: Option<u16> = None;
    let mut in_exceptions = false;
    let mut exceptions = Vec::new();

    for raw_line in scutil_output.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with("ExceptionsList") && line.contains('<') {
            in_exceptions = true;
            continue;
        }
        if in_exceptions {
            if line == "}" {
                in_exceptions = false;
                continue;
            }
            if let Some((_, val)) = line.split_once(':') {
                let entry = val.trim();
                if !entry.is_empty() {
                    exceptions.push(entry.to_string());
                }
            }
            continue;
        }
        let Some((key, val)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let val = val.trim();
        match key {
            "HTTPEnable" => http_enabled = val == "1",
            "HTTPProxy" => http_host = (!val.is_empty()).then(|| val.to_string()),
            "HTTPPort" => http_port = val.parse::<u16>().ok(),
            "HTTPSEnable" => https_enabled = val == "1",
            "HTTPSProxy" => https_host = (!val.is_empty()).then(|| val.to_string()),
            "HTTPSPort" => https_port = val.parse::<u16>().ok(),
            "SOCKSEnable" => socks_enabled = val == "1",
            "SOCKSProxy" => socks_host = (!val.is_empty()).then(|| val.to_string()),
            "SOCKSPort" => socks_port = val.parse::<u16>().ok(),
            _ => {}
        }
    }

    if !exceptions.is_empty() && host_matches_bypass_rules(host, &exceptions.join(",")) {
        return None;
    }

    let format_host_port = |h: String, p: Option<u16>, default_p: u16, scheme: &str| {
        let port = p.filter(|&v| v > 0).unwrap_or(default_p);
        let raw = if h.contains(':') && !h.starts_with('[') {
            format!("{scheme}://[{h}]:{port}")
        } else {
            format!("{scheme}://{h}:{port}")
        };
        validate_proxy_url_allowing_default_port(&raw)
            .ok()
            .map(|parsed| parsed.normalized_url)
    };

    let http_proxy = http_enabled
        .then(|| http_host.and_then(|h| format_host_port(h, http_port, 80, "http")))
        .flatten();
    let https_proxy = https_enabled
        .then(|| https_host.and_then(|h| format_host_port(h, https_port, 443, "http")))
        .flatten();
    let socks_proxy = socks_enabled
        .then(|| socks_host.and_then(|h| format_host_port(h, socks_port, 1080, "socks5h")))
        .flatten();

    if target_prefers_secure_proxy(target_url) {
        https_proxy.or(socks_proxy).or(http_proxy)
    } else {
        http_proxy.or(socks_proxy)
    }
}

static GLOBAL_PROXY_CONFIG: OnceLock<RwLock<NetworkProxyConfig>> = OnceLock::new();
static GLOBAL_PROXY_GENERATION: AtomicU64 = AtomicU64::new(1);

fn global_proxy_lock() -> &'static RwLock<NetworkProxyConfig> {
    GLOBAL_PROXY_CONFIG.get_or_init(|| RwLock::new(NetworkProxyConfig::default()))
}

/// Returns the active client-wide [`NetworkProxyConfig`].
#[must_use]
pub fn global_network_proxy_config() -> NetworkProxyConfig {
    global_proxy_lock()
        .read()
        .map(|guard| guard.clone())
        .unwrap_or_default()
}

/// Updates the active client-wide [`NetworkProxyConfig`] and bumps the
/// generation counter so cached HTTP clients rebuild on next use.
pub fn set_global_network_proxy_config(config: NetworkProxyConfig) {
    if let Ok(mut guard) = global_proxy_lock().write()
        && *guard != config
    {
        *guard = config;
        GLOBAL_PROXY_GENERATION.fetch_add(1, Ordering::AcqRel);
    }
}

/// Monotonic generation counter incremented whenever the global proxy config changes.
#[must_use]
pub fn network_proxy_generation() -> u64 {
    GLOBAL_PROXY_GENERATION.load(Ordering::Acquire)
}

/// Applies a [`NetworkProxyConfig`] to any `reqwest::ClientBuilder` in crates
/// that depend on both `sona-core` and `reqwest` without pulling `reqwest`
/// into `sona-core`.
#[macro_export]
macro_rules! apply_network_proxy_to_reqwest_builder {
    ($builder:expr, $proxy:expr) => {{
        let builder = $builder;
        let proxy_cfg = $proxy;
        match proxy_cfg.resolve_plan() {
            Ok($crate::network::ResolvedProxyPlan::System) => Ok(builder),
            Ok($crate::network::ResolvedProxyPlan::Env) => {
                let env_proxy = reqwest::Proxy::custom(|url| {
                    $crate::network::env_proxy_url_for_reqwest(url.as_str())
                });
                Ok(builder.no_proxy().proxy(env_proxy))
            }
            Ok($crate::network::ResolvedProxyPlan::Direct) => Ok(builder.no_proxy()),
            Ok($crate::network::ResolvedProxyPlan::Custom {
                proxy_url,
                username,
                password,
                no_proxy,
            }) => match reqwest::Proxy::all(&proxy_url) {
                Ok(mut req_proxy) => {
                    if username.is_some() || password.is_some() {
                        req_proxy = req_proxy.basic_auth(
                            username.as_deref().unwrap_or_default(),
                            password.as_deref().unwrap_or_default(),
                        );
                    }
                    req_proxy = req_proxy.no_proxy(reqwest::NoProxy::from_string(no_proxy));
                    Ok(builder.proxy(req_proxy))
                }
                Err(err) => Err(err.to_string()),
            },
            Err(err) => Err(err.to_string()),
        }
    }};
}

/// Defines a `reqwest`-backed `aimux_provider_utils::fetch::Fetch` transport
/// that respects Sona's unified `global_network_proxy_config()` and rebuilds
/// automatically when `network_proxy_generation()` increments.
#[macro_export]
macro_rules! define_aimux_proxy_fetch {
    ($vis:vis $name:ident) => {
        #[derive(Debug, Default)]
        $vis struct $name {
            cached: std::sync::RwLock<Option<(u64, reqwest::Client, $crate::network::NetworkProxyConfig)>>,
        }

        impl $name {
            #[must_use]
            $vis fn shared() -> aimux_provider_utils::fetch::FetchFunction {
                static INSTANCE: std::sync::OnceLock<std::sync::Arc<$name>> =
                    std::sync::OnceLock::new();
                let client = INSTANCE.get_or_init(|| std::sync::Arc::new(Self::default()));
                std::sync::Arc::clone(client) as aimux_provider_utils::fetch::FetchFunction
            }

            fn client(
                &self,
            ) -> Result<
                (reqwest::Client, $crate::network::NetworkProxyConfig),
                aimux_provider_utils::fetch::FetchError,
            > {
                let generation = $crate::network::network_proxy_generation();
                if let Ok(guard) = self.cached.read()
                    && let Some((cached_gen, client, proxy_cfg)) = guard.as_ref()
                    && *cached_gen == generation
                {
                    return Ok((client.clone(), proxy_cfg.clone()));
                }
                let proxy_cfg = $crate::network::global_network_proxy_config();
                let builder = reqwest::Client::builder()
                    .redirect(reqwest::redirect::Policy::none())
                    .connect_timeout(std::time::Duration::from_secs(10));
                let builder = $crate::apply_network_proxy_to_reqwest_builder!(builder, &proxy_cfg)
                    .map_err(|msg| {
                        aimux_provider_utils::fetch::FetchError::Other(
                            aimux_provider::SourceError::from(
                                $crate::network::sanitize_proxy_error_text(&msg, &proxy_cfg),
                            ),
                        )
                    })?;
                let client = builder.build().map_err(|err| {
                    aimux_provider_utils::fetch::FetchError::Other(
                        aimux_provider::SourceError::from(
                            $crate::network::sanitize_proxy_error_text(
                                &err.to_string(),
                                &proxy_cfg,
                            ),
                        ),
                    )
                })?;
                if $crate::network::network_proxy_generation() == generation
                    && let Ok(mut guard) = self.cached.write()
                {
                    *guard = Some((generation, client.clone(), proxy_cfg.clone()));
                }
                Ok((client, proxy_cfg))
            }
        }

        #[async_trait::async_trait]
        impl aimux_provider_utils::fetch::Fetch for $name {
            async fn fetch(
                &self,
                request: aimux_provider_utils::fetch::FetchRequest,
            ) -> Result<
                aimux_provider_utils::fetch::FetchResponse,
                aimux_provider_utils::fetch::FetchError,
            > {
                use futures_util::StreamExt as _;

                if request
                    .signal
                    .as_ref()
                    .is_some_and(aimux_provider::AbortSignal::is_aborted)
                {
                    return Err(aimux_provider_utils::fetch::FetchError::Aborted);
                }
                let (client, proxy_cfg) = self.client()?;
                let mut builder = client
                    .request(request.method, request.url)
                    .headers(request.headers);
                if !request.body.is_empty() {
                    builder = builder.body(request.body);
                }
                if let Some(timeout) = request.timeout {
                    builder = builder.timeout(timeout);
                }
                let send_fut = builder.send();
                let response = if let Some(signal) = request.signal.as_ref() {
                    tokio::select! {
                        biased;
                        () = signal.cancelled() => {
                            return Err(aimux_provider_utils::fetch::FetchError::Aborted);
                        }
                        res = send_fut => res,
                    }
                } else {
                    send_fut.await
                };
                let response = response.map_err(|err| {
                    let is_builder = err.is_builder();
                    let is_connect = err.is_connect();
                    let is_timeout = err.is_timeout();
                    let sanitized = $crate::network::sanitize_proxy_error_text(
                        &err.without_url().to_string(),
                        &proxy_cfg,
                    );
                    if is_builder {
                        aimux_provider_utils::fetch::FetchError::Other(
                            aimux_provider::SourceError::from(sanitized),
                        )
                    } else if is_connect {
                        aimux_provider_utils::fetch::FetchError::Connect(
                            aimux_provider::SourceError::from(sanitized),
                        )
                    } else if is_timeout {
                        aimux_provider_utils::fetch::FetchError::Timeout
                    } else {
                        aimux_provider_utils::fetch::FetchError::Io(
                            aimux_provider::SourceError::from(sanitized),
                        )
                    }
                })?;
                let status = response.status();
                let headers = response.headers().clone();
                let url = response.url().clone();
                let body = response
                    .bytes_stream()
                    .map(move |chunk| {
                        chunk.map_err(|err| {
                            if err.is_timeout() {
                                aimux_provider_utils::fetch::FetchError::Timeout
                            } else {
                                let sanitized = $crate::network::sanitize_proxy_error_text(
                                    &err.without_url().to_string(),
                                    &proxy_cfg,
                                );
                                aimux_provider_utils::fetch::FetchError::Io(
                                    aimux_provider::SourceError::from(sanitized),
                                )
                            }
                        })
                    })
                    .boxed();
                Ok(aimux_provider_utils::fetch::FetchResponse {
                    status,
                    headers,
                    url,
                    body,
                })
            }
        }
    };
}
