use clap::Args;
use clap::builder::PossibleValuesParser;
use serde_json::{Map, Value};
use sona_core::ports::asr::{
    AsrEngineConfig, AsrMode, AsrPortError, AsrPortErrorKind, AsrTranscriptionRequest,
    OnlineAsrProviderRequest, find_online_asr_provider, online_asr_provider_ids,
};
use sona_core::transcription::postprocess::{
    TranscriptNormalizationOptions, TranscriptPostprocessOptions,
};
use std::path::{Path, PathBuf};

use crate::table::{append_table_row, append_table_separator, column_widths};
use crate::{CliError, CliResult};

fn online_provider_value_parser() -> PossibleValuesParser {
    PossibleValuesParser::new(online_asr_provider_ids())
}

#[derive(Clone, Default, Args)]
pub(crate) struct OnlineAsrArgs {
    /// Use an online ASR provider instead of local Sherpa ASR (alias: --provider).
    #[arg(
        long,
        value_name = "PROVIDER",
        value_parser = online_provider_value_parser(),
        alias = "provider",
        help_heading = "Online ASR"
    )]
    pub(crate) online_provider: Option<String>,
    /// Direct API key for the online ASR provider. Takes precedence over --api-key-env.
    #[arg(long = "api-key", value_name = "KEY", help_heading = "Online ASR")]
    pub(crate) api_key: Option<String>,
    /// Environment variable containing the online ASR API key. Default env vars:
    /// volcengine-doubao: SONA_VOLCENGINE_ASR_API_KEY, groq-whisper: GROQ_API_KEY,
    /// mistral-voxtral: MISTRAL_API_KEY, openai-whisper: OPENAI_API_KEY,
    /// deepgram: DEEPGRAM_API_KEY, assemblyai: ASSEMBLYAI_API_KEY, elevenlabs: ELEVENLABS_API_KEY.
    #[arg(long, value_name = "NAME", help_heading = "Online ASR")]
    pub(crate) api_key_env: Option<String>,
    /// Override the model name for the online ASR provider (e.g. whisper-large-v3, nova-2).
    #[arg(
        long = "online-model",
        value_name = "MODEL",
        help_heading = "Online ASR"
    )]
    pub(crate) online_model: Option<String>,
    /// Pass arbitrary KEY=VALUE configuration options to the online provider (can be repeated).
    #[arg(long = "online-param", value_name = "KEY=VALUE", action = clap::ArgAction::Append, help_heading = "Online ASR")]
    pub(crate) online_params: Vec<String>,
    /// JSON object overriding non-secret provider endpoint or model settings.
    #[arg(long, value_name = "FILE", help_heading = "Online ASR")]
    pub(crate) online_config: Option<PathBuf>,
}

impl std::fmt::Debug for OnlineAsrArgs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let redacted_params = self
            .online_params
            .iter()
            .map(|p| match p.split_once('=') {
                Some((k, _)) => format!("{k}=***REDACTED***"),
                None => "***REDACTED***".to_string(),
            })
            .collect::<Vec<_>>();
        f.debug_struct("OnlineAsrArgs")
            .field("online_provider", &self.online_provider)
            .field("api_key", &self.api_key.as_ref().map(|_| "***REDACTED***"))
            .field("api_key_env", &self.api_key_env)
            .field("online_model", &self.online_model)
            .field("online_params", &redacted_params)
            .field("online_config", &self.online_config)
            .finish()
    }
}

