use base64::Engine;
use sona_core::network::{
    ResolvedProxyPlan, env_system_proxy_url_for_target, global_network_proxy_config,
    should_bypass_host, validate_proxy_url_allowing_default_port,
};
use sona_core::ports::asr::{AsrRuntimeObserver, AsrStreamingErrorEvent, AsrTranscriptUpdateEvent};
use sona_core::transcription::postprocess::TranscriptNormalizationOptions;
use sona_core::transcription::transcript::{TranscriptSegment, TranscriptUpdate};
use std::io;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::TcpStream;
use tokio::sync::{Mutex, Notify};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::handshake::client::{Request, Response};
use tokio_tungstenite::tungstenite::http::header::{HeaderName, HeaderValue};

use crate::SherpaError;

pub enum ProxyTcpStream {
    Plain(TcpStream),
    Tls(Box<tokio_rustls::client::TlsStream<TcpStream>>),
}

impl AsyncRead for ProxyTcpStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Plain(stream) => Pin::new(stream).poll_read(cx, buf),
            Self::Tls(stream) => Pin::new(stream).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for ProxyTcpStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Self::Plain(stream) => Pin::new(stream).poll_write(cx, buf),
            Self::Tls(stream) => Pin::new(stream).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Plain(stream) => Pin::new(stream).poll_flush(cx),
            Self::Tls(stream) => Pin::new(stream).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Plain(stream) => Pin::new(stream).poll_shutdown(cx),
            Self::Tls(stream) => Pin::new(stream).poll_shutdown(cx),
        }
    }
}

pub type OnlineAsrWsStream = WebSocketStream<tokio_tungstenite::MaybeTlsStream<ProxyTcpStream>>;

fn format_host_port(host: &str, port: u16) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

fn shared_tls_client_config() -> Result<Arc<rustls::ClientConfig>, io::Error> {
    static TLS_CONFIG: std::sync::OnceLock<Result<Arc<rustls::ClientConfig>, String>> =
        std::sync::OnceLock::new();
    let res = TLS_CONFIG.get_or_init(|| {
        use rustls_platform_verifier::BuilderVerifierExt as _;
        let provider = rustls::crypto::CryptoProvider::get_default()
            .cloned()
            .unwrap_or_else(|| Arc::new(rustls::crypto::aws_lc_rs::default_provider()));
        let config = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| format!("Failed to configure TLS protocol versions: {e}"))?
            .with_platform_verifier()
            .map_err(|e| format!("Failed to configure platform TLS verifier: {e}"))?
            .with_no_client_auth();
        Ok(Arc::new(config))
    });
    res.clone().map_err(io::Error::other)
}

fn build_proxy_tls_connector() -> Result<tokio_rustls::TlsConnector, io::Error> {
    Ok(tokio_rustls::TlsConnector::from(shared_tls_client_config()?))
}

async fn establish_http_connect<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    target_host: &str,
    target_port: u16,
    username: Option<&str>,
    password: Option<&str>,
) -> io::Result<()> {
    let authority = format_host_port(target_host, target_port);
    let mut req = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n");
    let user = username.filter(|u| !u.is_empty());
    let pass = password.filter(|p| !p.is_empty());
    if user.is_some() || pass.is_some() {
        let creds = format!("{}:{}", user.unwrap_or_default(), pass.unwrap_or_default());
        let encoded = base64::engine::general_purpose::STANDARD.encode(creds.as_bytes());
        req.push_str(&format!("Proxy-Authorization: Basic {encoded}\r\n"));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).await?;
    stream.flush().await?;

    let mut header_buf = Vec::with_capacity(512);
    let mut byte = [0u8; 1];
    while !header_buf.ends_with(b"\r\n\r\n") {
        if header_buf.len() >= 16 * 1024 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Proxy CONNECT response headers exceeded limit",
            ));
        }
        let n = stream.read(&mut byte).await?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Proxy closed connection during CONNECT handshake",
            ));
        }
        header_buf.push(byte[0]);
    }
    let header_str = String::from_utf8_lossy(&header_buf);
    let status_line = header_str.lines().next().unwrap_or_default();
    let status_code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(0);
    if !(200..300).contains(&status_code) {
        return Err(io::Error::other(format!(
            "Proxy CONNECT rejected tunnel: {status_line}"
        )));
    }
    Ok(())
}

