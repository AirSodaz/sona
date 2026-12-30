use crate::gpu::{GpuAccelerationPlan, GpuFallbackNotice};
use log::{debug, info};
use sherpa_onnx::{
    OfflineRecognizer, OfflineRecognizerConfig, OnlineRecognizer, OnlineRecognizerConfig,
};
use sona_core::models::config::ModelFileConfig;
use sona_core::ports::asr::{AsrPortError, AsrPortErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Debug, Clone)]
pub enum ModelType {
    OnlineTransducer {
        encoder: PathBuf,
        decoder: PathBuf,
        joiner: PathBuf,
        tokens: PathBuf,
        hotwords: Option<String>,
    },
    OnlineParakeetUnified {
        encoder: PathBuf,
        decoder: PathBuf,
        joiner: PathBuf,
        tokens: PathBuf,
    },
    OnlineParaformer {
        encoder: PathBuf,
        decoder: PathBuf,
        tokens: PathBuf,
    },
    OfflineSenseVoice {
        model: PathBuf,
        tokens: PathBuf,
        language: String,
        use_itn: bool,
    },
    OfflineWhisper {
        encoder: PathBuf,
        decoder: PathBuf,
        tokens: PathBuf,
        language: String,
    },
    OfflineFunASRNano {
        encoder_adaptor: PathBuf,
        llm: PathBuf,
        embedding: PathBuf,
        tokenizer: PathBuf,
        tokens: Option<PathBuf>,
        language: String,
        hotwords: Option<String>,
        itn: bool,
    },
    OfflineFireRedAsr {
        encoder: PathBuf,
        decoder: PathBuf,
        tokens: PathBuf,
    },
    OfflineFireRedAsrCtc {
        model: PathBuf,
        tokens: PathBuf,
    },
    OfflineDolphin {
        model: PathBuf,
        tokens: PathBuf,
    },
    OfflineQwen3Asr {
        conv_frontend: PathBuf,
        encoder: PathBuf,
        decoder: PathBuf,
        tokenizer: PathBuf,
        hotwords: Option<String>,
    },
    OfflineParakeetTdt {
        encoder: PathBuf,
        decoder: PathBuf,
        joiner: PathBuf,
        tokens: PathBuf,
    },
    OfflineMoonshine {
        preprocessor: Option<PathBuf>,
        encoder: PathBuf,
        uncached_decoder: Option<PathBuf>,
        cached_decoder: Option<PathBuf>,
        merged_decoder: Option<PathBuf>,
        tokens: PathBuf,
    },
    OfflineOmnilingual {
        model: PathBuf,
        tokens: PathBuf,
    },
    OfflineCanary {
        encoder: PathBuf,
        decoder: PathBuf,
        tokens: PathBuf,
        src_lang: String,
        tgt_lang: String,
        use_pnc: bool,
    },
}

impl ModelType {
    pub fn model_type_name(&self) -> &'static str {
        match self {
            ModelType::OnlineTransducer { .. } => "zipformer",
            ModelType::OnlineParakeetUnified { .. } => "parakeet-unified",
            ModelType::OnlineParaformer { .. } => "paraformer",
            ModelType::OfflineSenseVoice { .. } => "sensevoice",
            ModelType::OfflineWhisper { .. } => "whisper",
            ModelType::OfflineFunASRNano { .. } => "funasr-nano",
            ModelType::OfflineFireRedAsr { .. } => "fire-red-asr",
            ModelType::OfflineFireRedAsrCtc { .. } => "fire-red-asr-ctc",
            ModelType::OfflineDolphin { .. } => "dolphin",
            ModelType::OfflineQwen3Asr { .. } => "qwen3-asr",
            ModelType::OfflineParakeetTdt { .. } => "parakeet-tdt",
            ModelType::OfflineMoonshine { .. } => "moonshine",
            ModelType::OfflineOmnilingual { .. } => "omnilingual",
            ModelType::OfflineCanary { .. } => "canary",
        }
    }

    pub fn is_offline(&self) -> bool {
        matches!(
            self,
            ModelType::OfflineSenseVoice { .. }
                | ModelType::OfflineWhisper { .. }
                | ModelType::OfflineFunASRNano { .. }
                | ModelType::OfflineFireRedAsr { .. }
                | ModelType::OfflineFireRedAsrCtc { .. }
                | ModelType::OfflineDolphin { .. }
                | ModelType::OfflineQwen3Asr { .. }
                | ModelType::OfflineParakeetTdt { .. }
                | ModelType::OfflineMoonshine { .. }
                | ModelType::OfflineOmnilingual { .. }
                | ModelType::OfflineCanary { .. }
        )
    }
}

fn is_offline_model_type(model_type: &str) -> bool {
    matches!(
        model_type,
        "sensevoice"
            | "whisper"
            | "funasr-nano"
            | "fire-red-asr"
            | "fire-red-asr-ctc"
            | "dolphin"
            | "qwen3-asr"
            | "parakeet-tdt"
            | "moonshine"
            | "omnilingual"
            | "canary"
    )
}