impl OnlineAsrArgs {
    pub(crate) fn is_online(&self) -> bool {
        self.online_provider.is_some()
    }
    pub(crate) fn validate_provider_presence(&self) -> CliResult<()> {
        if self.online_provider.is_none() {
            if self.api_key.is_some() {
                return Err(CliError::Validation(
                    "--api-key requires an online ASR provider. Specify --online-provider or configure online_provider in your config file.".to_string(),
                ));
            }
            if self.api_key_env.is_some() {
                return Err(CliError::Validation(
                    "--api-key-env requires an online ASR provider. Specify --online-provider or configure online_provider in your config file.".to_string(),
                ));
            }
            if self.online_config.is_some() {
                return Err(CliError::Validation(
                    "--online-config requires an online ASR provider. Specify --online-provider or configure online_provider in your config file.".to_string(),
                ));
            }
            if self.online_model.is_some() {
                return Err(CliError::Validation(
                    "--online-model requires an online ASR provider. Specify --online-provider or configure online_provider in your config file.".to_string(),
                ));
            }
            if !self.online_params.is_empty() {
                return Err(CliError::Validation(
                    "--online-param requires an online ASR provider. Specify --online-provider or configure online_provider in your config file.".to_string(),
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn resolve_with_config(
        &self,
        config_provider: Option<String>,
        config_api_key_env: Option<String>,
        config_online_config: Option<PathBuf>,
    ) -> CliResult<Self> {
        let same_provider = match (&self.online_provider, &config_provider) {
            (Some(cli_p), Some(cfg_p)) => cli_p == cfg_p,
            (None, _) => true,
            _ => false,
        };

        let resolved = Self {
            online_provider: self.online_provider.clone().or(config_provider),
            api_key: self.api_key.clone(),
            api_key_env: if same_provider {
                self.api_key_env.clone().or(config_api_key_env)
            } else {
                self.api_key_env.clone()
            },
            online_config: if same_provider {
                self.online_config.clone().or(config_online_config)
            } else {
                self.online_config.clone()
            },
            online_model: self.online_model.clone(),
            online_params: self.online_params.clone(),
        };
        resolved.validate_provider_presence()?;
        Ok(resolved)
    }
    pub(crate) fn build_request(
        &self,
        mode: AsrMode,
        language: String,
        enable_itn: bool,
        hotwords: Option<String>,
    ) -> CliResult<AsrTranscriptionRequest> {
        self.build_request_with(mode, language, enable_itn, hotwords, |name| {
            std::env::var(name).map_err(|_| ())
        })
    }

    fn build_request_with<F>(
        &self,
        mode: AsrMode,
        language: String,
        enable_itn: bool,
        hotwords: Option<String>,
        read_env: F,
    ) -> CliResult<AsrTranscriptionRequest>
    where
        F: FnOnce(&str) -> Result<String, ()>,
    {
        self.build_request_with_warn(mode, language, enable_itn, hotwords, read_env, |warning| {
            log::warn!("{warning}");
        })
    }

    fn build_request_with_warn<F, W>(
        &self,
        mode: AsrMode,
        language: String,
        enable_itn: bool,
        hotwords: Option<String>,
        read_env: F,
        mut warn: W,
    ) -> CliResult<AsrTranscriptionRequest>
    where
        F: FnOnce(&str) -> Result<String, ()>,
        W: FnMut(&str),
    {
        let provider_id = self.online_provider.as_deref().ok_or_else(|| {
            CliError::Validation("Missing required --online-provider.".to_string())
        })?;
        let manifest = find_online_asr_provider(provider_id).ok_or_else(|| {
            CliError::Validation(format!(
                "Online ASR provider manifest is missing {provider_id}."
            ))
        })?;
        if mode == AsrMode::Streaming && !manifest.streaming.supported.unwrap_or(false) {
            return Err(CliError::Validation(format!(
                "Online ASR provider {provider_id} does not support streaming transcription."
            )));
        }

        let mut config = manifest.defaults.clone();
        let config_object = config.as_object_mut().ok_or_else(|| {
            CliError::Validation(format!(
                "Online ASR provider defaults for {provider_id} must be a JSON object."
            ))
        })?;
        if let Some(path) = self.online_config.as_deref() {
            merge_config_overrides(config_object, path)?;
        }
        if let Some(model) = &self.online_model {
            config_object.insert("model".to_string(), Value::String(model.clone()));
        }
        for param in &self.online_params {
            let (key, value) = param.split_once('=').ok_or_else(|| {
                CliError::Validation(format!(
                    "Invalid --online-param '{param}'. Expected format: KEY=VALUE"
                ))
            })?;
            let key = key.trim();
            let value = value.trim();
            if key.is_empty() {
                return Err(CliError::Validation(format!(
                    "Invalid --online-param '{param}': key cannot be empty."
                )));
            }
            let normalized = key
                .chars()
                .filter(|c| *c != '_' && *c != '-')
                .collect::<String>()
                .to_ascii_lowercase();
            if normalized.contains("apikey")
                || normalized.contains("secret")
                || normalized.contains("token")
                || normalized.contains("password")
                || normalized.contains("credential")
                || normalized.contains("auth")
            {
                return Err(CliError::Validation(format!(
                    "Sensitive credential '{key}' cannot be passed via --online-param; use --api-key-env instead."
                )));
            }
            let json_val =
                serde_json::from_str(value).unwrap_or_else(|_| Value::String(value.to_string()));
            config_object.insert(key.to_string(), json_val);
        }
        let api_key = if let Some(direct_key) = &self.api_key {
            if direct_key.trim().is_empty() {
                return Err(CliError::Validation(
                    "--api-key must not be empty.".to_string(),
                ));
            }
            warn(
                "Warning: Passing API keys via --api-key exposes them in OS process tables. Consider using --api-key-env instead.",
            );
            direct_key.clone()
        } else {
            let env_name = self
                .api_key_env
                .as_deref()
                .or_else(|| manifest.default_api_key_env())
                .ok_or_else(|| {
                    CliError::Validation(format!(
                        "Online ASR provider {provider_id} does not declare a default API key environment variable; specify one with --api-key-env or --api-key."
                    ))
                })?;
            if env_name.trim().is_empty() {
                return Err(CliError::Validation(
                    "--api-key-env must not be empty.".to_string(),
                ));
            }
            let key = read_env(env_name).map_err(|()| {
                CliError::Validation(format!(
                    "Online ASR API key environment variable {env_name} is not set or is not valid UTF-8."
                ))
            })?;
            if key.trim().is_empty() {
                return Err(CliError::Validation(format!(
                    "Online ASR API key environment variable {env_name} is empty."
                )));
            }
            key
        };
        config_object.insert("apiKey".to_string(), Value::String(api_key));

        Ok(AsrTranscriptionRequest {
            mode,
            language,
            enable_itn,
            normalization_options: TranscriptNormalizationOptions::default(),
            postprocess_options: TranscriptPostprocessOptions::default(),
            hotwords,
            speaker_processing: None,
            engine_config: AsrEngineConfig::Online {
                ffmpeg_enabled: None,
                ffmpeg_path: None,
                provider: OnlineAsrProviderRequest {
                    provider_id: provider_id.to_string(),
                    profile_id: manifest.profile_id.clone(),
                    config,
                },
            },
        })
    }
}

fn merge_config_overrides(target: &mut Map<String, Value>, path: &Path) -> CliResult<()> {
    let bytes = std::fs::read(path).map_err(|error| {
        CliError::Io(format!(
            "Failed to read online ASR config {}: {error}",
            path.display()
        ))
    })?;
    let overrides: Value = serde_json::from_slice(&bytes).map_err(|error| {
        CliError::Validation(format!(
            "Invalid online ASR config JSON in {}: {error}",
            path.display()
        ))
    })?;
    let overrides = overrides.as_object().ok_or_else(|| {
        CliError::Validation(format!(
            "Online ASR config {} must contain a JSON object.",
            path.display()
        ))
    })?;
    for (key, value) in overrides {
        let normalized = key
            .chars()
            .filter(|character| *character != '_' && *character != '-')
            .collect::<String>()
            .to_ascii_lowercase();
        if normalized == "apikey" {
            return Err(CliError::Validation(format!(
                "Online ASR config {} must not contain an API key; use --api-key-env instead.",
                path.display()
            )));
        }
        target.insert(key.clone(), value.clone());
    }
    Ok(())
}

pub(crate) fn map_asr_error(error: AsrPortError) -> CliError {
    match error.kind {
        AsrPortErrorKind::InvalidRequest | AsrPortErrorKind::Unsupported => {
            CliError::Validation(error.to_string())
        }
        AsrPortErrorKind::FileSystem => CliError::Io(error.to_string()),
        AsrPortErrorKind::Model => CliError::Model(error.to_string()),
        AsrPortErrorKind::Authentication
        | AsrPortErrorKind::RateLimited
        | AsrPortErrorKind::Timeout
        | AsrPortErrorKind::Network
        | AsrPortErrorKind::Protocol
        | AsrPortErrorKind::Unavailable => CliError::Network(error.to_string()),
        AsrPortErrorKind::Runtime => CliError::Other(error.to_string()),
    }
}
pub(crate) fn render_online_providers_table() -> String {
    let providers = sona_core::ports::asr::online_asr_providers();
    let headers = ["PROVIDER", "DEFAULT_ENV_VAR", "STATUS", "MODES"];
    let mut rows = Vec::new();
    for p in providers {
        let env_var = p.default_api_key_env().unwrap_or("-");
        let is_configured = p
            .default_api_key_env()
            .is_some_and(|var| std::env::var_os(var).is_some_and(|val| !val.is_empty()));
        let status = if is_configured {
            "configured"
        } else {
            "not set"
        };
        let mut modes = vec!["batch"];
        if p.streaming.supported.unwrap_or(false) {
            modes.push("streaming");
        }
        rows.push([
            p.id.clone(),
            env_var.to_string(),
            status.to_string(),
            modes.join(", "),
        ]);
    }
    let widths = column_widths(&headers, &rows);
    let mut out = String::new();
    append_table_row(&mut out, &headers, &widths);
    append_table_separator(&mut out, &widths);
    for row in rows {
        append_table_row(&mut out, &[&row[0], &row[1], &row[2], &row[3]], &widths);
    }
    out
}

pub(crate) fn render_online_providers_with_models() -> String {
    let providers = sona_core::ports::asr::online_asr_providers();
    let mut out = String::new();
    out.push_str("Supported Online ASR Providers & Models:\n\n");

    for p in providers {
        let env_var = p.default_api_key_env().unwrap_or("-");
        let is_configured = p
            .default_api_key_env()
            .is_some_and(|var| std::env::var_os(var).is_some_and(|val| !val.is_empty()));
        let status = if is_configured {
            "configured"
        } else {
            "not set"
        };
        let mut modes = vec!["batch"];
        if p.streaming.supported.unwrap_or(false) {
            modes.push("streaming");
        }

        out.push_str(&format!(
            "{} (Status: {}, Env: {}, Modes: {})\n",
            p.id,
            status,
            env_var,
            modes.join(", ")
        ));
        if p.models.is_empty() {
            out.push_str("  (no curated models listed; pass custom model via --online-model)\n");
        } else {
            for m in &p.models {
                let default_tag = if m.is_default.unwrap_or(false) {
                    " [default]"
                } else {
                    ""
                };
                let modes_tag = if m.modes.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", m.modes.join(", "))
                };
                let desc = m
                    .description
                    .as_deref()
                    .map(|d| format!(" - {d}"))
                    .unwrap_or_default();
                out.push_str(&format!(
                    "  * {}{}{}: {}{}\n",
                    m.id, default_tag, modes_tag, m.name, desc
                ));
            }
        }
        out.push('\n');
    }
    out.push_str("Run 'sona-cli providers <PROVIDER>' for details on a specific provider.\n");
    out
}

pub(crate) fn render_online_provider_detail(provider_id: &str) -> CliResult<String> {
    let provider = sona_core::ports::asr::find_online_asr_provider(provider_id).ok_or_else(|| {
        CliError::Validation(format!(
            "Unknown online ASR provider '{provider_id}'. Run 'sona-cli providers' to see available providers."
        ))
    })?;

    let env_var = provider.default_api_key_env().unwrap_or("-");
    let is_configured = provider
        .default_api_key_env()
        .is_some_and(|var| std::env::var_os(var).is_some_and(|val| !val.is_empty()));
    let status = if is_configured {
        "configured"
    } else {
        "not set"
    };
    let mut modes = vec!["batch"];
    if provider.streaming.supported.unwrap_or(false) {
        modes.push("streaming");
    }

    let mut out = String::new();
    out.push_str(&format!("Provider: {}\n", provider.id));
    out.push_str(&format!("Status:   {} (Env: {})\n", status, env_var));
    out.push_str(&format!("Modes:    {}\n", modes.join(", ")));
    if !provider.languages.is_empty() {
        let sample_len = provider.languages.len().min(12);
        let sample = provider.languages[..sample_len].join(", ");
        if provider.languages.len() > sample_len {
            out.push_str(&format!(
                "Languages ({}): {}, ...\n",
                provider.languages.len(),
                sample
            ));
        } else {
            out.push_str(&format!(
                "Languages ({}): {}\n",
                provider.languages.len(),
                sample
            ));
        }
    }
    out.push('\n');
    out.push_str("Supported Models:\n");

    let headers = ["MODEL ID", "NAME", "MODES", "DEFAULT", "DESCRIPTION"];
    let rows: Vec<[String; 5]> = provider
        .models
        .iter()
        .map(|m| {
            [
                m.id.clone(),
                m.name.clone(),
                m.modes.join(", "),
                if m.is_default.unwrap_or(false) {
                    "yes"
                } else {
                    "-"
                }
                .to_string(),
                m.description.clone().unwrap_or_default(),
            ]
        })
        .collect();

    let widths = column_widths(&headers, &rows);
    append_table_row(&mut out, &headers, &widths);
    append_table_separator(&mut out, &widths);
    for row in &rows {
        append_table_row(
            &mut out,
            &[&row[0], &row[1], &row[2], &row[3], &row[4]],
            &widths,
        );
    }

    out.push_str("\nUsage Examples:\n");
    let sample_model = provider
        .models
        .iter()
        .find(|m| m.is_default.unwrap_or(false))
        .or_else(|| provider.models.first())
        .map(|m| m.id.as_str())
        .unwrap_or("model-name");
    out.push_str(&format!(
        "  sona-cli transcribe ./audio.wav --online-provider {} --online-model {}\n",
        provider.id, sample_model
    ));
    if provider.streaming.supported.unwrap_or(false) {
        out.push_str(&format!(
            "  sona-cli live --online-provider {} --stream ndjson\n",
            provider.id
        ));
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use serde_json::json;
    use sona_core::ports::asr::{
        ASSEMBLYAI_PROVIDER_ID, DEEPGRAM_PROVIDER_ID, ELEVENLABS_PROVIDER_ID,
        GROQ_WHISPER_PROVIDER_ID, OPENAI_WHISPER_PROVIDER_ID, VOLCENGINE_DOUBAO_PROVIDER_ID,
        online_asr_providers,
    };
    use tempfile::tempdir;

    fn online_args(provider: impl Into<String>) -> OnlineAsrArgs {
        OnlineAsrArgs {
            online_provider: Some(provider.into()),
            ..Default::default()
        }
    }
    #[test]
    fn builds_batch_request_without_persisting_the_secret() {
        let request = online_args(GROQ_WHISPER_PROVIDER_ID)
            .build_request_with(AsrMode::Batch, "en".to_string(), false, None, |name| {
                assert_eq!(name, "GROQ_API_KEY");
                Ok("secret-value".to_string())
            })
            .unwrap();

        assert_eq!(request.provider_id(), GROQ_WHISPER_PROVIDER_ID);
        let AsrEngineConfig::Online { provider, .. } = request.engine_config else {
            panic!("expected online request");
        };
        assert_eq!(provider.config["apiKey"], "secret-value");
    }

    #[test]
    fn rejects_batch_only_provider_for_streaming() {
        let error = online_args(GROQ_WHISPER_PROVIDER_ID)
            .build_request_with(AsrMode::Streaming, "auto".to_string(), false, None, |_| {
                Ok("secret-value".to_string())
            })
            .unwrap_err();

        assert!(error.to_string().contains("does not support streaming"));
    }

    #[test]
    fn merges_config_overrides_and_rejects_api_keys() {
        let directory = tempdir().unwrap();
        let config_path = directory.path().join("online.json");
        std::fs::write(
            &config_path,
            serde_json::to_vec(&json!({"model": "whisper-large-v3"})).unwrap(),
        )
        .unwrap();
        let args = OnlineAsrArgs {
            online_provider: Some(GROQ_WHISPER_PROVIDER_ID.to_string()),
            api_key: None,
            api_key_env: Some("CUSTOM_ASR_KEY".to_string()),
            online_config: Some(config_path.clone()),
            ..Default::default()
        };
        let request = args
            .build_request_with(AsrMode::Batch, "auto".to_string(), false, None, |name| {
                assert_eq!(name, "CUSTOM_ASR_KEY");
                Ok("secret-value".to_string())
            })
            .unwrap();
        let AsrEngineConfig::Online { provider, .. } = request.engine_config else {
            panic!("expected online request");
        };
        assert_eq!(provider.config["model"], "whisper-large-v3");

        std::fs::write(&config_path, br#"{"api_key":"must-not-be-stored"}"#).unwrap();
        let error = args
            .build_request_with(AsrMode::Batch, "auto".to_string(), false, None, |_| {
                Ok("secret-value".to_string())
            })
            .unwrap_err();
        assert!(error.to_string().contains("must not contain an API key"));
    }

    #[test]
    fn manifest_providers_have_correct_env_and_id() {
        for provider in online_asr_providers() {
            assert!(!provider.id.is_empty());
            assert!(
                provider.default_api_key_env().is_some(),
                "provider {} must declare a default api key env",
                provider.id
            );
        }
        assert_eq!(
            find_online_asr_provider(OPENAI_WHISPER_PROVIDER_ID)
                .unwrap()
                .default_api_key_env(),
            Some("OPENAI_API_KEY")
        );
        assert_eq!(
            find_online_asr_provider(DEEPGRAM_PROVIDER_ID)
                .unwrap()
                .default_api_key_env(),
            Some("DEEPGRAM_API_KEY")
        );
        assert_eq!(
            find_online_asr_provider(ASSEMBLYAI_PROVIDER_ID)
                .unwrap()
                .default_api_key_env(),
            Some("ASSEMBLYAI_API_KEY")
        );
        assert_eq!(
            find_online_asr_provider(ELEVENLABS_PROVIDER_ID)
                .unwrap()
                .default_api_key_env(),
            Some("ELEVENLABS_API_KEY")
        );
        assert_eq!(
            find_online_asr_provider(VOLCENGINE_DOUBAO_PROVIDER_ID)
                .unwrap()
                .default_api_key_env(),
            Some("SONA_VOLCENGINE_ASR_API_KEY")
        );
    }

    #[test]
    fn clap_accepts_all_manifest_providers_and_rejects_unknown() {
        #[derive(Parser, Debug)]
        struct TestCli {
            #[command(flatten)]
            online: OnlineAsrArgs,
        }

        for provider in online_asr_providers() {
            let cli = TestCli::try_parse_from(["test", "--online-provider", &provider.id]).unwrap();
            assert_eq!(
                cli.online.online_provider.as_deref(),
                Some(provider.id.as_str())
            );
        }

        let err =
            TestCli::try_parse_from(["test", "--online-provider", "unknown-provider"]).unwrap_err();
        assert_eq!(err.kind(), clap::error::ErrorKind::InvalidValue);
    }

    #[test]
    fn rejects_missing_manifest_provider_in_request_builder() {
        let error = online_args("unknown-provider")
            .build_request_with(AsrMode::Batch, "auto".to_string(), false, None, |_| {
                Ok("secret".to_string())
            })
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("Online ASR provider manifest is missing unknown-provider")
        );
    }

    #[test]
    fn resolves_online_args_from_config_defaults() {
        let empty_args = OnlineAsrArgs {
            online_provider: None,
            api_key: None,
            api_key_env: None,
            online_config: None,
            ..Default::default()
        };

        let resolved = empty_args
            .resolve_with_config(
                Some(VOLCENGINE_DOUBAO_PROVIDER_ID.to_string()),
                Some("MY_KEY_VAR".to_string()),
                Some(PathBuf::from("conf.json")),
            )
            .unwrap();

        assert!(resolved.is_online());
        assert_eq!(
            resolved.online_provider.as_deref(),
            Some(VOLCENGINE_DOUBAO_PROVIDER_ID)
        );
        assert_eq!(resolved.api_key_env.as_deref(), Some("MY_KEY_VAR"));
        assert_eq!(resolved.online_config, Some(PathBuf::from("conf.json")));

        // CLI flags should override config values
        let cli_override = OnlineAsrArgs {
            online_provider: Some(GROQ_WHISPER_PROVIDER_ID.to_string()),
            api_key: None,
            api_key_env: Some("CLI_KEY_VAR".to_string()),
            online_config: None,
            ..Default::default()
        };
        let resolved_override = cli_override
            .resolve_with_config(
                Some(VOLCENGINE_DOUBAO_PROVIDER_ID.to_string()),
                Some("MY_KEY_VAR".to_string()),
                Some(PathBuf::from("conf.json")),
            )
            .unwrap();
        assert_eq!(
            resolved_override.online_provider.as_deref(),
            Some(GROQ_WHISPER_PROVIDER_ID)
        );
        assert_eq!(
            resolved_override.api_key_env.as_deref(),
            Some("CLI_KEY_VAR")
        );
        // Overridden provider does not inherit another provider's config
        assert!(resolved_override.online_config.is_none());
    }
    #[test]
    fn resolves_online_args_with_config_provider_and_cli_api_key_override() {
        let cli_args = OnlineAsrArgs {
            online_provider: None,
            api_key: Some("override-secret-key".to_string()),
            api_key_env: None,
            online_config: None,
            ..Default::default()
        };

        let resolved = cli_args
            .resolve_with_config(
                Some(GROQ_WHISPER_PROVIDER_ID.to_string()),
                Some("CONFIG_KEY_VAR".to_string()),
                None,
            )
            .unwrap();

        assert!(resolved.is_online());
        assert_eq!(
            resolved.online_provider.as_deref(),
            Some(GROQ_WHISPER_PROVIDER_ID)
        );
        assert_eq!(resolved.api_key.as_deref(), Some("override-secret-key"));
    }

    #[test]
    fn rejects_cli_api_key_without_provider_in_cli_or_config() {
        let cli_args = OnlineAsrArgs {
            online_provider: None,
            api_key: Some("orphan-key".to_string()),
            api_key_env: None,
            online_config: None,
            ..Default::default()
        };

        let err = cli_args.resolve_with_config(None, None, None).unwrap_err();
        assert!(
            err.to_string()
                .contains("--api-key requires an online ASR provider")
        );
    }

    #[test]
    fn rejects_cli_api_key_env_without_provider_in_cli_or_config() {
        let cli_args = OnlineAsrArgs {
            online_provider: None,
            api_key: None,
            api_key_env: Some("ORPHAN_ENV_VAR".to_string()),
            online_config: None,
            ..Default::default()
        };

        let err = cli_args.resolve_with_config(None, None, None).unwrap_err();
        assert!(
            err.to_string()
                .contains("--api-key-env requires an online ASR provider")
        );
    }

    #[test]
    fn rejects_cli_online_config_without_provider_in_cli_or_config() {
        let cli_args = OnlineAsrArgs {
            online_provider: None,
            api_key: None,
            api_key_env: None,
            online_config: Some(PathBuf::from("orphan.json")),
            ..Default::default()
        };

        let err = cli_args.resolve_with_config(None, None, None).unwrap_err();
        assert!(
            err.to_string()
                .contains("--online-config requires an online ASR provider")
        );
    }

    #[test]
    fn direct_api_key_takes_precedence_over_env_var() {
        let args = OnlineAsrArgs {
            online_provider: Some(GROQ_WHISPER_PROVIDER_ID.to_string()),
            api_key: Some("direct-secret-key".to_string()),
            api_key_env: Some("MY_ENV_KEY".to_string()),
            online_config: None,
            ..Default::default()
        };
        let request = args
            .build_request_with(AsrMode::Batch, "en".to_string(), false, None, |_| {
                panic!("env reader should not be called when direct api-key is supplied");
            })
            .unwrap();
        let AsrEngineConfig::Online { provider, .. } = request.engine_config else {
            panic!("expected online request");
        };
        assert_eq!(provider.config["apiKey"], "direct-secret-key");
    }

    #[test]
    fn direct_api_key_emits_security_warning_and_builds_request() {
        let args = OnlineAsrArgs {
            online_provider: Some(GROQ_WHISPER_PROVIDER_ID.to_string()),
            api_key: Some("direct-key-warning-test".to_string()),
            ..Default::default()
        };
        let mut warnings = Vec::new();
        let request = args
            .build_request_with_warn(
                AsrMode::Batch,
                "en".to_string(),
                false,
                None,
                |_| Ok("unused".to_string()),
                |msg| warnings.push(msg.to_string()),
            )
            .unwrap();
        let AsrEngineConfig::Online { provider, .. } = request.engine_config else {
            panic!("expected online request");
        };
        assert_eq!(provider.config["apiKey"], "direct-key-warning-test");
        assert_eq!(warnings.len(), 1);
        assert!(
            warnings[0]
                .contains("Passing API keys via --api-key exposes them in OS process tables")
        );
    }

    #[test]
    fn empty_direct_api_key_is_rejected_without_leaking() {
        let args = OnlineAsrArgs {
            online_provider: Some(GROQ_WHISPER_PROVIDER_ID.to_string()),
            api_key: Some("   ".to_string()),
            api_key_env: None,
            online_config: None,
            ..Default::default()
        };
        let error = args
            .build_request_with(AsrMode::Batch, "en".to_string(), false, None, |_| {
                Ok("unused".to_string())
            })
            .unwrap_err();
        assert_eq!(error.to_string(), "--api-key must not be empty.");
    }

    #[test]
    fn online_asr_args_debug_redacts_api_key() {
        let args = OnlineAsrArgs {
            online_provider: Some("groq-whisper".to_string()),
            api_key: Some("super-secret-token".to_string()),
            api_key_env: None,
            online_config: None,
            ..Default::default()
        };
        let debug_str = format!("{args:?}");
        assert!(!debug_str.contains("super-secret-token"));
        assert!(debug_str.contains("***REDACTED***"));
    }

    #[test]
    fn online_asr_args_debug_redacts_online_params_values() {
        let args = OnlineAsrArgs {
            online_provider: Some("groq-whisper".to_string()),
            online_params: vec!["custom_header=my-private-value".to_string()],
            ..Default::default()
        };
        let debug_str = format!("{args:?}");
        assert!(!debug_str.contains("my-private-value"));
        assert!(debug_str.contains("custom_header=***REDACTED***"));
    }

    #[test]
    fn online_model_and_online_params_apply_to_config() {
        let args = OnlineAsrArgs {
            online_provider: Some(GROQ_WHISPER_PROVIDER_ID.to_string()),
            online_model: Some("whisper-large-v3".to_string()),
            online_params: vec![
                "temperature=0.2".to_string(),
                "custom_flag=true".to_string(),
            ],
            ..Default::default()
        };
        let request = args
            .build_request_with(AsrMode::Batch, "en".to_string(), false, None, |_| {
                Ok("my-key".to_string())
            })
            .unwrap();
        let AsrEngineConfig::Online { provider, .. } = request.engine_config else {
            panic!("expected online request");
        };
        assert_eq!(provider.config["model"], "whisper-large-v3");
        assert_eq!(provider.config["temperature"], 0.2);
        assert_eq!(provider.config["custom_flag"], true);
    }

    #[test]
    fn rejects_sensitive_keys_in_online_params() {
        let args = OnlineAsrArgs {
            online_provider: Some(GROQ_WHISPER_PROVIDER_ID.to_string()),
            online_params: vec!["api_key=secret-in-param".to_string()],
            ..Default::default()
        };
        let err = args
            .build_request_with(AsrMode::Batch, "en".to_string(), false, None, |_| {
                Ok("my-key".to_string())
            })
            .unwrap_err();
        assert!(err.to_string().contains("Sensitive credential"));

        for compound_key in [
            "auth_token",
            "secret_key",
            "client_secret",
            "user_password",
            "credential_id",
        ] {
            let args = OnlineAsrArgs {
                online_provider: Some(GROQ_WHISPER_PROVIDER_ID.to_string()),
                online_params: vec![format!("{compound_key}=val")],
                ..Default::default()
            };
            let err = args
                .build_request_with(AsrMode::Batch, "en".to_string(), false, None, |_| {
                    Ok("my-key".to_string())
                })
                .unwrap_err();
            assert!(
                err.to_string().contains("Sensitive credential"),
                "expected rejection for {compound_key}"
            );
        }
    }
}