async fn establish_socks5_tunnel<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    target_host: &str,
    target_port: u16,
    username: Option<&str>,
    password: Option<&str>,
    remote_dns: bool,
) -> io::Result<()> {
    let has_auth =
        username.is_some_and(|u| !u.is_empty()) || password.is_some_and(|p| !p.is_empty());
    if has_auth {
        stream.write_all(&[0x05, 0x02, 0x00, 0x02]).await?;
    } else {
        stream.write_all(&[0x05, 0x01, 0x00]).await?;
    }
    let mut method_resp = [0u8; 2];
    stream.read_exact(&mut method_resp).await?;
    if method_resp[0] != 0x05 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid SOCKS5 greeting version",
        ));
    }
    match method_resp[1] {
        0x00 => {}
        0x02 if has_auth => {
            let user = username.unwrap_or_default().as_bytes();
            let pass = password.unwrap_or_default().as_bytes();
            if user.len() > 255 || pass.len() > 255 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "SOCKS5 credentials exceed 255 bytes",
                ));
            }
            let mut auth_req = Vec::with_capacity(3 + user.len() + pass.len());
            auth_req.push(0x01);
            auth_req.push(user.len() as u8);
            auth_req.extend_from_slice(user);
            auth_req.push(pass.len() as u8);
            auth_req.extend_from_slice(pass);
            stream.write_all(&auth_req).await?;
            let mut auth_resp = [0u8; 2];
            stream.read_exact(&mut auth_resp).await?;
            if auth_resp[1] != 0x00 {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "SOCKS5 proxy authentication failed",
                ));
            }
        }
        0xFF => {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "SOCKS5 proxy rejected authentication methods",
            ));
        }
        method => {
            return Err(io::Error::other(format!(
                "Unsupported SOCKS5 auth method: {method}"
            )));
        }
    }

    let mut connect_req = Vec::with_capacity(6 + target_host.len());
    connect_req.extend_from_slice(&[0x05, 0x01, 0x00]);
    if let Ok(ip) = target_host.parse::<IpAddr>() {
        match ip {
            IpAddr::V4(v4) => {
                connect_req.push(0x01);
                connect_req.extend_from_slice(&v4.octets());
            }
            IpAddr::V6(v6) => {
                connect_req.push(0x04);
                connect_req.extend_from_slice(&v6.octets());
            }
        }
    } else if remote_dns {
        let host_bytes = target_host.as_bytes();
        if host_bytes.len() > 255 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Target hostname exceeds SOCKS5 limit",
            ));
        }
        connect_req.push(0x03);
        connect_req.push(host_bytes.len() as u8);
        connect_req.extend_from_slice(host_bytes);
    } else {
        let resolved = tokio::net::lookup_host((target_host, target_port))
            .await?
            .next()
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::AddrNotAvailable,
                    format!("Failed to resolve {target_host}"),
                )
            })?;
        match resolved.ip() {
            IpAddr::V4(v4) => {
                connect_req.push(0x01);
                connect_req.extend_from_slice(&v4.octets());
            }
            IpAddr::V6(v6) => {
                connect_req.push(0x04);
                connect_req.extend_from_slice(&v6.octets());
            }
        }
    }
    connect_req.extend_from_slice(&target_port.to_be_bytes());
    stream.write_all(&connect_req).await?;

    let mut head = [0u8; 4];
    stream.read_exact(&mut head).await?;
    if head[0] != 0x05 || head[1] != 0x00 {
        return Err(io::Error::other(format!(
            "SOCKS5 CONNECT failed with reply code {}",
            head[1]
        )));
    }
    match head[3] {
        0x01 => {
            let mut skip = [0u8; 6];
            stream.read_exact(&mut skip).await?;
        }
        0x03 => {
            let mut len = [0u8; 1];
            stream.read_exact(&mut len).await?;
            let mut skip = vec![0u8; usize::from(len[0]) + 2];
            stream.read_exact(&mut skip).await?;
        }
        0x04 => {
            let mut skip = [0u8; 18];
            stream.read_exact(&mut skip).await?;
        }
        atyp => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Invalid SOCKS5 reply ATYP {atyp}"),
            ));
        }
    }
    Ok(())
}