/// Resolves one installed model directory plus its file manifest into the
/// concrete Sherpa recognizer variant needed by the runtime.
pub fn build_model_config(
    model_path: &Path,
    model_type: &str,
    file_config: &Option<ModelFileConfig>,
    enable_itn: bool,
    language: &str,
    hotwords: Option<String>,
) -> Result<ModelType, AsrPortError> {
    let fc = file_config.as_ref().ok_or_else(|| {
        AsrPortError::new(
            AsrPortErrorKind::Model,
            "File configuration is missing for this model.",
        )
    })?;

    let get_path = |filename: &Option<String>| -> Result<PathBuf, AsrPortError> {
        let name = filename.as_ref().ok_or_else(|| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                "Required file name not specified in config",
            )
        })?;
        Ok(model_path.join(name))
    };

    match model_type {
        "zipformer" | "x-asr" => {
            let encoder = get_path(&fc.encoder)?;
            let decoder = get_path(&fc.decoder)?;
            let joiner = get_path(&fc.joiner)?;
            let tokens = get_path(&fc.tokens)?;
            Ok(ModelType::OnlineTransducer {
                encoder,
                decoder,
                joiner,
                tokens,
                hotwords,
            })
        }
        "parakeet-unified" => {
            if hotwords.is_some_and(|hw| !hw.trim().is_empty()) {
                debug!(
                    "Ignoring hotwords for parakeet-unified model (sherpa-onnx only supports greedy_search)"
                );
            }
            let encoder = get_path(&fc.encoder)?;
            let decoder = get_path(&fc.decoder)?;
            let joiner = get_path(&fc.joiner)?;
            let tokens = get_path(&fc.tokens)?;
            Ok(ModelType::OnlineParakeetUnified {
                encoder,
                decoder,
                joiner,
                tokens,
            })
        }
        "paraformer" => {
            let encoder = get_path(&fc.encoder)?;
            let decoder = get_path(&fc.decoder)?;
            let tokens = get_path(&fc.tokens)?;
            Ok(ModelType::OnlineParaformer {
                encoder,
                decoder,
                tokens,
            })
        }
        "sensevoice" => {
            let model = get_path(&fc.model)?;
            let tokens = get_path(&fc.tokens)?;
            let language = if language.is_empty() || language == "multilingual" {
                "auto"
            } else {
                language
            }
            .to_string();
            Ok(ModelType::OfflineSenseVoice {
                model,
                tokens,
                language,
                use_itn: enable_itn,
            })
        }
        "whisper" => {
            let encoder = get_path(&fc.encoder)?;
            let decoder = get_path(&fc.decoder)?;
            let tokens = get_path(&fc.tokens)?;
            let language = if language == "auto" || language == "multilingual" {
                ""
            } else {
                language
            }
            .to_string();
            Ok(ModelType::OfflineWhisper {
                encoder,
                decoder,
                tokens,
                language,
            })
        }
        "funasr-nano" => {
            let encoder_adaptor = get_path(&fc.encoder_adaptor)?;
            let llm = get_path(&fc.llm)?;
            let embedding = get_path(&fc.embedding)?;
            let tokenizer = get_path(&fc.tokenizer)?;
            let tokens = fc
                .tokens
                .as_ref()
                .map(|_| get_path(&fc.tokens))
                .transpose()?;
            let language = if language == "auto" || language == "multilingual" {
                ""
            } else {
                language
            }
            .to_string();
            Ok(ModelType::OfflineFunASRNano {
                encoder_adaptor,
                llm,
                embedding,
                tokenizer,
                tokens,
                language,
                hotwords,
                itn: enable_itn,
            })
        }
        "fire-red-asr" => {
            let encoder = get_path(&fc.encoder)?;
            let decoder = get_path(&fc.decoder)?;
            let tokens = get_path(&fc.tokens)?;
            Ok(ModelType::OfflineFireRedAsr {
                encoder,
                decoder,
                tokens,
            })
        }
        "fire-red-asr-ctc" => {
            let model = get_path(&fc.model)?;
            let tokens = get_path(&fc.tokens)?;
            Ok(ModelType::OfflineFireRedAsrCtc { model, tokens })
        }
        "dolphin" => {
            let model = get_path(&fc.model)?;
            let tokens = get_path(&fc.tokens)?;
            Ok(ModelType::OfflineDolphin { model, tokens })
        }
        "qwen3-asr" => {
            let conv_frontend = get_path(&fc.conv_frontend)?;
            let encoder = get_path(&fc.encoder)?;
            let decoder = get_path(&fc.decoder)?;
            let tokenizer = get_path(&fc.tokenizer)?;
            Ok(ModelType::OfflineQwen3Asr {
                conv_frontend,
                encoder,
                decoder,
                tokenizer,
                hotwords,
            })
        }
        "parakeet-tdt" => {
            let encoder = get_path(&fc.encoder)?;
            let decoder = get_path(&fc.decoder)?;
            let joiner = get_path(&fc.joiner)?;
            let tokens = get_path(&fc.tokens)?;
            Ok(ModelType::OfflineParakeetTdt {
                encoder,
                decoder,
                joiner,
                tokens,
            })
        }
        "moonshine" => {
            let encoder = get_path(&fc.encoder)?;
            let tokens = get_path(&fc.tokens)?;
            let preprocessor = fc.preprocessor.as_ref().map(|p| model_path.join(p));
            let uncached_decoder = fc.uncached_decoder.as_ref().map(|p| model_path.join(p));
            let cached_decoder = fc.cached_decoder.as_ref().map(|p| model_path.join(p));
            let merged_decoder = fc
                .merged_decoder
                .as_ref()
                .or(fc.decoder.as_ref())
                .map(|p| model_path.join(p));

            if merged_decoder.is_none() && (uncached_decoder.is_none() || cached_decoder.is_none())
            {
                return Err(AsrPortError::new(
                    AsrPortErrorKind::Model,
                    "Moonshine model requires either 'mergedDecoder' / 'decoder', or both 'uncachedDecoder' and 'cachedDecoder'.",
                ));
            }

            Ok(ModelType::OfflineMoonshine {
                preprocessor,
                encoder,
                uncached_decoder,
                cached_decoder,
                merged_decoder,
                tokens,
            })
        }
        "omnilingual" => {
            let model = get_path(&fc.model)?;
            let tokens = get_path(&fc.tokens)?;
            Ok(ModelType::OfflineOmnilingual { model, tokens })
        }
        "canary" => {
            let encoder = get_path(&fc.encoder)?;
            let decoder = get_path(&fc.decoder)?;
            let tokens = get_path(&fc.tokens)?;
            let normalized_lang = language
                .split(['-', '_'])
                .next()
                .unwrap_or(language)
                .trim()
                .to_ascii_lowercase();
            let (src_lang, tgt_lang) = if normalized_lang == "auto"
                || normalized_lang == "multilingual"
                || normalized_lang.is_empty()
            {
                (String::new(), String::new())
            } else {
                (normalized_lang.clone(), normalized_lang)
            };
            Ok(ModelType::OfflineCanary {
                encoder,
                decoder,
                tokens,
                src_lang,
                tgt_lang,
                use_pnc: true,
            })
        }
        _ => Err(AsrPortError::new(
            AsrPortErrorKind::Unsupported,
            format!("Unsupported model type: {model_type}"),
        )),
    }
}

