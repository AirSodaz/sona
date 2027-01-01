//! Native Auto-Updater compatible 1:1 with Sona's Tauri `updater.json` release
//! manifest and Minisign public-key verification (`tauri.conf.json`).

use std::collections::HashMap;
use std::path::PathBuf;

use base64::Engine as _;
use futures_util::StreamExt as _;
use minisign_verify::{PublicKey, Signature};
use semver::Version;
use serde::{Deserialize, Serialize};
use sona_core::network::{NetworkProxyConfig, NetworkProxyMode};

/// Same release manifest URL configured in `platforms/desktop/tauri.conf.json`.
pub const DEFAULT_UPDATER_ENDPOINT: &str =
    "https://github.com/AirSodaz/sona/releases/latest/download/updater.json";

/// Same base64-encoded Minisign public key configured in `tauri.conf.json`.
pub const SONA_UPDATER_PUBKEY_B64: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDJBRjZCREYyRkM4QUU4NEIKUldSTDZJcjg4cjMyS3ZDb3d0Ry9adnE5TWoyN1FMeSsyMEFTUDdObVNtQnZuR1dnV3EwSVNETy8K";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdaterManifest {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub pub_date: Option<String>,
    #[serde(default)]
    pub platforms: HashMap<String, UpdaterPlatformEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdaterPlatformEntry {
    pub signature: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvailableUpdate {
    pub current_version: String,
    pub new_version: String,
    pub notes: String,
    pub pub_date: Option<String>,
    pub download_url: String,
    pub signature: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheckOutcome {
    UpToDate { current_version: String },
    UpdateAvailable(AvailableUpdate),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdaterUiState {
    Idle,
    Checking,
    UpToDate,
    Available(AvailableUpdate),
    Downloading {
        update: AvailableUpdate,
        progress_pct: u8,
    },
    ReadyToInstall {
        update: AvailableUpdate,
        installer_path: PathBuf,
    },
    Error(String),
}

/// Returns the Tauri-compatible platform key for the current OS & architecture.
pub fn current_updater_target() -> &'static str {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        "windows-x86_64"
    }
    #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
    {
        "windows-aarch64"
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "darwin-aarch64"
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        "darwin-x86_64"
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        "linux-x86_64"
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        "linux-aarch64"
    }
    #[cfg(not(any(
        all(target_os = "windows", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "aarch64"),
    )))]
    {
        "unknown"
    }
}

/// Decodes Sona's base64-wrapped Minisign public key from `tauri.conf.json`.
pub fn load_sona_public_key() -> Result<PublicKey, String> {
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(SONA_UPDATER_PUBKEY_B64)
        .map_err(|e| format!("invalid updater pubkey base64: {e}"))?;
    let text = String::from_utf8(decoded).map_err(|e| format!("invalid pubkey utf8: {e}"))?;
    PublicKey::decode(&text).map_err(|e| format!("invalid minisign public key: {e}"))
}

/// Evaluates a parsed manifest against `current_version` and `target_key`.
pub fn evaluate_manifest(
    manifest: &UpdaterManifest,
    current_version: &str,
    target_key: &str,
) -> Result<UpdateCheckOutcome, String> {
    let current = Version::parse(current_version.trim_start_matches('v'))
        .map_err(|e| format!("invalid current semver '{current_version}': {e}"))?;
    let remote = Version::parse(manifest.version.trim_start_matches('v'))
        .map_err(|e| format!("invalid remote semver '{}': {e}", manifest.version))?;

    if remote <= current {
        return Ok(UpdateCheckOutcome::UpToDate {
            current_version: current.to_string(),
        });
    }

    let entry = manifest.platforms.get(target_key).ok_or_else(|| {
        format!(
            "release {} has no build for '{target_key}'",
            manifest.version
        )
    })?;

    Ok(UpdateCheckOutcome::UpdateAvailable(AvailableUpdate {
        current_version: current.to_string(),
        new_version: remote.to_string(),
        notes: manifest.notes.clone(),
        pub_date: manifest.pub_date.clone(),
        download_url: entry.url.clone(),
        signature: entry.signature.clone(),
    }))
}

/// Verifies downloaded bytes against a base64-encoded (or raw) Minisign signature.
pub fn verify_update_signature(
    payload: &[u8],
    signature_field: &str,
    public_key: &PublicKey,
) -> Result<(), String> {
    let decoded_sig = base64::engine::general_purpose::STANDARD
        .decode(signature_field.trim())
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .unwrap_or_else(|| signature_field.to_string());

    let signature = Signature::decode(&decoded_sig)
        .map_err(|e| format!("failed to parse Minisign signature: {e}"))?;

    public_key
        .verify(payload, &signature, false)
        .map_err(|e| format!("Minisign signature verification failed: {e}"))
}