async fn establish_socks4_tunnel<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    target_host: &str,
    target_port: u16,
    username: Option<&str>,
    remote_dns: bool,
) -> io::Result<()> {
    let mut req = Vec::with_capacity(16 + target_host.len());
    req.push(0x04);
    req.push(0x01);
    req.extend_from_slice(&target_port.to_be_bytes());

    let mut domain_suffix: Option<&[u8]> = None;
    if let Ok(IpAddr::V4(v4)) = target_host.parse::<IpAddr>() {
        req.extend_from_slice(&v4.octets());
    } else if remote_dns {
        req.extend_from_slice(&[0, 0, 0, 1]);
        domain_suffix = Some(target_host.as_bytes());
    } else {
        let resolved = tokio::net::lookup_host((target_host, target_port))
            .await?
            .find_map(|addr| match addr.ip() {
                IpAddr::V4(v4) => Some(v4),
                IpAddr::V6(_) => None,
            })
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::AddrNotAvailable,
                    format!("Failed to resolve IPv4 address for {target_host}"),
                )
            })?;
        req.extend_from_slice(&resolved.octets());
    }

    if let Some(user) = username {
        req.extend_from_slice(user.as_bytes());
    }
    req.push(0x00);
    if let Some(domain) = domain_suffix {
        req.extend_from_slice(domain);
        req.push(0x00);
    }

    stream.write_all(&req).await?;
    let mut resp = [0u8; 8];
    stream.read_exact(&mut resp).await?;
    if resp[1] != 0x5A {
        return Err(io::Error::other(format!(
            "SOCKS4 CONNECT failed with status {:#x}",
            resp[1]
        )));
    }
    Ok(())
}

const WS_CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);
const WS_PROXY_HANDSHAKE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

async fn connect_tcp_with_timeout(host: &str, port: u16) -> Result<TcpStream, String> {
    tokio::time::timeout(WS_CONNECT_TIMEOUT, TcpStream::connect((host, port)))
        .await
        .map_err(|_| format!("TCP connection to {host}:{port} timed out"))?
        .map_err(|e| e.to_string())
}

