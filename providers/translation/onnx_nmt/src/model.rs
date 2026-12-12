use crate::decoder::{BeamHypothesis, Decoder};
use crate::decoding::{last_step_rows, select_top_token_scores};
use crate::tokenizer::SentencePieceTokenizer;
use ort::session::{Session, builder::GraphOptimizationLevel};
use ort::value::Value;
use sona_core::ports::translation::TranslationPortError;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

static ORT_DYLIB_PATH: OnceLock<Option<PathBuf>> = OnceLock::new();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OnnxCudaPolicy {
    CpuOnly,
    Auto,
    ExplicitCuda,
}

/// Cache-key discriminator for ONNX NMT pools that tracks whether CUDA was explicitly
/// requested or auto-probed alongside the CUDA runtime addon activation epoch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OnnxCacheMode {
    CpuOnly,
    Auto { try_cuda: bool, addon_epoch: u64 },
    ExplicitCuda { addon_epoch: u64 },
}

fn resolve_onnx_cuda_policy(
    gpu_acceleration: Option<&str>,
) -> Result<OnnxCudaPolicy, TranslationPortError> {
    let normalized =
        sona_core::runtime::gpu::resolve_gpu_acceleration(gpu_acceleration.map(str::to_string))
            .map_err(|err| TranslationPortError::engine_failed(err.message))?
            .unwrap_or_else(|| "auto".to_string());
    if cfg!(target_os = "macos") {
        if normalized != "auto" && normalized != "cpu" {
            log::warn!(
                "[onnx-nmt] GPU backend '{normalized}' is not supported on macOS; falling back to CPU."
            );
        }
        return Ok(OnnxCudaPolicy::CpuOnly);
    }
    match normalized.as_str() {
        "cuda" => {
            if !sona_core::runtime::cuda_addon::is_onnx_cuda_runtime_available()
                || !sona_core::runtime::gpu::has_nvidia_gpu()
            {
                log::warn!(
                    "[onnx-nmt] Explicit CUDA acceleration requested, but the CUDA runtime or NVIDIA GPU is unavailable; falling back to CPU."
                );
                return Ok(OnnxCudaPolicy::CpuOnly);
            }
            Ok(OnnxCudaPolicy::ExplicitCuda)
        }
        "auto" => Ok(OnnxCudaPolicy::Auto),
        "vulkan" | "metal" => {
            log::warn!(
                "[onnx-nmt] GPU backend '{normalized}' is not supported by ONNX NMT; falling back to CPU."
            );
            Ok(OnnxCudaPolicy::CpuOnly)
        }
        _ => Ok(OnnxCudaPolicy::CpuOnly),
    }
}

fn normalized_gpu_mode_lossy(gpu_acceleration: Option<&str>) -> String {
    sona_core::runtime::gpu::resolve_gpu_acceleration(gpu_acceleration.map(str::to_string))
        .ok()
        .flatten()
        .unwrap_or_else(|| "auto".to_string())
}

/// Resolves the cache-key mode for ONNX NMT model pools without conflating explicit
/// `"cuda"` requests (when the addon is inactive) with `"cpu"` / `"auto"` entries.
pub fn resolve_onnx_cache_mode(gpu_acceleration: Option<&str>) -> OnnxCacheMode {
    if cfg!(target_os = "macos") {
        return OnnxCacheMode::CpuOnly;
    }
    let normalized = normalized_gpu_mode_lossy(gpu_acceleration);
    let addon_epoch = sona_core::runtime::cuda_addon::cuda_addon_epoch();
    match normalized.as_str() {
        "cuda" => OnnxCacheMode::ExplicitCuda { addon_epoch },
        "auto" => OnnxCacheMode::Auto {
            try_cuda: sona_core::runtime::cuda_addon::is_onnx_cuda_runtime_available()
                && sona_core::runtime::gpu::has_nvidia_gpu(),
            addon_epoch,
        },
        _ => OnnxCacheMode::CpuOnly,
    }
}