fn build_http_client(proxy: Option<&NetworkProxyConfig>) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder()
        .user_agent(format!("Sona/{}", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(30));

    if let Some(cfg) = proxy {
        match cfg.mode {
            NetworkProxyMode::Direct => {
                builder = builder.no_proxy();
            }
            NetworkProxyMode::Custom if !cfg.url.trim().is_empty() => {
                let p = reqwest::Proxy::all(cfg.url.trim())
                    .map_err(|e| format!("invalid proxy URL '{}': {e}", cfg.url))?;
                builder = builder.proxy(p);
            }
            _ => {}
        }
    }

    builder
        .build()
        .map_err(|e| format!("failed to initialize updater HTTP client: {e}"))
}

/// Fetches Sona's `updater.json` release manifest and checks for a newer version.
pub async fn check_for_updates(
    endpoint: Option<&str>,
    proxy: Option<&NetworkProxyConfig>,
) -> Result<UpdateCheckOutcome, String> {
    let url = endpoint.unwrap_or(DEFAULT_UPDATER_ENDPOINT);
    let client = build_http_client(proxy)?;
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("failed to reach update server: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "update server returned HTTP {}",
            resp.status().as_u16()
        ));
    }
    let manifest: UpdaterManifest = resp
        .json()
        .await
        .map_err(|e| format!("invalid updater manifest JSON: {e}"))?;
    evaluate_manifest(
        &manifest,
        env!("CARGO_PKG_VERSION"),
        current_updater_target(),
    )
}

/// Downloads the update asset, reports `0..=100` percentage progress, verifies
/// its Minisign signature against Sona's embedded public key, and saves it to a
/// temporary installer file ready to launch.
pub async fn download_and_verify_update(
    update: &AvailableUpdate,
    proxy: Option<&NetworkProxyConfig>,
    mut on_progress: impl FnMut(u8),
) -> Result<PathBuf, String> {
    let client = build_http_client(proxy)?;
    let resp = client
        .get(&update.download_url)
        .send()
        .await
        .map_err(|e| format!("download failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("download returned HTTP {}", resp.status().as_u16()));
    }

    let total = resp.content_length().unwrap_or(0);
    let mut downloaded: u64 = 0;
    let mut bytes = Vec::with_capacity(total.min(64 * 1024 * 1024) as usize);
    let mut stream = resp.bytes_stream();

    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("download stream error: {e}"))?;
        downloaded = downloaded.saturating_add(chunk.len() as u64);
        bytes.extend_from_slice(&chunk);
        if let Some(pct) = downloaded.saturating_mul(100).checked_div(total) {
            on_progress(pct.min(99) as u8);
        }
    }

    let pubkey = load_sona_public_key()?;
    verify_update_signature(&bytes, &update.signature, &pubkey)?;
    on_progress(100);

    let file_name = update
        .download_url
        .rsplit('/')
        .next()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("sona-update.bin");
    let target_dir = std::env::temp_dir().join("sona-updates");
    std::fs::create_dir_all(&target_dir)
        .map_err(|e| format!("failed to create update temp dir: {e}"))?;
    let dest = target_dir.join(file_name);
    std::fs::write(&dest, &bytes)
        .map_err(|e| format!("failed to write verified installer: {e}"))?;
    Ok(dest)
}

/// Launches the verified downloaded installer using the OS default handler.
pub fn launch_verified_installer(installer_path: &std::path::Path) -> Result<(), String> {
    open::that(installer_path).map_err(|e| format!("failed to launch installer: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_embedded_sona_minisign_public_key() {
        let key = load_sona_public_key();
        assert!(key.is_ok(), "embedded Sona Minisign pubkey must decode");
    }

    #[test]
    fn evaluates_semver_manifest_and_platform_selection() {
        let mut platforms = HashMap::new();
        platforms.insert(
            "windows-x86_64".to_string(),
            UpdaterPlatformEntry {
                signature: "sig".to_string(),
                url: "https://example.com/Sona_0.11.0_x64-setup.exe".to_string(),
            },
        );
        let manifest = UpdaterManifest {
            version: "0.11.0".to_string(),
            notes: "Big GPUI release".to_string(),
            pub_date: Some("2026-04-01T00:00:00Z".to_string()),
            platforms,
        };

        let newer = evaluate_manifest(&manifest, "0.10.14", "windows-x86_64").unwrap();
        assert!(matches!(newer, UpdateCheckOutcome::UpdateAvailable(_)));

        let same = evaluate_manifest(&manifest, "0.11.0", "windows-x86_64").unwrap();
        assert!(matches!(same, UpdateCheckOutcome::UpToDate { .. }));
    }
}