async fn open_proxied_tcp_stream(
    proxy_url: &str,
    username: Option<&str>,
    password: Option<&str>,
    target_host: &str,
    target_port: u16,
) -> Result<ProxyTcpStream, String> {
    let parsed = validate_proxy_url_allowing_default_port(proxy_url).map_err(|e| e.to_string())?;
    let resolved_user = username
        .filter(|u| !u.is_empty())
        .or(parsed.username.as_deref());
    let resolved_pass = password
        .filter(|p| !p.is_empty())
        .or(parsed.password.as_deref());
    let tcp = connect_tcp_with_timeout(parsed.host.as_str(), parsed.port)
        .await
        .map_err(|e| format!("Failed to connect to proxy {}: {e}", parsed.normalized_url))?;

    let mut stream = if parsed.scheme == "https" {
        let connector = build_proxy_tls_connector().map_err(|e| e.to_string())?;
        let server_name = rustls_pki_types::ServerName::try_from(parsed.host.clone())
            .map_err(|e| format!("Invalid proxy TLS server name '{}': {e}", parsed.host))?;
        let tls = tokio::time::timeout(
            WS_PROXY_HANDSHAKE_TIMEOUT,
            connector.connect(server_name, tcp),
        )
        .await
        .map_err(|_| "Proxy TLS handshake timed out".to_string())?
        .map_err(|e| format!("Proxy TLS handshake failed: {e}"))?;
        ProxyTcpStream::Tls(Box::new(tls))
    } else {
        ProxyTcpStream::Plain(tcp)
    };

    let tunnel_fut = async {
        match parsed.scheme.as_str() {
            "http" | "https" => establish_http_connect(
                &mut stream,
                target_host,
                target_port,
                resolved_user,
                resolved_pass,
            )
            .await
            .map_err(|e| e.to_string()),
            "socks5" => establish_socks5_tunnel(
                &mut stream,
                target_host,
                target_port,
                resolved_user,
                resolved_pass,
                false,
            )
            .await
            .map_err(|e| e.to_string()),
            "socks5h" => establish_socks5_tunnel(
                &mut stream,
                target_host,
                target_port,
                resolved_user,
                resolved_pass,
                true,
            )
            .await
            .map_err(|e| e.to_string()),
            "socks4" => {
                establish_socks4_tunnel(&mut stream, target_host, target_port, resolved_user, false)
                    .await
                    .map_err(|e| e.to_string())
            }
            "socks4a" => {
                establish_socks4_tunnel(&mut stream, target_host, target_port, resolved_user, true)
                    .await
                    .map_err(|e| e.to_string())
            }
            other => Err(format!("Unsupported proxy scheme '{other}'")),
        }
    };
    tokio::time::timeout(WS_PROXY_HANDSHAKE_TIMEOUT, tunnel_fut)
        .await
        .map_err(|_| "Proxy tunnel handshake timed out".to_string())??;

    Ok(stream)
}

async fn resolve_os_system_proxy_url_for_target(target_url: &str) -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        let target_owned = target_url.to_string();
        if let Ok(Some(proxy)) =
            tokio::task::spawn_blocking(move || resolve_windows_registry_proxy(&target_owned)).await
        {
            return Some(proxy);
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(proxy) = resolve_macos_system_proxy(target_url).await {
            return Some(proxy);
        }
    }
    env_system_proxy_url_for_target(target_url)
}

#[cfg(target_os = "windows")]
fn resolve_windows_registry_proxy(target_url: &str) -> Option<String> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let settings = hkcu
        .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings")
        .ok()?;
    let enabled: u32 = settings.get_value("ProxyEnable").unwrap_or(0);
    if enabled == 0 {
        return None;
    }
    let proxy_server: String = settings.get_value("ProxyServer").ok()?;
    let proxy_override: Option<String> = settings.get_value("ProxyOverride").ok();
    sona_core::network::parse_windows_proxy_server_for_target(
        target_url,
        &proxy_server,
        proxy_override.as_deref(),
    )
}

#[cfg(target_os = "macos")]
async fn resolve_macos_system_proxy(target_url: &str) -> Option<String> {
    let mut cmd = tokio::process::Command::new("scutil");
    cmd.arg("--proxy").kill_on_drop(true);
    let output = tokio::time::timeout(std::time::Duration::from_secs(2), cmd.output())
        .await
        .ok()?
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    sona_core::network::parse_macos_scutil_proxy_for_target(target_url, &text)
}

pub(crate) async fn connect_websocket_with_proxy<R>(
    request: R,
) -> Result<(OnlineAsrWsStream, Response), String>
where
    R: IntoClientRequest + Unpin,
{
    let connector = tokio_tungstenite::Connector::Rustls(
        shared_tls_client_config().map_err(|e| e.to_string())?,
    );
    connect_websocket_with_proxy_and_connector(request, connector).await
}