/// Returns whether ONNX NMT should attempt CUDA given the configured mode,
/// active CUDA runtime availability, and NVIDIA GPU hardware availability.
pub fn should_try_onnx_cuda(gpu_acceleration: Option<&str>) -> bool {
    if cfg!(target_os = "macos")
        || !sona_core::runtime::cuda_addon::is_onnx_cuda_runtime_available()
        || !sona_core::runtime::gpu::has_nvidia_gpu()
    {
        return false;
    }
    matches!(
        normalized_gpu_mode_lossy(gpu_acceleration).as_str(),
        "auto" | "cuda"
    )
}

/// Returns whether an active CUDA session is allowed to fall back to CPU on runtime inference errors.
pub(crate) fn allows_runtime_cpu_fallback(gpu_acceleration: Option<&str>) -> bool {
    if cfg!(target_os = "macos") {
        return false;
    }
    matches!(
        normalized_gpu_mode_lossy(gpu_acceleration).as_str(),
        "auto" | "cuda"
    )
}

fn check_ort_status(api: &ort_sys::OrtApi, status: ort_sys::OrtStatusPtr) -> Result<(), String> {
    if status.0.is_null() {
        return Ok(());
    }
    // SAFETY: `status.0` is a valid non-null OrtStatus owned by us and released right after reading.
    let message = unsafe {
        let msg_ptr = (api.GetErrorMessage)(status.0);
        let msg = if msg_ptr.is_null() {
            "unknown ONNX Runtime CUDA EP error".to_string()
        } else {
            std::ffi::CStr::from_ptr(msg_ptr)
                .to_string_lossy()
                .into_owned()
        };
        (api.ReleaseStatus)(status.0);
        msg
    };
    Err(message)
}

fn append_cuda_execution_provider(
    builder: &mut ort::session::builder::SessionBuilder,
) -> Result<(), String> {
    use ort::AsPointer;

    let api = ort::api();
    let mut cuda_options: *mut ort_sys::OrtCUDAProviderOptionsV2 = std::ptr::null_mut();
    // SAFETY: `api` is an initialized OrtApi table; `builder.ptr_mut()` is a valid OrtSessionOptions pointer.
    unsafe {
        check_ort_status(api, (api.CreateCUDAProviderOptions)(&mut cuda_options))?;
        let append_res = check_ort_status(
            api,
            (api.SessionOptionsAppendExecutionProvider_CUDA_V2)(builder.ptr_mut(), cuda_options),
        );
        if !cuda_options.is_null() {
            (api.ReleaseCUDAProviderOptions)(cuda_options);
        }
        append_res
    }
}

fn nmt_builder(
    num_threads: i32,
    use_cuda: bool,
) -> Result<ort::session::builder::SessionBuilder, String> {
    let mut builder = Session::builder()
        .map_err(|e| e.to_string())?
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .map_err(|e| e.to_string())?
        .with_intra_threads(num_threads.max(1) as usize)
        .map_err(|e| e.to_string())?;
    if use_cuda {
        append_cuda_execution_provider(&mut builder)?;
    }
    Ok(builder)
}

fn create_nmt_session(
    model_path: &Path,
    num_threads: i32,
    use_cuda: bool,
) -> Result<Session, String> {
    nmt_builder(num_threads, use_cuda)?
        .commit_from_file(model_path)
        .map_err(|e| e.to_string())
}

fn build_nmt_sessions(
    encoder_path: &Path,
    decoder_path: &Path,
    num_threads: i32,
    policy: OnnxCudaPolicy,
) -> Result<(Session, Decoder, &'static str), TranslationPortError> {
    let try_cuda = match policy {
        OnnxCudaPolicy::ExplicitCuda => true,
        OnnxCudaPolicy::Auto => {
            sona_core::runtime::cuda_addon::is_onnx_cuda_runtime_available()
                && sona_core::runtime::gpu::has_nvidia_gpu()
        }
        OnnxCudaPolicy::CpuOnly => false,
    };

    if try_cuda {
        match (
            create_nmt_session(encoder_path, num_threads, true),
            create_nmt_session(decoder_path, num_threads, true),
        ) {
            (Ok(enc), Ok(dec)) => {
                log::info!(
                    "[onnx-nmt] loaded encoder/decoder sessions in {} with CUDA execution provider",
                    encoder_path.parent().unwrap_or(encoder_path).display()
                );
                return Ok((enc, Decoder::full_prefix(dec), "cuda"));
            }
            (enc_res, dec_res) => {
                let err_detail = match (enc_res, dec_res) {
                    (Err(e), _) | (_, Err(e)) => e,
                    (Ok(_), Ok(_)) => unreachable!(),
                };
                log::warn!(
                    "[onnx-nmt] CUDA session initialization failed for {}; falling back to CPU: {err_detail}",
                    encoder_path.parent().unwrap_or(encoder_path).display()
                );
            }
        }
    }

    let enc = create_nmt_session(encoder_path, num_threads, false)
        .map_err(TranslationPortError::engine_failed)?;
    let builder = nmt_builder(num_threads, false).map_err(TranslationPortError::engine_failed)?;
    let dec = Decoder::cpu(builder, decoder_path)?;
    Ok((enc, dec, "cpu"))
}