pub fn build_offline_model_config(
    model_path: &Path,
    model_type: &str,
    file_config: &Option<ModelFileConfig>,
    enable_itn: bool,
    language: &str,
    hotwords: Option<String>,
) -> Result<ModelType, AsrPortError> {
    if !is_offline_model_type(model_type) {
        return Err(AsrPortError::new(
            AsrPortErrorKind::Unsupported,
            format!("Unsupported offline model type: {model_type}"),
        ));
    }

    build_model_config(
        model_path,
        model_type,
        file_config,
        enable_itn,
        language,
        hotwords,
    )
}

pub struct SafeOnlineRecognizer(OnlineRecognizer);
unsafe impl Send for SafeOnlineRecognizer {}
unsafe impl Sync for SafeOnlineRecognizer {}

pub struct SafeOfflineRecognizer(pub(crate) OfflineRecognizer, pub(crate) String);
unsafe impl Send for SafeOfflineRecognizer {}
unsafe impl Sync for SafeOfflineRecognizer {}

impl SafeOfflineRecognizer {
    pub fn model_type(&self) -> &str {
        &self.1
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct OfflineDecodeResult {
    pub text: String,
    pub tokens: Vec<String>,
    pub timestamps: Option<Vec<f32>>,
    pub durations: Option<Vec<f32>>,
}

impl OfflineDecodeResult {
    pub fn is_empty_text(&self) -> bool {
        self.text.trim().is_empty()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct OnlineDecodeResult {
    pub text: String,
    pub tokens: Vec<String>,
    pub timestamps: Option<Vec<f32>>,
}

enum RecognizerInner {
    Online(SafeOnlineRecognizer),
    Offline(SafeOfflineRecognizer),
    SharedOffline(SharedOfflineRecognizer),
    #[cfg(test)]
    TestDummy,
}

struct SharedOfflineRecognizer {
    // Field order matters: release shared live ref count before dropping the underlying
    // `recognizer` Arc. `last_used_at` is shared directly with `RecognizerPool` / sessions
    // so evicting this wrapper at TTL does not reset `OFFLINE_RECOGNIZER_CACHE`'s idle timer.
    _lease: SharedOfflineRecognizerLease,
    last_used_at: Arc<std::sync::Mutex<std::time::Instant>>,
    recognizer: Arc<SafeOfflineRecognizer>,
}

struct SharedOfflineRecognizerLease {
    shared_refs: Arc<AtomicUsize>,
    model_entry_id: String,
}

impl Drop for SharedOfflineRecognizerLease {
    fn drop(&mut self) {
        if self.shared_refs.fetch_sub(1, Ordering::AcqRel) == 1 {
            sona_core::runtime::model_memory::ModelMemoryRegistry::global().set_model_family(
                &self.model_entry_id,
                sona_core::runtime::model_memory::ModelFamily::AsrBatch,
            );
        }
    }
}

pub struct Recognizer {
    inner: RecognizerInner,
}

pub struct RecognizerCreateResult {
    pub recognizer: Recognizer,
    pub provider: Option<String>,
    pub fallback_notice: Option<GpuFallbackNotice>,
}

fn get_base_online_config(
    num_threads: i32,
    tokens: &Path,
    provider: Option<String>,
) -> OnlineRecognizerConfig {
    let mut config = OnlineRecognizerConfig {
        rule1_min_trailing_silence: 1.2,
        rule2_min_trailing_silence: 1.2,
        rule3_min_utterance_length: 300.0,
        ..Default::default()
    };
    config.model_config.tokens = Some(tokens.to_string_lossy().to_string());
    config.model_config.num_threads = num_threads;
    config.model_config.provider = Some(provider.unwrap_or_else(|| "cpu".to_string()));
    config.model_config.model_type = Some("paraformer".to_string());
    config.feat_config.sample_rate = 16000;
    config.feat_config.feature_dim = 80;
    config.enable_endpoint = true;
    config
}

fn get_base_offline_config(
    num_threads: i32,
    tokens: Option<&Path>,
    provider: Option<String>,
) -> OfflineRecognizerConfig {
    let mut config = OfflineRecognizerConfig::default();
    config.model_config.tokens = tokens.map(|path| path.to_string_lossy().to_string());
    config.model_config.num_threads = num_threads;
    config.model_config.provider = Some(provider.unwrap_or_else(|| "cpu".to_string()));
    config.feat_config.sample_rate = 16000;
    config.feat_config.feature_dim = 80;
    config
}

impl Recognizer {
    pub(crate) fn from_shared_offline(
        recognizer: Arc<SafeOfflineRecognizer>,
        shared_recognizer_refs: Arc<AtomicUsize>,
        model_entry_id: String,
        last_used_at: Arc<std::sync::Mutex<std::time::Instant>>,
    ) -> Self {
        shared_recognizer_refs.fetch_add(1, Ordering::AcqRel);
        sona_core::runtime::model_memory::ModelMemoryRegistry::global().set_model_family(
            &model_entry_id,
            sona_core::runtime::model_memory::ModelFamily::AsrStreaming,
        );
        Self {
            inner: RecognizerInner::SharedOffline(SharedOfflineRecognizer {
                _lease: SharedOfflineRecognizerLease {
                    shared_refs: shared_recognizer_refs,
                    model_entry_id,
                },
                last_used_at,
                recognizer,
            }),
        }
    }

    pub(crate) fn shared_offline_weak(&self) -> Option<std::sync::Weak<SafeOfflineRecognizer>> {
        match &self.inner {
            RecognizerInner::SharedOffline(shared) => Some(Arc::downgrade(&shared.recognizer)),
            _ => None,
        }
    }

    pub(crate) fn shared_offline_last_used_at(
        &self,
    ) -> Option<Arc<std::sync::Mutex<std::time::Instant>>> {
        match &self.inner {
            RecognizerInner::SharedOffline(shared) => Some(Arc::clone(&shared.last_used_at)),
            _ => None,
        }
    }

    #[cfg(test)]
    pub fn test_dummy() -> Self {
        Self {
            inner: RecognizerInner::TestDummy,
        }
    }

    pub fn kind_label(&self) -> &'static str {
        match &self.inner {
            RecognizerInner::Online(_) => "online",
            RecognizerInner::Offline(_) => "offline",
            RecognizerInner::SharedOffline(_) => "offline",
            #[cfg(test)]
            RecognizerInner::TestDummy => "test-dummy",
        }
    }

    pub fn is_offline(&self) -> bool {
        match &self.inner {
            RecognizerInner::Offline(_) | RecognizerInner::SharedOffline(_) => true,
            RecognizerInner::Online(_) => false,
            #[cfg(test)]
            RecognizerInner::TestDummy => true,
        }
    }

    pub fn offline(&self) -> Option<&SafeOfflineRecognizer> {
        match &self.inner {
            RecognizerInner::Offline(recognizer) => Some(recognizer),
            RecognizerInner::SharedOffline(recognizer) => Some(recognizer.recognizer.as_ref()),
            RecognizerInner::Online(_) => None,
            #[cfg(test)]
            RecognizerInner::TestDummy => None,
        }
    }

    pub fn online(&self) -> Option<&SafeOnlineRecognizer> {
        match &self.inner {
            RecognizerInner::Online(recognizer) => Some(recognizer),
            RecognizerInner::Offline(_) | RecognizerInner::SharedOffline(_) => None,
            #[cfg(test)]
            RecognizerInner::TestDummy => None,
        }
    }

    pub fn new(
        model_type: ModelType,
        num_threads: i32,
        provider: Option<String>,
    ) -> Result<Self, AsrPortError> {
        crate::ensure_windows_runtime_dlls();
        info!(
            "[Recognizer::new] start model_type={:?} num_threads={num_threads}",
            model_type
        );
        let model_type_name = model_type.model_type_name().to_string();
        let make_safe_offline = |r| SafeOfflineRecognizer(r, model_type_name.clone());
        let rec = match model_type {
            ModelType::OnlineTransducer {
                encoder,
                decoder,
                joiner,
                tokens,
                hotwords,
            } => {
                info!("[Recognizer::new] branch=OnlineTransducer");
                let mut config = get_base_online_config(num_threads, &tokens, provider.clone());
                config.model_config.model_type = None;
                config.model_config.transducer.encoder =
                    Some(encoder.to_string_lossy().to_string());
                config.model_config.transducer.decoder =
                    Some(decoder.to_string_lossy().to_string());
                config.model_config.transducer.joiner = Some(joiner.to_string_lossy().to_string());

                if hotwords.is_some() {
                    config.decoding_method = Some("modified_beam_search".to_string());
                }

                debug!("Calling OnlineRecognizer::create from sherpa_onnx (OnlineTransducer)");
                let recognizer = OnlineRecognizer::create(&config).ok_or_else(|| {
                    AsrPortError::new(AsrPortErrorKind::Model, "Failed to create OnlineRecognizer")
                })?;
                debug!("Successfully created OnlineRecognizer (OnlineTransducer)");
                RecognizerInner::Online(SafeOnlineRecognizer(recognizer))
            }
            ModelType::OnlineParakeetUnified {
                encoder,
                decoder,
                joiner,
                tokens,
            } => {
                info!("[Recognizer::new] branch=OnlineParakeetUnified");
                let mut config = get_base_online_config(num_threads, &tokens, provider.clone());
                config.model_config.model_type = None;
                config.model_config.transducer.encoder =
                    Some(encoder.to_string_lossy().to_string());
                config.model_config.transducer.decoder =
                    Some(decoder.to_string_lossy().to_string());
                config.model_config.transducer.joiner = Some(joiner.to_string_lossy().to_string());
                // sherpa-onnx's OnlineRecognizerTransducerNeMoParakeetUnifiedImpl only supports
                // greedy_search; never switch to modified_beam_search even when hotwords are set.
                config.decoding_method = Some("greedy_search".to_string());

                debug!("Calling OnlineRecognizer::create from sherpa_onnx (OnlineParakeetUnified)");
                let recognizer = OnlineRecognizer::create(&config).ok_or_else(|| {
                    AsrPortError::new(AsrPortErrorKind::Model, "Failed to create OnlineRecognizer")
                })?;
                debug!("Successfully created OnlineRecognizer (OnlineParakeetUnified)");
                RecognizerInner::Online(SafeOnlineRecognizer(recognizer))
            }
            ModelType::OnlineParaformer {
                encoder,
                decoder,
                tokens,
            } => {
                info!("[Recognizer::new] branch=OnlineParaformer");
                let mut config = get_base_online_config(num_threads, &tokens, provider.clone());
                config.model_config.paraformer.encoder =
                    Some(encoder.to_string_lossy().to_string());
                config.model_config.paraformer.decoder =
                    Some(decoder.to_string_lossy().to_string());

                debug!("Calling OnlineRecognizer::create from sherpa_onnx (OnlineParaformer)");
                let recognizer = OnlineRecognizer::create(&config).ok_or_else(|| {
                    AsrPortError::new(AsrPortErrorKind::Model, "Failed to create OnlineRecognizer")
                })?;
                debug!("Successfully created OnlineRecognizer (OnlineParaformer)");
                RecognizerInner::Online(SafeOnlineRecognizer(recognizer))
            }
            ModelType::OfflineSenseVoice {
                model,
                tokens,
                language,
                use_itn,
            } => {
                info!("[Recognizer::new] branch=OfflineSenseVoice");
                let mut config =
                    get_base_offline_config(num_threads, Some(&tokens), provider.clone());
                config.model_config.sense_voice.model = Some(model.to_string_lossy().to_string());
                config.model_config.sense_voice.language = Some(language);
                config.model_config.sense_voice.use_itn = use_itn;

                debug!("Calling OfflineRecognizer::create from sherpa_onnx (OfflineSenseVoice)");
                let recognizer = OfflineRecognizer::create(&config).ok_or_else(|| {
                    AsrPortError::new(
                        AsrPortErrorKind::Model,
                        "Failed to create OfflineRecognizer",
                    )
                })?;
                debug!("Successfully created OfflineRecognizer (OfflineSenseVoice)");
                RecognizerInner::Offline(make_safe_offline(recognizer))
            }
            ModelType::OfflineWhisper {
                encoder,
                decoder,
                tokens,
                language,
            } => {
                info!("[Recognizer::new] branch=OfflineWhisper");
                let mut config =
                    get_base_offline_config(num_threads, Some(&tokens), provider.clone());
                config.model_config.whisper.encoder = Some(encoder.to_string_lossy().to_string());
                config.model_config.whisper.decoder = Some(decoder.to_string_lossy().to_string());
                config.model_config.whisper.language = Some(language);

                debug!("Calling OfflineRecognizer::create from sherpa_onnx (OfflineWhisper)");
                let recognizer = OfflineRecognizer::create(&config).ok_or_else(|| {
                    AsrPortError::new(
                        AsrPortErrorKind::Model,
                        "Failed to create OfflineRecognizer",
                    )
                })?;
                debug!("Successfully created OfflineRecognizer (OfflineWhisper)");
                RecognizerInner::Offline(make_safe_offline(recognizer))
            }
            ModelType::OfflineFunASRNano {
                encoder_adaptor,
                llm,
                embedding,
                tokenizer,
                tokens,
                language,
                hotwords,
                itn,
            } => {
                info!("[Recognizer::new] branch=OfflineFunASRNano");
                let mut config =
                    get_base_offline_config(num_threads, tokens.as_deref(), provider.clone());
                config.model_config.funasr_nano.encoder_adaptor =
                    Some(encoder_adaptor.to_string_lossy().to_string());
                config.model_config.funasr_nano.llm = Some(llm.to_string_lossy().to_string());
                config.model_config.funasr_nano.embedding =
                    Some(embedding.to_string_lossy().to_string());
                config.model_config.funasr_nano.tokenizer =
                    Some(tokenizer.to_string_lossy().to_string());
                config.model_config.funasr_nano.language = Some(language);
                config.model_config.funasr_nano.itn = itn as i32;
                config.model_config.funasr_nano.hotwords = hotwords;
                config.model_config.funasr_nano.temperature = 1e-6;
                config.model_config.funasr_nano.top_p = 0.8;
                config.model_config.funasr_nano.max_new_tokens = 512;
                debug!("Calling OfflineRecognizer::create from sherpa_onnx (OfflineFunASRNano)");
                let recognizer = OfflineRecognizer::create(&config).ok_or_else(|| {
                    AsrPortError::new(
                        AsrPortErrorKind::Model,
                        "Failed to create OfflineRecognizer",
                    )
                })?;
                debug!("Successfully created OfflineRecognizer (OfflineFunASRNano)");
                RecognizerInner::Offline(make_safe_offline(recognizer))
            }
            ModelType::OfflineFireRedAsr {
                encoder,
                decoder,
                tokens,
            } => {
                info!("[Recognizer::new] branch=OfflineFireRedAsr");
                let mut config =
                    get_base_offline_config(num_threads, Some(&tokens), provider.clone());
                config.model_config.fire_red_asr.encoder =
                    Some(encoder.to_string_lossy().to_string());
                config.model_config.fire_red_asr.decoder =
                    Some(decoder.to_string_lossy().to_string());

                debug!("Calling OfflineRecognizer::create from sherpa_onnx (OfflineFireRedAsr)");
                let recognizer = OfflineRecognizer::create(&config).ok_or_else(|| {
                    AsrPortError::new(
                        AsrPortErrorKind::Model,
                        "Failed to create OfflineRecognizer",
                    )
                })?;
                debug!("Successfully created OfflineRecognizer (OfflineFireRedAsr)");
                RecognizerInner::Offline(make_safe_offline(recognizer))
            }
            ModelType::OfflineFireRedAsrCtc { model, tokens } => {
                info!("[Recognizer::new] branch=OfflineFireRedAsrCtc");
                let mut config =
                    get_base_offline_config(num_threads, Some(&tokens), provider.clone());
                config.model_config.fire_red_asr_ctc.model =
                    Some(model.to_string_lossy().to_string());

                debug!("Calling OfflineRecognizer::create from sherpa_onnx (OfflineFireRedAsrCtc)");
                let recognizer = OfflineRecognizer::create(&config).ok_or_else(|| {
                    AsrPortError::new(
                        AsrPortErrorKind::Model,
                        "Failed to create OfflineRecognizer",
                    )
                })?;
                debug!("Successfully created OfflineRecognizer (OfflineFireRedAsrCtc)");
                RecognizerInner::Offline(make_safe_offline(recognizer))
            }
            ModelType::OfflineDolphin { model, tokens } => {
                info!("[Recognizer::new] branch=OfflineDolphin");
                let mut config =
                    get_base_offline_config(num_threads, Some(&tokens), provider.clone());
                config.model_config.dolphin.model = Some(model.to_string_lossy().to_string());
                let recognizer = OfflineRecognizer::create(&config).ok_or_else(|| {
                    AsrPortError::new(
                        AsrPortErrorKind::Model,
                        "Failed to create OfflineRecognizer",
                    )
                })?;
                debug!("Successfully created OfflineRecognizer (OfflineDolphin)");
                RecognizerInner::Offline(make_safe_offline(recognizer))
            }
            ModelType::OfflineQwen3Asr {
                conv_frontend,
                encoder,
                decoder,
                tokenizer,
                hotwords,
            } => {
                info!("[Recognizer::new] branch=OfflineQwen3Asr");
                let mut config = get_base_offline_config(num_threads, None, provider.clone());
                config.model_config.qwen3_asr.conv_frontend =
                    Some(conv_frontend.to_string_lossy().to_string());
                config.model_config.qwen3_asr.encoder = Some(encoder.to_string_lossy().to_string());
                config.model_config.qwen3_asr.decoder = Some(decoder.to_string_lossy().to_string());
                config.model_config.qwen3_asr.tokenizer =
                    Some(tokenizer.to_string_lossy().to_string());
                config.model_config.qwen3_asr.hotwords = hotwords;

                debug!("Calling OfflineRecognizer::create from sherpa_onnx (OfflineQwen3Asr)");
                let recognizer = OfflineRecognizer::create(&config).ok_or_else(|| {
                    AsrPortError::new(
                        AsrPortErrorKind::Model,
                        "Failed to create OfflineRecognizer",
                    )
                })?;
                debug!("Successfully created OfflineRecognizer (OfflineQwen3Asr)");
                RecognizerInner::Offline(make_safe_offline(recognizer))
            }
            ModelType::OfflineParakeetTdt {
                encoder,
                decoder,
                joiner,
                tokens,
            } => {
                info!("[Recognizer::new] branch=OfflineParakeetTdt");
                let mut config =
                    get_base_offline_config(num_threads, Some(&tokens), provider.clone());
                config.model_config.model_type = Some("nemo_transducer".to_string());
                config.model_config.transducer.encoder =
                    Some(encoder.to_string_lossy().to_string());
                config.model_config.transducer.decoder =
                    Some(decoder.to_string_lossy().to_string());
                config.model_config.transducer.joiner = Some(joiner.to_string_lossy().to_string());

                debug!("Calling OfflineRecognizer::create from sherpa_onnx (OfflineParakeetTdt)");
                let recognizer = OfflineRecognizer::create(&config).ok_or_else(|| {
                    AsrPortError::new(
                        AsrPortErrorKind::Model,
                        "Failed to create OfflineRecognizer",
                    )
                })?;
                debug!("Successfully created OfflineRecognizer (OfflineParakeetTdt)");
                RecognizerInner::Offline(make_safe_offline(recognizer))
            }
            ModelType::OfflineMoonshine {
                preprocessor,
                encoder,
                uncached_decoder,
                cached_decoder,
                merged_decoder,
                tokens,
            } => {
                info!("[Recognizer::new] branch=OfflineMoonshine");
                let mut config =
                    get_base_offline_config(num_threads, Some(&tokens), provider.clone());
                config.model_config.moonshine.preprocessor =
                    preprocessor.map(|p| p.to_string_lossy().to_string());
                config.model_config.moonshine.encoder = Some(encoder.to_string_lossy().to_string());
                config.model_config.moonshine.uncached_decoder =
                    uncached_decoder.map(|p| p.to_string_lossy().to_string());
                config.model_config.moonshine.cached_decoder =
                    cached_decoder.map(|p| p.to_string_lossy().to_string());
                config.model_config.moonshine.merged_decoder =
                    merged_decoder.map(|p| p.to_string_lossy().to_string());

                debug!("Calling OfflineRecognizer::create from sherpa_onnx (OfflineMoonshine)");
                let recognizer = OfflineRecognizer::create(&config).ok_or_else(|| {
                    AsrPortError::new(
                        AsrPortErrorKind::Model,
                        "Failed to create OfflineRecognizer",
                    )
                })?;
                debug!("Successfully created OfflineRecognizer (OfflineMoonshine)");
                RecognizerInner::Offline(make_safe_offline(recognizer))
            }
            ModelType::OfflineOmnilingual { model, tokens } => {
                info!("[Recognizer::new] branch=OfflineOmnilingual");
                let mut config =
                    get_base_offline_config(num_threads, Some(&tokens), provider.clone());
                config.model_config.omnilingual.model = Some(model.to_string_lossy().to_string());

                debug!("Calling OfflineRecognizer::create from sherpa_onnx (OfflineOmnilingual)");
                let recognizer = OfflineRecognizer::create(&config).ok_or_else(|| {
                    AsrPortError::new(
                        AsrPortErrorKind::Model,
                        "Failed to create OfflineRecognizer",
                    )
                })?;
                debug!("Successfully created OfflineRecognizer (OfflineOmnilingual)");
                RecognizerInner::Offline(make_safe_offline(recognizer))
            }
            ModelType::OfflineCanary {
                encoder,
                decoder,
                tokens,
                src_lang,
                tgt_lang,
                use_pnc,
            } => {
                info!("[Recognizer::new] branch=OfflineCanary");
                let mut config =
                    get_base_offline_config(num_threads, Some(&tokens), provider.clone());
                config.model_config.canary.encoder = Some(encoder.to_string_lossy().to_string());
                config.model_config.canary.decoder = Some(decoder.to_string_lossy().to_string());
                if !src_lang.is_empty() {
                    config.model_config.canary.src_lang = Some(src_lang);
                }
                if !tgt_lang.is_empty() {
                    config.model_config.canary.tgt_lang = Some(tgt_lang);
                }
                config.model_config.canary.use_pnc = use_pnc;

                debug!("Calling OfflineRecognizer::create from sherpa_onnx (OfflineCanary)");
                let recognizer = OfflineRecognizer::create(&config).ok_or_else(|| {
                    AsrPortError::new(
                        AsrPortErrorKind::Model,
                        "Failed to create OfflineRecognizer",
                    )
                })?;
                debug!("Successfully created OfflineRecognizer (OfflineCanary)");
                RecognizerInner::Offline(make_safe_offline(recognizer))
            }
        };
        Ok(Self { inner: rec })
    }
}

pub fn create_recognizer_with_gpu_plan(
    model_type: ModelType,
    num_threads: i32,
    plan: GpuAccelerationPlan,
) -> Result<RecognizerCreateResult, AsrPortError> {
    let (recognizer, provider, fallback_notice) = create_value_with_gpu_plan(plan, |provider| {
        Recognizer::new(
            model_type.clone(),
            num_threads,
            provider.map(str::to_string),
        )
    })?;

    Ok(RecognizerCreateResult {
        recognizer,
        provider,
        fallback_notice,
    })
}

pub fn create_offline_recognizer(
    model_type: ModelType,
    num_threads: i32,
    provider: Option<&str>,
) -> Result<SafeOfflineRecognizer, AsrPortError> {
    if !model_type.is_offline() {
        return Err(AsrPortError::new(
            AsrPortErrorKind::Unsupported,
            format!(
                "Unsupported offline model type: {}",
                model_type.model_type_name()
            ),
        ));
    }

    match Recognizer::new(
        model_type,
        num_threads,
        provider.map(std::string::ToString::to_string),
    )?
    .inner
    {
        RecognizerInner::Offline(recognizer) => Ok(recognizer),
        RecognizerInner::SharedOffline(recognizer) => Arc::try_unwrap(recognizer.recognizer)
            .map_err(|_| {
                AsrPortError::new(
                    AsrPortErrorKind::Model,
                    "Shared recognizer cannot be returned as an owned recognizer.",
                )
            }),
        RecognizerInner::Online(_) => Err(AsrPortError::new(
            AsrPortErrorKind::Unsupported,
            "Unsupported offline model type",
        )),
        #[cfg(test)]
        RecognizerInner::TestDummy => Err(AsrPortError::new(
            AsrPortErrorKind::Unsupported,
            "Unsupported offline model type",
        )),
    }
}

/// Maximum audio chunk duration (in samples at 16kHz) for FunASR Nano.
/// FunASR Nano's ONNX models have a hard-coded KV cache capacity of 512 tokens.
/// Prompts use ~29 tokens, and audio generates ~16.6 tokens per second.
/// A chunk of 15 seconds corresponds to ~250 audio tokens, leaving ~233 tokens
/// for generated text without any KV cache overflow.
pub const FUNASR_NANO_MAX_CHUNK_SAMPLES: usize = 15 * 16_000;

pub fn decode_offline_samples(
    recognizer: &SafeOfflineRecognizer,
    samples: &[f32],
) -> Option<OfflineDecodeResult> {
    if recognizer.model_type() == "funasr-nano" && samples.len() > FUNASR_NANO_MAX_CHUNK_SAMPLES {
        return decode_offline_samples_chunked(recognizer, samples, FUNASR_NANO_MAX_CHUNK_SAMPLES);
    }

    let stream = recognizer.0.create_stream();
    stream.accept_waveform(16000, samples);
    recognizer.0.decode(&stream);

    stream.get_result().map(|result| OfflineDecodeResult {
        text: result.text,
        tokens: result.tokens,
        timestamps: result.timestamps,
        durations: result.durations.filter(|d| !d.is_empty()),
    })
}

fn decode_offline_samples_chunked(
    recognizer: &SafeOfflineRecognizer,
    samples: &[f32],
    max_chunk_size: usize,
) -> Option<OfflineDecodeResult> {
    let num_splits = samples.len().div_ceil(max_chunk_size);
    let split_size = samples.len().div_ceil(num_splits);

    let mut combined_text = String::new();
    let mut combined_tokens = Vec::new();
    let mut combined_timestamps = Vec::new();
    let mut combined_durations = Vec::new();
    let mut has_timestamps = false;
    let mut has_durations = false;
    let mut any_success = false;

    for (i, chunk) in samples.chunks(split_size).enumerate() {
        let chunk_offset_sec = (i * split_size) as f32 / 16000.0;
        let stream = recognizer.0.create_stream();
        stream.accept_waveform(16000, chunk);
        recognizer.0.decode(&stream);

        if let Some(result) = stream.get_result() {
            any_success = true;
            combined_text.push_str(&result.text);
            combined_tokens.extend(result.tokens);
            if let Some(ts) = result.timestamps {
                has_timestamps = true;
                combined_timestamps.extend(ts.into_iter().map(|t| t + chunk_offset_sec));
            }
            if let Some(durs) = result.durations
                && !durs.is_empty()
            {
                has_durations = true;
                combined_durations.extend(durs);
            }
        }
    }

    if any_success {
        let durations = if has_durations
            && !combined_durations.is_empty()
            && combined_durations.len() == combined_tokens.len()
        {
            Some(combined_durations)
        } else {
            None
        };
        let timestamps = if has_timestamps
            && !combined_timestamps.is_empty()
            && combined_timestamps.len() == combined_tokens.len()
        {
            Some(combined_timestamps)
        } else {
            None
        };
        Some(OfflineDecodeResult {
            text: combined_text,
            tokens: combined_tokens,
            timestamps,
            durations,
        })
    } else {
        None
    }
}

pub fn create_online_stream(recognizer: &SafeOnlineRecognizer) -> SafeStream {
    SafeStream(recognizer.0.create_stream())
}

pub fn accept_online_samples(stream: &mut SafeStream, samples: &[f32]) {
    stream.0.accept_waveform(16000, samples);
}

pub fn decode_online_ready(recognizer: &SafeOnlineRecognizer, stream: &mut SafeStream) {
    while recognizer.0.is_ready(&stream.0) {
        recognizer.0.decode(&stream.0);
    }
}

pub fn is_online_endpoint(recognizer: &SafeOnlineRecognizer, stream: &SafeStream) -> bool {
    recognizer.0.is_endpoint(&stream.0)
}

pub fn online_stream_result(
    recognizer: &SafeOnlineRecognizer,
    stream: &SafeStream,
) -> Option<OnlineDecodeResult> {
    recognizer
        .0
        .get_result(&stream.0)
        .map(|result| OnlineDecodeResult {
            text: result.text,
            tokens: result.tokens,
            timestamps: result.timestamps,
        })
}

pub fn reset_online_stream(recognizer: &SafeOnlineRecognizer, stream: &mut SafeStream) {
    recognizer.0.reset(&stream.0);
}
pub fn warmup_recognizer_dry_run(recognizer: &Recognizer) {
    if let Some(r) = recognizer.online() {
        let mut stream = create_online_stream(r);
        let dummy = vec![0.0f32; 1600];
        accept_online_samples(&mut stream, &dummy);
        decode_online_ready(r, &mut stream);
    } else if let Some(r) = recognizer.offline() {
        let dummy = vec![0.0f32; 3200];
        let _ = decode_offline_samples(r, &dummy);
    }
}

fn create_value_with_gpu_plan<T, F, E>(
    plan: GpuAccelerationPlan,
    mut create: F,
) -> Result<(T, Option<String>, Option<GpuFallbackNotice>), E>
where
    F: FnMut(Option<&str>) -> Result<T, E>,
    E: std::fmt::Display,
{
    let mut last_failure: Option<(String, E)> = None;

    for provider in plan.provider_options() {
        let provider_name = provider.as_deref();
        match create(provider_name) {
            Ok(value) => {
                let to_provider = provider_name.unwrap_or("cpu").to_string();
                let fallback_notice = last_failure.take().map(|(from_provider, error)| {
                    GpuFallbackNotice::new(from_provider, to_provider, error.to_string())
                });
                return Ok((value, provider, fallback_notice));
            }
            Err(error)
                if provider_name
                    .map(|provider| plan.should_retry_after_failure(provider))
                    .unwrap_or(false) =>
            {
                last_failure = Some((provider_name.unwrap_or("unknown").to_string(), error));
            }
            Err(error) => return Err(error),
        }
    }

    let (_, error) =
        last_failure.expect("GPU acceleration plan must include at least one provider");
    Err(error)
}

// SAFETY: `Recognizer` owns thread-safe sherpa-onnx recognizer handles initialized before sharing.
unsafe impl Send for Recognizer {}
// SAFETY: `Recognizer` only exposes shared read/decode APIs synchronized by the underlying runtime.
unsafe impl Sync for Recognizer {}

pub struct SafeStream(sherpa_onnx::OnlineStream);
// SAFETY: `SafeStream` owns its `OnlineStream` exclusively and may be moved between threads while
// all mutating FFI methods require `&mut SafeStream` (no `Sync`).
unsafe impl Send for SafeStream {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::PlatformEnv;

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct TestCreateResult {
        provider: Option<String>,
        fallback_notice: Option<GpuFallbackNotice>,
    }

    fn create_value_with_gpu_plan_for_test<F>(
        plan: GpuAccelerationPlan,
        create: F,
    ) -> Result<TestCreateResult, String>
    where
        F: FnMut(Option<&str>) -> Result<String, String>,
    {
        let (_value, provider, fallback_notice) = create_value_with_gpu_plan(plan, create)?;
        Ok(TestCreateResult {
            provider,
            fallback_notice,
        })
    }

    #[test]
    fn recognizer_factory_retries_auto_cuda_failure_on_cpu() {
        let plan =
            GpuAccelerationPlan::for_platform(Some("auto"), PlatformEnv::windows(true), false);
        let mut attempted = Vec::new();
        let result = create_value_with_gpu_plan_for_test(plan, |provider| {
            attempted.push(provider.map(str::to_string));
            match provider {
                Some("cuda") => Err("cuda init failed".to_string()),
                Some("cpu") => Ok("cpu".to_string()),
                other => Err(format!("unexpected provider: {other:?}")),
            }
        })
        .expect("cpu retry should succeed");

        assert_eq!(result.provider.as_deref(), Some("cpu"));
        let notice = result.fallback_notice.unwrap();
        assert_eq!(notice.from_provider, "cuda");
        assert_eq!(notice.to_provider, "cpu");
        assert_eq!(notice.error, "cuda init failed");
        assert_eq!(
            attempted,
            vec![Some("cuda".to_string()), Some("cpu".to_string())]
        );
    }

    #[test]
    fn recognizer_factory_retries_explicit_cuda_failure_on_cpu() {
        let plan =
            GpuAccelerationPlan::for_platform(Some("cuda"), PlatformEnv::windows(true), false);
        let mut attempted = Vec::new();
        let result = create_value_with_gpu_plan_for_test(plan, |provider| {
            attempted.push(provider.map(str::to_string));
            match provider {
                Some("cuda") => Err("cuda init failed".to_string()),
                Some("cpu") => Ok("cpu".to_string()),
                other => Err(format!("unexpected provider: {other:?}")),
            }
        })
        .expect("explicit cuda should fall back to cpu on failure");

        assert_eq!(result.provider.as_deref(), Some("cpu"));
        let notice = result.fallback_notice.unwrap();
        assert_eq!(notice.from_provider, "cuda");
        assert_eq!(notice.to_provider, "cpu");
        assert_eq!(notice.error, "cuda init failed");
        assert_eq!(
            attempted,
            vec![Some("cuda".to_string()), Some("cpu".to_string())]
        );
    }

    #[test]
    fn recognizer_factory_uses_cpu_when_cuda_unavailable() {
        let plan =
            GpuAccelerationPlan::for_platform(Some("auto"), PlatformEnv::windows(false), false);
        let mut attempted = Vec::new();
        let result = create_value_with_gpu_plan_for_test(plan, |provider| {
            attempted.push(provider.map(str::to_string));
            Ok(provider.unwrap_or("none").to_string())
        })
        .expect("cpu provider should be used directly");

        assert_eq!(result.provider.as_deref(), Some("cpu"));
        assert!(result.fallback_notice.is_none());
        assert_eq!(attempted, vec![Some("cpu".to_string())]);
    }
}