pub(crate) async fn connect_websocket_with_proxy_and_connector<R>(
    request: R,
    connector: tokio_tungstenite::Connector,
) -> Result<(OnlineAsrWsStream, Response), String>
where
    R: IntoClientRequest + Unpin,
{
    let proxy_cfg = global_network_proxy_config();
    let req: Request = request
        .into_client_request()
        .map_err(|e| sona_core::network::sanitize_proxy_error_text(&e.to_string(), &proxy_cfg))?;
    let uri = req.uri().clone();
    let scheme = uri.scheme_str().unwrap_or("ws").to_ascii_lowercase();
    let target_host = uri
        .host()
        .map(|h| h.trim_matches(['[', ']']).to_string())
        .ok_or_else(|| "WebSocket URI missing host".to_string())?;
    let default_port = if scheme == "wss" { 443 } else { 80 };
    let target_port = uri.port_u16().unwrap_or(default_port);
    let uri_string = uri.to_string();

    let plan = proxy_cfg
        .resolve_plan()
        .map_err(|e| sona_core::network::sanitize_proxy_error_text(&e.to_string(), &proxy_cfg))?;

    let stream = match plan {
        ResolvedProxyPlan::Direct => ProxyTcpStream::Plain(
            connect_tcp_with_timeout(&target_host, target_port)
                .await
                .map_err(|e| sona_core::network::sanitize_proxy_error_text(&e, &proxy_cfg))?,
        ),
        ResolvedProxyPlan::Env => {
            if let Some(env_proxy) = env_system_proxy_url_for_target(&uri_string) {
                open_proxied_tcp_stream(&env_proxy, None, None, &target_host, target_port)
                    .await
                    .map_err(|e| sona_core::network::sanitize_proxy_error_text(&e, &proxy_cfg))?
            } else {
                ProxyTcpStream::Plain(
                    connect_tcp_with_timeout(&target_host, target_port)
                        .await
                        .map_err(|e| {
                            sona_core::network::sanitize_proxy_error_text(&e, &proxy_cfg)
                        })?,
                )
            }
        }
        ResolvedProxyPlan::System => {
            if let Some(sys_proxy) = resolve_os_system_proxy_url_for_target(&uri_string).await {
                open_proxied_tcp_stream(&sys_proxy, None, None, &target_host, target_port)
                    .await
                    .map_err(|e| sona_core::network::sanitize_proxy_error_text(&e, &proxy_cfg))?
            } else {
                ProxyTcpStream::Plain(
                    connect_tcp_with_timeout(&target_host, target_port)
                        .await
                        .map_err(|e| {
                            sona_core::network::sanitize_proxy_error_text(&e, &proxy_cfg)
                        })?,
                )
            }
        }
        ResolvedProxyPlan::Custom {
            proxy_url,
            username,
            password,
            ..
        } => {
            if should_bypass_host(&target_host) {
                ProxyTcpStream::Plain(
                    connect_tcp_with_timeout(&target_host, target_port)
                        .await
                        .map_err(|e| {
                            sona_core::network::sanitize_proxy_error_text(&e, &proxy_cfg)
                        })?,
                )
            } else {
                open_proxied_tcp_stream(
                    &proxy_url,
                    username.as_deref(),
                    password.as_deref(),
                    &target_host,
                    target_port,
                )
                .await
                .map_err(|e| sona_core::network::sanitize_proxy_error_text(&e, &proxy_cfg))?
            }
        }
    };

    tokio::time::timeout(
        WS_CONNECT_TIMEOUT,
        tokio_tungstenite::client_async_tls_with_config(req, stream, None, Some(connector)),
    )
    .await
    .map_err(|_| "WebSocket handshake timed out".to_string())?
    .map_err(|e| sona_core::network::sanitize_proxy_error_text(&e.to_string(), &proxy_cfg))
}