/// Ensures the global ONNX Runtime library and environment are initialized without retaining a
/// static `Arc<Environment>`, allowing `ort`'s exit hook to call `ReleaseEnv` cleanly.
pub(super) fn ensure_ort_initialized() -> Result<(), TranslationPortError> {
    let dylib_path =
        ORT_DYLIB_PATH.get_or_init(sona_core::runtime::paths::resolve_bundled_onnxruntime_dylib);
    if let Some(dylib_path) = dylib_path {
        let _ = ort::init_from(dylib_path)
            .map_err(|e| TranslationPortError::engine_failed(e.to_string()))?
            .commit();
    } else {
        let _ = ort::init().commit();
    }
    ort::environment::Environment::current()
        .map(|_| ())
        .map_err(TranslationPortError::engine_failed)
}

// Keep stable tie ordering. Materialize token histories only for survivors;
// the parent index is also the row to gather from the previous step's K/V.
fn select_beams(
    previous: &[BeamHypothesis],
    mut candidates: Vec<(usize, i64, f32)>,
    beam_size: usize,
) -> Vec<BeamHypothesis> {
    candidates.sort_by(|a, b| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal));
    candidates
        .into_iter()
        .take(beam_size)
        .map(|(parent, token, score)| {
            let prefix = &previous[parent].tokens;
            let mut tokens = Vec::with_capacity(prefix.len() + 1);
            tokens.extend_from_slice(prefix);
            tokens.push(token);
            BeamHypothesis {
                tokens,
                score,
                parent,
            }
        })
        .collect()
}

pub struct OnnxNmtModel {
    encoder_session: Option<Mutex<Session>>,
    decoder_session: Option<Decoder>,
    source_tokenizer: SentencePieceTokenizer,
    target_tokenizer: SentencePieceTokenizer,
    max_length: usize,
    beam_size: usize,
    mock_mode: bool,
    execution_provider: &'static str,
}

impl OnnxNmtModel {
    pub fn load(model_dir: &Path, num_threads: i32) -> Result<Self, TranslationPortError> {
        Self::load_with_gpu(model_dir, num_threads, None)
    }

    pub fn load_with_gpu(
        model_dir: &Path,
        num_threads: i32,
        gpu_acceleration: Option<&str>,
    ) -> Result<Self, TranslationPortError> {
        let encoder_path = model_dir.join("encoder_model.onnx");
        let decoder_path = model_dir.join("decoder_model.onnx");
        let source_spm = model_dir.join("source.spm");
        let target_spm = model_dir.join("target.spm");
        let vocab_path = model_dir.join("vocab.json");

        if !encoder_path.exists()
            || !decoder_path.exists()
            || !source_spm.exists()
            || !target_spm.exists()
            || !vocab_path.is_file()
        {
            return Err(TranslationPortError::model_not_ready(format!(
                "Missing ONNX NMT model files or vocab.json in {}",
                model_dir.display()
            )));
        }

        let mut source_tokenizer = SentencePieceTokenizer::load(&source_spm)
            .map_err(TranslationPortError::tokenization_failed)?;
        let mut target_tokenizer = SentencePieceTokenizer::load(&target_spm)
            .map_err(TranslationPortError::tokenization_failed)?;

        source_tokenizer
            .load_vocab(&vocab_path)
            .map_err(TranslationPortError::tokenization_failed)?;
        target_tokenizer
            .load_vocab(&vocab_path)
            .map_err(TranslationPortError::tokenization_failed)?;
        ensure_ort_initialized()?;
        let policy = resolve_onnx_cuda_policy(gpu_acceleration)?;
        let (encoder_session, decoder_session, execution_provider) =
            build_nmt_sessions(&encoder_path, &decoder_path, num_threads, policy)?;
        Ok(Self {
            encoder_session: Some(Mutex::new(encoder_session)),
            decoder_session: Some(decoder_session),
            source_tokenizer,
            target_tokenizer,
            max_length: 256,
            beam_size: 4,
            mock_mode: false,
            execution_provider,
        })
    }

