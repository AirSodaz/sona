use serde::Deserialize;
use std::path::PathBuf;

use super::error::RuntimeConfigError;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct UnifiedConfigFile {
    #[serde(flatten)]
    pub shared: SharedConfig,

    pub transcribe: Option<TranscribeConfigSection>,
    #[serde(alias = "live")]
    pub transcribe_live: Option<TranscribeLiveConfigSection>,
    pub serve: Option<ServeConfigSection>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct SharedConfig {
    pub models_dir: Option<PathBuf>,
    pub gpu_acceleration: Option<String>,
    pub vad_model_id: Option<String>,
    pub punctuation_model_id: Option<String>,
    pub online_provider: Option<String>,
    pub api_key_env: Option<String>,
    pub online_config: Option<PathBuf>,
    pub ffmpeg_enabled: Option<bool>,
    pub ffmpeg_path: Option<String>,
    pub proxy: Option<String>,

    pub model_id: Option<String>,
    pub language: Option<String>,
    pub threads: Option<i32>,
    pub enable_itn: Option<bool>,
    pub hotwords: Option<String>,
    pub quiet: Option<bool>,
    pub jobs: Option<usize>,
    #[serde(alias = "vad_buffer")]
    pub vad_buffer_size: Option<f32>,
    pub format: Option<String>,
    #[serde(alias = "save_audio")]
    pub save_wav: Option<PathBuf>,
    pub mode: Option<String>,
    pub continue_on_error: Option<bool>,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub api_key: Option<String>,
    pub ip_whitelist: Option<String>,
    pub max_streaming: Option<usize>,
    pub max_concurrent: Option<usize>,
    pub max_queue_size: Option<usize>,
    pub max_upload_size_mb: Option<usize>,
    pub job_ttl_minutes: Option<u64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TranscribeConfigSection {
    pub models_dir: Option<PathBuf>,
    pub model_id: Option<String>,
    pub vad_model_id: Option<String>,
    pub punctuation_model_id: Option<String>,
    pub language: Option<String>,
    pub online_provider: Option<String>,
    pub api_key_env: Option<String>,
    pub online_config: Option<PathBuf>,
    pub threads: Option<i32>,
    pub enable_itn: Option<bool>,
    pub hotwords: Option<String>,
    pub quiet: Option<bool>,
    pub jobs: Option<usize>,
    #[serde(alias = "vad_buffer")]
    pub vad_buffer_size: Option<f32>,
    pub format: Option<String>,
    pub gpu_acceleration: Option<String>,
    pub ffmpeg_enabled: Option<bool>,
    pub ffmpeg_path: Option<String>,
    #[serde(alias = "save_audio")]
    pub save_wav: Option<PathBuf>,
    pub mode: Option<String>,
    pub continue_on_error: Option<bool>,
    pub proxy: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TranscribeLiveConfigSection {
    pub models_dir: Option<PathBuf>,
    pub model_id: Option<String>,
    pub vad_model_id: Option<String>,
    pub punctuation_model_id: Option<String>,
    pub language: Option<String>,
    pub threads: Option<i32>,
    pub enable_itn: Option<bool>,
    pub hotwords: Option<String>,
    #[serde(alias = "vad_buffer")]
    pub vad_buffer_size: Option<f32>,
    pub online_provider: Option<String>,
    pub api_key_env: Option<String>,
    pub online_config: Option<PathBuf>,
    pub gpu_acceleration: Option<String>,
    pub input: Option<String>,
    pub device: Option<String>,
    #[serde(alias = "duration")]
    pub duration_seconds: Option<f64>,
    #[serde(alias = "stream")]
    pub stream_format: Option<String>,
    pub output_format: Option<String>,
    pub format: Option<String>,
    #[serde(alias = "save_audio")]
    pub save_wav: Option<PathBuf>,
    pub sentence_only: Option<bool>,
    pub mode: Option<String>,
    pub proxy: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ServeConfigSection {
    pub host: Option<String>,
    pub port: Option<u16>,
    pub api_key: Option<String>,
    pub models_dir: Option<PathBuf>,
    pub ip_whitelist: Option<String>,
    pub max_streaming: Option<usize>,
    pub max_concurrent: Option<usize>,
    pub max_queue_size: Option<usize>,
    pub max_upload_size_mb: Option<usize>,
    pub job_ttl_minutes: Option<u64>,
    pub gpu_acceleration: Option<String>,
    pub vad_model_id: Option<String>,
    pub punctuation_model_id: Option<String>,
    pub ffmpeg_path: Option<String>,
    pub proxy: Option<String>,
}

impl UnifiedConfigFile {
    pub fn into_transcribe_config(self) -> TranscribeConfigSection {
        let mut config = self.transcribe.unwrap_or_default();
        config.models_dir = config.models_dir.or(self.shared.models_dir);
        config.model_id = config.model_id.or(self.shared.model_id);
        config.vad_model_id = config.vad_model_id.or(self.shared.vad_model_id);
        config.punctuation_model_id = config
            .punctuation_model_id
            .or(self.shared.punctuation_model_id);
        config.language = config.language.or(self.shared.language);
        config.online_provider = config.online_provider.or(self.shared.online_provider);
        config.api_key_env = config.api_key_env.or(self.shared.api_key_env);
        config.online_config = config.online_config.or(self.shared.online_config);
        config.threads = config.threads.or(self.shared.threads);
        config.enable_itn = config.enable_itn.or(self.shared.enable_itn);
        config.hotwords = config.hotwords.or(self.shared.hotwords);
        config.quiet = config.quiet.or(self.shared.quiet);
        config.jobs = config.jobs.or(self.shared.jobs);
        config.vad_buffer_size = config.vad_buffer_size.or(self.shared.vad_buffer_size);
        config.format = config.format.or(self.shared.format);
        config.gpu_acceleration = config.gpu_acceleration.or(self.shared.gpu_acceleration);
        config.ffmpeg_enabled = config.ffmpeg_enabled.or(self.shared.ffmpeg_enabled);
        config.ffmpeg_path = config.ffmpeg_path.or(self.shared.ffmpeg_path.clone());
        config.save_wav = config.save_wav.or(self.shared.save_wav.clone());
        config.mode = config.mode.or(self.shared.mode.clone());
        config.continue_on_error = config.continue_on_error.or(self.shared.continue_on_error);
        config.proxy = config.proxy.or(self.shared.proxy.clone());
        config
    }

    pub fn into_serve_config(self) -> ServeConfigSection {
        let mut config = self.serve.unwrap_or_default();
        config.host = config.host.or(self.shared.host);
        config.port = config.port.or(self.shared.port);
        config.api_key = config.api_key.or(self.shared.api_key);
        config.models_dir = config.models_dir.or(self.shared.models_dir);
        config.ip_whitelist = config.ip_whitelist.or(self.shared.ip_whitelist);
        config.max_streaming = config.max_streaming.or(self.shared.max_streaming);
        config.max_concurrent = config.max_concurrent.or(self.shared.max_concurrent);
        config.max_queue_size = config.max_queue_size.or(self.shared.max_queue_size);
        config.max_upload_size_mb = config.max_upload_size_mb.or(self.shared.max_upload_size_mb);
        config.job_ttl_minutes = config.job_ttl_minutes.or(self.shared.job_ttl_minutes);
        config.gpu_acceleration = config.gpu_acceleration.or(self.shared.gpu_acceleration);
        config.vad_model_id = config.vad_model_id.or(self.shared.vad_model_id);
        config.punctuation_model_id = config
            .punctuation_model_id
            .or(self.shared.punctuation_model_id);
        config.ffmpeg_path = config.ffmpeg_path.or(self.shared.ffmpeg_path);
        config.proxy = config.proxy.or(self.shared.proxy);
        config
    }

    pub fn into_transcribe_live_config(self) -> TranscribeLiveConfigSection {
        let mut config = self.transcribe_live.unwrap_or_default();
        config.models_dir = config.models_dir.or(self.shared.models_dir);
        config.model_id = config.model_id.or(self.shared.model_id);
        config.vad_model_id = config.vad_model_id.or(self.shared.vad_model_id);
        config.punctuation_model_id = config
            .punctuation_model_id
            .or(self.shared.punctuation_model_id);
        config.language = config.language.or(self.shared.language);
        config.online_provider = config.online_provider.or(self.shared.online_provider);
        config.api_key_env = config.api_key_env.or(self.shared.api_key_env);
        config.online_config = config.online_config.or(self.shared.online_config);
        config.threads = config.threads.or(self.shared.threads);
        config.enable_itn = config.enable_itn.or(self.shared.enable_itn);
        config.hotwords = config.hotwords.or(self.shared.hotwords);
        config.vad_buffer_size = config.vad_buffer_size.or(self.shared.vad_buffer_size);
        config.gpu_acceleration = config.gpu_acceleration.or(self.shared.gpu_acceleration);
        config.stream_format = config.stream_format.or(config.output_format.clone());
        config.format = config.format.or(self.shared.format);
        config.save_wav = config.save_wav.or(self.shared.save_wav);
        config.mode = config.mode.or(self.shared.mode);
        config.proxy = config.proxy.or(self.shared.proxy);
        config
    }
}

pub fn parse_unified_config_file(
    contents: &str,
    source_label: &str,
) -> Result<UnifiedConfigFile, RuntimeConfigError> {
    toml::from_str(contents).map_err(|error| RuntimeConfigError::Parse {
        source_label: source_label.to_string(),
        reason: error.to_string(),
    })
}

pub fn parse_transcribe_config_file(
    contents: &str,
    source_label: &str,
) -> Result<TranscribeConfigSection, RuntimeConfigError> {
    let unified = parse_unified_config_file(contents, source_label)?;
    Ok(unified.into_transcribe_config())
}

pub fn parse_transcribe_live_config_file(
    contents: &str,
    source_label: &str,
) -> Result<TranscribeLiveConfigSection, RuntimeConfigError> {
    let unified = parse_unified_config_file(contents, source_label)?;
    Ok(unified.into_transcribe_live_config())
}

pub fn parse_serve_config_file(
    contents: &str,
    source_label: &str,
) -> Result<ServeConfigSection, RuntimeConfigError> {
    let unified = parse_unified_config_file(contents, source_label)?;
    Ok(unified.into_serve_config())
}

pub const ROOT_CONFIG_KEYS: &[&str] = &[
    "models_dir",
    "gpu_acceleration",
    "vad_model_id",
    "punctuation_model_id",
    "online_provider",
    "api_key_env",
    "online_config",
    "ffmpeg_enabled",
    "ffmpeg_path",
    "proxy",
    "model_id",
    "language",
    "threads",
    "enable_itn",
    "hotwords",
    "quiet",
    "jobs",
    "vad_buffer",
    "vad_buffer_size",
    "format",
    "save_audio",
    "save_wav",
    "mode",
    "continue_on_error",
    "host",
    "port",
    "api_key",
    "ip_whitelist",
    "max_streaming",
    "max_concurrent",
    "max_queue_size",
    "max_upload_size_mb",
    "job_ttl_minutes",
    "transcribe",
    "live",
    "transcribe_live",
    "serve",
];

pub const TRANSCRIBE_CONFIG_KEYS: &[&str] = &[
    "models_dir",
    "model_id",
    "vad_model_id",
    "punctuation_model_id",
    "language",
    "online_provider",
    "api_key_env",
    "online_config",
    "threads",
    "enable_itn",
    "hotwords",
    "quiet",
    "jobs",
    "vad_buffer",
    "vad_buffer_size",
    "format",
    "gpu_acceleration",
    "ffmpeg_enabled",
    "ffmpeg_path",
    "save_audio",
    "save_wav",
    "mode",
    "continue_on_error",
    "proxy",
];

pub const LIVE_CONFIG_KEYS: &[&str] = &[
    "models_dir",
    "model_id",
    "vad_model_id",
    "punctuation_model_id",
    "language",
    "online_provider",
    "api_key_env",
    "online_config",
    "threads",
    "enable_itn",
    "hotwords",
    "quiet",
    "duration",
    "duration_seconds",
    "vad_buffer",
    "vad_buffer_size",
    "gpu_acceleration",
    "ffmpeg_path",
    "save_audio",
    "save_wav",
    "device",
    "input",
    "stream",
    "stream_format",
    "output_format",
    "format",
    "sentence_only",
    "mode",
    "continue_on_error",
    "proxy",
];

pub const SERVE_CONFIG_KEYS: &[&str] = &[
    "host",
    "port",
    "api_key",
    "ip_whitelist",
    "max_streaming",
    "max_concurrent",
    "max_queue_size",
    "max_upload_size_mb",
    "job_ttl_minutes",
    "models_dir",
    "gpu_acceleration",
    "vad_model_id",
    "punctuation_model_id",
    "ffmpeg_path",
    "proxy",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_merges_online_asr_config() {
        let toml = r#"
online_provider = "shared-provider"
api_key_env = "SHARED_KEY"

[transcribe]
model_id = "test-model"

[transcribe_live]
online_provider = "live-provider"
online_config = "./live-config.json"
"#;
        let transcribe = parse_transcribe_config_file(toml, "test").unwrap();
        assert_eq!(
            transcribe.online_provider.as_deref(),
            Some("shared-provider")
        );
        assert_eq!(transcribe.api_key_env.as_deref(), Some("SHARED_KEY"));
        assert!(transcribe.online_config.is_none());

        let live = parse_transcribe_live_config_file(toml, "test").unwrap();
        assert_eq!(live.online_provider.as_deref(), Some("live-provider"));
        assert_eq!(live.api_key_env.as_deref(), Some("SHARED_KEY"));
        assert_eq!(
            live.online_config,
            Some(PathBuf::from("./live-config.json"))
        );
    }

    #[test]
    fn parses_live_config_section_alias() {
        let toml = r#"
model_id = "shared-model"

[live]
model_id = "test-live"
duration_seconds = 45.0
"#;
        let live = parse_transcribe_live_config_file(toml, "test").unwrap();
        assert_eq!(live.model_id.as_deref(), Some("test-live"));
        assert_eq!(live.duration_seconds, Some(45.0));
    }

    #[test]
    fn parses_config_aliases_and_extended_fields() {
        let toml = r#"
vad_buffer = 1.5
save_audio = "./recordings/all.wav"
mode = "bilingual"
continue_on_error = true

[transcribe]
save_wav = "./transcribe.wav"

[live]
duration = 30.0
stream = "ndjson"
sentence_only = true
"#;
        let transcribe = parse_transcribe_config_file(toml, "test").unwrap();
        assert_eq!(transcribe.vad_buffer_size, Some(1.5));
        assert_eq!(transcribe.save_wav, Some(PathBuf::from("./transcribe.wav")));
        assert_eq!(transcribe.mode.as_deref(), Some("bilingual"));
        assert_eq!(transcribe.continue_on_error, Some(true));

        let live = parse_transcribe_live_config_file(toml, "test").unwrap();
        assert_eq!(live.vad_buffer_size, Some(1.5));
        assert_eq!(live.duration_seconds, Some(30.0));
        assert_eq!(live.stream_format.as_deref(), Some("ndjson"));
        assert_eq!(live.sentence_only, Some(true));
        assert_eq!(live.save_wav, Some(PathBuf::from("./recordings/all.wav")));
        assert_eq!(live.mode.as_deref(), Some("bilingual"));
    }

    #[test]
    fn parses_shared_and_section_proxy_fields() {
        let toml = r#"
proxy = "http://127.0.0.1:7890"

[transcribe]
proxy = "direct"

[serve]
port = 14200
"#;
        let unified = parse_unified_config_file(toml, "test").unwrap();
        assert_eq!(
            unified.shared.proxy.as_deref(),
            Some("http://127.0.0.1:7890")
        );

        let transcribe = parse_transcribe_config_file(toml, "test").unwrap();
        assert_eq!(transcribe.proxy.as_deref(), Some("direct"));

        let live = parse_transcribe_live_config_file(toml, "test").unwrap();
        assert_eq!(live.proxy.as_deref(), Some("http://127.0.0.1:7890"));

        let serve = parse_serve_config_file(toml, "test").unwrap();
        assert_eq!(serve.proxy.as_deref(), Some("http://127.0.0.1:7890"));
    }

    #[test]
    fn config_key_slices_have_no_duplicates() {
        use std::collections::HashSet;
        for (name, slice) in [
            ("ROOT_CONFIG_KEYS", ROOT_CONFIG_KEYS),
            ("TRANSCRIBE_CONFIG_KEYS", TRANSCRIBE_CONFIG_KEYS),
            ("LIVE_CONFIG_KEYS", LIVE_CONFIG_KEYS),
            ("SERVE_CONFIG_KEYS", SERVE_CONFIG_KEYS),
        ] {
            let mut seen = HashSet::new();
            for key in slice {
                assert!(
                    seen.insert(key),
                    "Duplicate key '{}' found in {}",
                    key,
                    name
                );
            }
        }
    }
}