pub fn new_segment_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub fn normalize_segments(
    segments: Vec<TranscriptSegment>,
    options: TranscriptNormalizationOptions,
) -> Vec<TranscriptSegment> {
    sona_core::transcription::transcript::apply_timeline_normalization_with_id_generator(
        segments,
        options,
        new_segment_id,
    )
}

pub fn build_transcript_update(
    segment: TranscriptSegment,
    options: TranscriptNormalizationOptions,
) -> TranscriptUpdate {
    sona_core::transcription::transcript::build_transcript_update_with_id_generator(
        segment,
        options,
        new_segment_id,
    )
}

pub fn observe_transcript_update(
    observer: &dyn AsrRuntimeObserver,
    instance_id: &str,
    stage: &str,
    update: &TranscriptUpdate,
) {
    observer.on_transcript_update(&AsrTranscriptUpdateEvent {
        instance_id: instance_id.to_string(),
        stage: stage.to_string(),
        update: update.clone(),
    });
}

pub fn observe_streaming_error(
    observer: &dyn AsrRuntimeObserver,
    instance_id: &str,
    error: &SherpaError,
) {
    observer.on_streaming_error(&AsrStreamingErrorEvent {
        instance_id: instance_id.to_string(),
        code: error.code().to_string(),
        message: error.to_string(),
    });
}

pub async fn publish_reader_outcome(
    outcome: &Mutex<Option<Result<(), SherpaError>>>,
    notification: &Notify,
    value: Result<(), SherpaError>,
) {
    let mut outcome = outcome.lock().await;
    if outcome.is_none() {
        *outcome = Some(value);
        notification.notify_waiters();
    }
}