    pub fn execution_provider(&self) -> &'static str {
        self.execution_provider
    }

    pub fn new_mock(
        source_tokenizer: SentencePieceTokenizer,
        target_tokenizer: SentencePieceTokenizer,
    ) -> Self {
        Self {
            encoder_session: None,
            decoder_session: None,
            source_tokenizer,
            target_tokenizer,
            max_length: 256,
            beam_size: 4,
            mock_mode: true,
            execution_provider: "cpu",
        }
    }

    pub fn with_beam_size(mut self, beam_size: usize) -> Self {
        self.beam_size = beam_size.max(1);
        self
    }

    pub fn translate(&self, text: &str) -> Result<String, TranslationPortError> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(String::new());
        }

        if self.mock_mode {
            let tokens = self.source_tokenizer.encode(trimmed);
            return Ok(self.target_tokenizer.decode(&tokens));
        }

        let (Some(encoder), Some(decoder)) = (&self.encoder_session, &self.decoder_session) else {
            return Err(TranslationPortError::model_not_ready(
                "Model sessions not loaded",
            ));
        };

        let mut input_ids = self.source_tokenizer.encode(trimmed);
        const MAX_POS_EMBED: usize = 512;
        if input_ids.len() > MAX_POS_EMBED {
            let eos = self.source_tokenizer.eos_id as i64;
            input_ids.truncate(MAX_POS_EMBED - 1);
            input_ids.push(eos);
        }
        let seq_len = input_ids.len();

        let input_ids_array = ndarray::Array2::from_shape_vec((1, seq_len), input_ids)
            .map_err(TranslationPortError::inference_failed)?;

        let attention_mask_array =
            ndarray::Array2::from_shape_vec((1, seq_len), vec![1i64; seq_len])
                .map_err(TranslationPortError::inference_failed)?;

        let input_ids_val =
            Value::from_array(input_ids_array).map_err(TranslationPortError::inference_failed)?;
        let attention_mask_val = Value::from_array(attention_mask_array)
            .map_err(TranslationPortError::inference_failed)?;

        let mut encoder = encoder.lock().unwrap_or_else(|e| e.into_inner());
        let mut encoder_outputs = encoder
            .run(ort::inputs![
                "input_ids" => input_ids_val,
                "attention_mask" => attention_mask_val,
            ])
            .map_err(TranslationPortError::inference_failed)?;

        let last_hidden_state = encoder_outputs
            .remove("last_hidden_state")
            .or_else(|| encoder_outputs.remove("encoder_outputs"))
            .ok_or_else(|| {
                TranslationPortError::inference_failed("Encoder missing last_hidden_state output")
            })?;

        drop(encoder_outputs);
        drop(encoder);

        let start_pad = self.target_tokenizer.pad_id.unwrap_or(65000) as i64;
        let eos_id = self.target_tokenizer.eos_id as i64;
        let beam_size = self.beam_size.max(1);

        let mut active_beams = vec![BeamHypothesis {
            tokens: vec![start_pad],
            parent: 0,
            score: 0.0,
        }];
        let mut completed_hypotheses: Vec<(Vec<i64>, f32)> = Vec::new();

        let mut state = decoder.start(last_hidden_state, seq_len)?;
        let mut token_scores = Vec::new();

        for _ in 0..self.max_length {
            let logits_val = state.run(&active_beams)?;
            let (logits_shape, logits_data) = logits_val
                .try_extract_tensor::<f32>()
                .map_err(TranslationPortError::inference_failed)?;

            let [batch, steps, vocab] = logits_shape[..] else {
                return Err(TranslationPortError::inference_failed(
                    "Invalid logits shape",
                ));
            };
            if batch as usize != active_beams.len() {
                return Err(TranslationPortError::inference_failed(
                    "Invalid decoder batch size",
                ));
            }
            let rows = last_step_rows(
                logits_data,
                steps as usize,
                vocab as usize,
                active_beams.len(),
            )?;
            let mut all_candidates = Vec::new();
            for (beam_idx, (beam, beam_logits)) in active_beams.iter().zip(rows).enumerate() {
                select_top_token_scores(beam_logits, start_pad, 2 * beam_size, &mut token_scores);

                for &(token_id, lp) in &token_scores {
                    let total_score = beam.score + lp;
                    let token_i64 = token_id as i64;
                    if token_i64 == eos_id {
                        let gen_len = beam.tokens.len().saturating_sub(1).max(1);
                        let length_penalty = ((5.0 + gen_len as f32) / 6.0).powf(1.0);
                        let normalized_score = total_score / length_penalty;
                        completed_hypotheses.push((beam.tokens.clone(), normalized_score));
                    } else {
                        all_candidates.push((beam_idx, token_i64, total_score));
                    }
                }
            }

            if all_candidates.is_empty() {
                break;
            }

            active_beams = select_beams(&active_beams, all_candidates, beam_size);

            if completed_hypotheses.len() >= beam_size {
                let best_completed_score = completed_hypotheses
                    .iter()
                    .map(|c| c.1)
                    .fold(f32::NEG_INFINITY, f32::max);
                let active_len = active_beams[0].tokens.len().saturating_sub(1).max(1);
                let active_penalty = ((5.0 + active_len as f32) / 6.0).powf(1.0);
                let best_active_potential = active_beams[0].score / active_penalty;
                if best_completed_score >= best_active_potential {
                    break;
                }
            }
        }

        let best_tokens = if !completed_hypotheses.is_empty() {
            completed_hypotheses
                .sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            completed_hypotheses[0].0.clone()
        } else {
            active_beams[0].tokens.clone()
        };

        let output_tokens = if best_tokens.len() > 1 {
            &best_tokens[1..]
        } else {
            &[]
        };
        let decoded = self.target_tokenizer.decode(output_tokens);
        Ok(decoded)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incremental_beams_preserve_ancestry_on_ties_splits_and_reordering() {
        let beams = [11, 22, 33].map(|token| BeamHypothesis {
            tokens: vec![0, token],
            parent: 0,
            score: 0.0,
        });
        let next = select_beams(
            &beams,
            vec![(0, 1, -1.0), (1, 2, -3.0), (2, 3, 0.0), (2, 4, -1.0)],
            3,
        );
        assert_eq!(next.iter().map(|b| b.parent).collect::<Vec<_>>(), [2, 0, 2]);
        assert_eq!(next[0].tokens, [0, 33, 3]);
        assert_eq!(next[1].tokens, [0, 11, 1]);
        assert_eq!(next[2].tokens, [0, 33, 4]);
        assert_eq!(next[2].score, -1.0);
    }

    #[test]
    #[ignore = "compare translations with the previous CPU projection using SONA_NMT_BENCH_MODEL_DIR"]
    fn compare_incremental_translations() {
        let dir = std::env::var_os("SONA_NMT_BENCH_MODEL_DIR").unwrap();
        let dir = Path::new(&dir);
        let mut model = OnnxNmtModel::load_with_gpu(dir, 2, Some("cpu")).unwrap();
        assert!(model.decoder_session.as_ref().unwrap().is_incremental());
        let bytes = crate::projection::verified_decoder(&dir.join("decoder_model.onnx"))
            .and_then(|bytes| crate::projection::rewrite_projection(&bytes))
            .unwrap();
        let session = nmt_builder(2, false)
            .unwrap()
            .commit_from_memory(&bytes)
            .unwrap();
        drop(bytes);
        let mut other = Some(Decoder::full_prefix(session));
        let texts = [
            "Hi!",
            "No.",
            "What is your name?",
            "Thank you very much.",
            "Good morning.",
            "Can you hear me now?",
            "I didn't say it was easy.",
            "The total is $12.50, including a 5% discount.",
            "Let's meet at 10:30 a.m. on Friday, March 12.",
            "We will publish version 2.0 after the tests pass.",
            "She said, \"I don't know.\" Then she laughed.",
            "Press Ctrl+C to copy the selected text to the clipboard.",
            "The train from New York to Boston was delayed by heavy rain.",
            "In 2025, the company opened three new offices in Europe and Asia.",
            "Wait, wait, wait. That's not what I meant. Let me start over.",
            "The meeting will start at nine tomorrow morning. Please bring the report and share the results with the team.",
        ];
        for beam in [1, 4] {
            model.beam_size = beam;
            let translate = |model: &OnnxNmtModel| texts.map(|text| model.translate(text).unwrap());
            let actual = translate(&model);
            std::mem::swap(&mut other, &mut model.decoder_session);
            let expected = translate(&model);
            std::mem::swap(&mut other, &mut model.decoder_session);
            for (idx, text) in texts.iter().enumerate() {
                assert_eq!(actual[idx], expected[idx], "beam={beam}, text={text}");
            }
        }
    }

    #[test]
    fn onnx_cuda_policy_falls_back_to_cpu_without_active_runtime() {
        if cfg!(target_os = "macos")
            || (sona_core::runtime::cuda_addon::is_onnx_cuda_runtime_available()
                && sona_core::runtime::gpu::has_nvidia_gpu())
        {
            return;
        }
        assert_eq!(
            resolve_onnx_cuda_policy(Some("cuda")).unwrap(),
            OnnxCudaPolicy::CpuOnly
        );
    }

    #[test]
    fn onnx_cuda_policy_disables_cuda_for_cpu_vulkan_and_metal() {
        assert_eq!(
            resolve_onnx_cuda_policy(Some("cpu")).unwrap(),
            OnnxCudaPolicy::CpuOnly
        );
        assert_eq!(
            resolve_onnx_cuda_policy(Some("vulkan")).unwrap(),
            OnnxCudaPolicy::CpuOnly
        );
        assert_eq!(
            resolve_onnx_cuda_policy(Some("metal")).unwrap(),
            OnnxCudaPolicy::CpuOnly
        );
        if !cfg!(target_os = "macos") {
            assert_eq!(
                resolve_onnx_cuda_policy(Some("auto")).unwrap(),
                OnnxCudaPolicy::Auto
            );
            assert_eq!(
                resolve_onnx_cuda_policy(None).unwrap(),
                OnnxCudaPolicy::Auto
            );
        }
    }

    #[test]
    fn onnx_cache_mode_separates_explicit_cuda_auto_and_cpu() {
        if cfg!(target_os = "macos") {
            assert_eq!(
                resolve_onnx_cache_mode(Some("cuda")),
                OnnxCacheMode::CpuOnly
            );
            return;
        }
        let cuda_mode = resolve_onnx_cache_mode(Some("cuda"));
        let cpu_mode = resolve_onnx_cache_mode(Some("cpu"));
        let vulkan_mode = resolve_onnx_cache_mode(Some("vulkan"));
        let auto_mode = resolve_onnx_cache_mode(Some("auto"));
        assert_eq!(cpu_mode, OnnxCacheMode::CpuOnly);
        assert_eq!(vulkan_mode, OnnxCacheMode::CpuOnly);
        assert!(matches!(cuda_mode, OnnxCacheMode::ExplicitCuda { .. }));
        assert!(matches!(auto_mode, OnnxCacheMode::Auto { .. }));
        assert_ne!(cuda_mode, cpu_mode);
        assert_ne!(cuda_mode, auto_mode);
    }

    #[test]
    fn runtime_cpu_fallback_is_enabled_for_auto_and_explicit_cuda() {
        if cfg!(target_os = "macos") {
            assert!(!allows_runtime_cpu_fallback(Some("auto")));
            assert!(!allows_runtime_cpu_fallback(Some("cuda")));
            return;
        }
        assert!(allows_runtime_cpu_fallback(None));
        assert!(allows_runtime_cpu_fallback(Some("auto")));
        assert!(allows_runtime_cpu_fallback(Some("directml")));
        assert!(allows_runtime_cpu_fallback(Some("cuda")));
        assert!(!allows_runtime_cpu_fallback(Some("cpu")));
        assert!(!allows_runtime_cpu_fallback(Some("vulkan")));
    }
}
