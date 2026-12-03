use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{OnceLock, RwLock};

use serde::{Deserialize, Serialize};
#[cfg(feature = "specta")]
use specta::Type;

pub const DEFAULT_PROXY_BYPASS: &str = "localhost,127.0.0.1,::1";

/// Mode controlling how outbound HTTP/WebSocket traffic uses proxies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "lowercase")]
pub enum NetworkProxyMode {
    #[default]
    System,
    Direct,
    Custom,
}

impl NetworkProxyMode {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Direct => "direct",
            Self::Custom => "custom",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "direct" => Self::Direct,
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
    #[serde(default = "default_proxy_bypass")]
    pub bypass: String,
}

#[must_use]
pub fn default_proxy_bypass() -> String {
    DEFAULT_PROXY_BYPASS.to_string()
}

impl Default for NetworkProxyConfig {
    fn default() -> Self {
        Self {
            mode: NetworkProxyMode::System,
            url: String::new(),
            username: None,
            password: None,
            bypass: default_proxy_bypass(),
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

fn parse_proxy_userinfo(raw: &str) -> (Option<String>, Option<String>) {
    if let Some((user, pass)) = raw.split_once(':') {
        let username = Some(user.trim())
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let password = (!pass.is_empty()).then(|| pass.to_string());
        (username, password)
    } else {
        let username = Some(raw.trim())
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        (username, None)
    }
}

/// Validates a custom proxy URL (`http://`, `https://`, `socks5://`, `socks5h://`, `socks4://`, `socks4a://`).
pub fn validate_proxy_url(raw: &str) -> Result<ParsedProxyUrl, ProxyValidationError> {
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
        let port_str = remainder
            .strip_prefix(':')
            .ok_or(ProxyValidationError::InvalidAuthority)?;
        let port = port_str
            .parse::<u16>()
            .map_err(|_| ProxyValidationError::InvalidPort(port_str.to_string()))?;
        (format!("[{host}]"), port)
    } else {
        let (host, port_str) = host_port
            .rsplit_once(':')
            .ok_or(ProxyValidationError::InvalidAuthority)?;
        if host.is_empty() || host.contains(':') {
            return Err(ProxyValidationError::InvalidAuthority);
        }
        let port = port_str
            .parse::<u16>()
            .map_err(|_| ProxyValidationError::InvalidPort(port_str.to_string()))?;
        (host.to_string(), port)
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

/// Parses a comma/semicolon/whitespace-separated bypass list and always
/// includes loopback defaults (`localhost`, `127.0.0.1`, `::1`).
#[must_use]
pub fn effective_bypass_entries(bypass: &str) -> Vec<String> {
    let mut entries = vec![
        "localhost".to_string(),
        "127.0.0.1".to_string(),
        "::1".to_string(),
    ];
    for raw in bypass.split([',', ';', '\n', '\r', ' ', '\t']) {
        let item = raw.trim().to_ascii_lowercase();
        if item.is_empty() {
            continue;
        }
        if !entries.iter().any(|existing| existing == &item) {
            entries.push(item);
        }
    }
    entries
}

/// Formats the effective bypass list as a comma-separated string for `NoProxy` / env-style filters.
#[must_use]
pub fn format_no_proxy_list(bypass: &str) -> String {
    effective_bypass_entries(bypass).join(",")
}

/// Returns `true` if `host` is loopback or matches any pattern in `bypass`.
#[must_use]
pub fn should_bypass_host(host: &str, bypass: &str) -> bool {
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

    for entry in effective_bypass_entries(bypass) {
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
            && let (Ok(ip), Ok(net_ip), Ok(prefix_len)) = (
                normalized.parse::<IpAddr>(),
                net_str.parse::<IpAddr>(),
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

/// Convenience helper for extracting host from a URL and checking bypass rules.
#[must_use]
pub fn should_bypass_url(url: &str, bypass: &str) -> bool {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, hp)| hp);
    let host = if host_port.starts_with('[') {
        host_port
            .split(']')
            .next()
            .unwrap_or_default()
            .trim_start_matches('[')
    } else {
        host_port.split(':').next().unwrap_or_default()
    };
    should_bypass_host(host, bypass)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolvedProxyPlan {
    System {
        no_proxy: String,
    },
    Direct,
    Custom {
        proxy_url: String,
        username: Option<String>,
        password: Option<String>,
        no_proxy: String,
    },
}

impl NetworkProxyConfig {
    /// Resolves the runtime proxy plan for HTTP clients.
    /// Invalid custom proxy URLs fall back cleanly to an error rather than silently
    /// pretending custom proxy succeeded.
    pub fn resolve_plan(&self) -> Result<ResolvedProxyPlan, ProxyValidationError> {
        let no_proxy = format_no_proxy_list(&self.bypass);
        match self.mode {
            NetworkProxyMode::System => Ok(ResolvedProxyPlan::System { no_proxy }),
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
                    no_proxy,
                })
            }
        }
    }

    #[must_use]
    pub fn is_loopback_v4_or_v6(ip: IpAddr) -> bool {
        match ip {
            IpAddr::V4(v4) => v4 == Ipv4Addr::LOCALHOST || v4.is_loopback(),
            IpAddr::V6(v6) => v6 == Ipv6Addr::LOCALHOST || v6.is_loopback(),
        }
    }
}

/// Resolves an environment-configured system proxy URL for `target_url`, respecting
/// `NO_PROXY` / `no_proxy` and the provided `extra_bypass` rules.
#[must_use]
pub fn env_system_proxy_url_for_target(target_url: &str, extra_bypass: &str) -> Option<String> {
    let env_no_proxy = std::env::var("NO_PROXY")
        .ok()
        .or_else(|| std::env::var("no_proxy").ok())
        .unwrap_or_default();
    let combined_bypass = if extra_bypass.trim().is_empty() {
        env_no_proxy
    } else if env_no_proxy.trim().is_empty() {
        extra_bypass.to_string()
    } else {
        format!("{env_no_proxy},{extra_bypass}")
    };
    if should_bypass_url(target_url, &combined_bypass) {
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
        if let Ok(value) = std::env::var(key) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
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
            Ok($crate::network::ResolvedProxyPlan::System { .. }) => Ok(builder),
            Ok($crate::network::ResolvedProxyPlan::Direct) => Ok(builder.no_proxy()),
            Ok($crate::network::ResolvedProxyPlan::Custom {
                proxy_url,
                username,
                password,
                no_proxy,
            }) => match reqwest::Proxy::all(&proxy_url) {
                Ok(mut req_proxy) => {
                    if let Some(user) = username.as_deref() {
                        req_proxy =
                            req_proxy.basic_auth(user, password.as_deref().unwrap_or_default());
                    }
                    req_proxy = req_proxy.no_proxy(reqwest::NoProxy::from_string(&no_proxy));
                    Ok(builder.proxy(req_proxy))
                }
                Err(err) => Err(err.to_string()),
            },
            Err(err) => Err(err.to_string()),
        }
    }};
}