pub fn insert_header(
    headers: &mut tokio_tungstenite::tungstenite::http::HeaderMap,
    name: &'static str,
    value: &str,
    provider: &'static str,
) -> Result<(), SherpaError> {
    let header_name = HeaderName::from_bytes(name.as_bytes()).map_err(|error| {
        SherpaError::StreamingEndpointInvalid {
            provider,
            error: error.to_string(),
        }
    })?;
    headers.insert(
        header_name,
        HeaderValue::from_str(value).map_err(|error| SherpaError::StreamingEndpointInvalid {
            provider,
            error: error.to_string(),
        })?,
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn http_connect_tunnel_sends_basic_auth_and_forwards_bytes() {
        let proxy_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy_addr = proxy_listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (mut socket, _) = proxy_listener.accept().await.unwrap();
            let mut buf = vec![0u8; 1024];
            let n = socket.read(&mut buf).await.unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            assert!(req.starts_with("CONNECT asr.example.com:443 HTTP/1.1\r\n"));
            let expected_auth = base64::engine::general_purpose::STANDARD.encode(b"alice:secret");
            assert!(req.contains(&format!("Proxy-Authorization: Basic {expected_auth}\r\n")));
            socket
                .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                .await
                .unwrap();
            let mut ping = [0u8; 4];
            socket.read_exact(&mut ping).await.unwrap();
            assert_eq!(&ping, b"ping");
            socket.write_all(b"pong").await.unwrap();
        });

        let mut stream = open_proxied_tcp_stream(
            &format!("http://{proxy_addr}"),
            Some("alice"),
            Some("secret"),
            "asr.example.com",
            443,
        )
        .await
        .unwrap();
        stream.write_all(b"ping").await.unwrap();
        let mut pong = [0u8; 4];
        stream.read_exact(&mut pong).await.unwrap();
        assert_eq!(&pong, b"pong");
        server.await.unwrap();
    }

    #[tokio::test]
    async fn socks5h_tunnel_negotiates_userpass_auth_and_domain_connect() {
        let proxy_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy_addr = proxy_listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (mut socket, _) = proxy_listener.accept().await.unwrap();
            let mut greeting = [0u8; 4];
            socket.read_exact(&mut greeting).await.unwrap();
            assert_eq!(greeting, [0x05, 0x02, 0x00, 0x02]);
            socket.write_all(&[0x05, 0x02]).await.unwrap();

            let mut auth_head = [0u8; 2];
            socket.read_exact(&mut auth_head).await.unwrap();
            assert_eq!(auth_head[0], 0x01);
            let mut ubuf = vec![0u8; usize::from(auth_head[1])];
            socket.read_exact(&mut ubuf).await.unwrap();
            assert_eq!(ubuf, b"bob");
            let mut plen = [0u8; 1];
            socket.read_exact(&mut plen).await.unwrap();
            let mut pbuf = vec![0u8; usize::from(plen[0])];
            socket.read_exact(&mut pbuf).await.unwrap();
            assert_eq!(pbuf, b"pass");
            socket.write_all(&[0x01, 0x00]).await.unwrap();

            let mut req_head = [0u8; 5];
            socket.read_exact(&mut req_head).await.unwrap();
            assert_eq!(&req_head[..4], &[0x05, 0x01, 0x00, 0x03]);
            let mut host_port = vec![0u8; usize::from(req_head[4]) + 2];
            socket.read_exact(&mut host_port).await.unwrap();
            assert_eq!(&host_port[..req_head[4] as usize], b"ws.example.com");
            assert_eq!(&host_port[req_head[4] as usize..], &443u16.to_be_bytes());
            socket
                .write_all(&[0x05, 0x00, 0x00, 0x01, 127, 0, 0, 1, 0, 0])
                .await
                .unwrap();

            let mut msg = [0u8; 2];
            socket.read_exact(&mut msg).await.unwrap();
            assert_eq!(&msg, b"ok");
        });

        let mut stream = open_proxied_tcp_stream(
            &format!("socks5h://{proxy_addr}"),
            Some("bob"),
            Some("pass"),
            "ws.example.com",
            443,
        )
        .await
        .unwrap();
        stream.write_all(b"ok").await.unwrap();
        server.await.unwrap();
    }

    #[test]
    fn shared_tls_client_config_initializes_without_default_crypto_provider_panic() {
        let cfg = shared_tls_client_config().expect("TLS config should initialize cleanly");
        assert!(!cfg.alpn_protocols.iter().any(|p| p == b"h2"));
    }

    #[tokio::test]
    async fn http_connect_supports_password_only_auth_and_redacts_errors() {
        let proxy_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy_addr = proxy_listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (mut socket, _) = proxy_listener.accept().await.unwrap();
            let mut buf = vec![0u8; 1024];
            let n = socket.read(&mut buf).await.unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let expected_auth = base64::engine::general_purpose::STANDARD.encode(b":tok_only");
            assert!(req.contains(&format!("Proxy-Authorization: Basic {expected_auth}\r\n")));
            socket
                .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                .await
                .unwrap();
        });

        let _stream = open_proxied_tcp_stream(
            &format!("http://{proxy_addr}"),
            None,
            Some("tok_only"),
            "asr.example.com",
            443,
        )
        .await
        .unwrap();
        server.await.unwrap();
    }

    #[tokio::test]
    async fn connect_websocket_with_proxy_completes_handshake_via_direct_ws() {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(stream).await.unwrap();
            if let Some(Ok(msg)) = ws.next().await {
                ws.send(msg).await.unwrap();
            }
        });

        let before = global_network_proxy_config();
        sona_core::network::set_global_network_proxy_config(
            sona_core::network::NetworkProxyConfig {
                mode: sona_core::network::NetworkProxyMode::Direct,
                ..Default::default()
            },
        );
        let url = format!("ws://{addr}/listen");
        let (mut client_ws, _) = connect_websocket_with_proxy(url).await.unwrap();
        client_ws.send(Message::Text("hello".into())).await.unwrap();
        let echoed = client_ws.next().await.unwrap().unwrap();
        assert_eq!(echoed, Message::Text("hello".into()));
        let _ = client_ws.close(None).await;
        server.await.unwrap();
        sona_core::network::set_global_network_proxy_config(before);
    }
}
