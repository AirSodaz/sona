use sona_core::ports::asr::{AsrPortError, AsrPortErrorKind};
use std::f32::consts::PI;
use std::path::Path;

pub const SAMPLE_RATE: u32 = 16_000;
pub const FRAME_LENGTH_SAMPLES: usize = 400; // 25ms @ 16kHz
pub const FRAME_SHIFT_SAMPLES: usize = 160; // 10ms @ 16kHz
pub const PREEMPHASIS: f32 = 0.97;
pub const FFT_SIZE: usize = 512;
pub const NUM_MEL_BINS: usize = 80;
pub const LOW_FREQ: f32 = 20.0;
pub const HIGH_FREQ: f32 = 8000.0;

/// Embedded CMVN shifts for speech_fsmn_vad_zh-cn-16k-common.
#[allow(clippy::excessive_precision)]
pub const FSMN_CMVN_SHIFTS: [f32; 80] = [
    -8.311879_f32,
    -8.600912_f32,
    -9.615928_f32,
    -10.435950_f32,
    -11.212920_f32,
    -11.883330_f32,
    -12.362430_f32,
    -12.637060_f32,
    -12.881800_f32,
    -12.830660_f32,
    -12.891030_f32,
    -12.956660_f32,
    -13.197630_f32,
    -13.405980_f32,
    -13.491130_f32,
    -13.554600_f32,
    -13.556390_f32,
    -13.519150_f32,
    -13.682840_f32,
    -13.532890_f32,
    -13.421070_f32,
    -13.655190_f32,
    -13.507130_f32,
    -13.752510_f32,
    -13.767150_f32,
    -13.874080_f32,
    -13.731090_f32,
    -13.704120_f32,
    -13.560730_f32,
    -13.534880_f32,
    -13.548950_f32,
    -13.562280_f32,
    -13.594080_f32,
    -13.620470_f32,
    -13.641980_f32,
    -13.661090_f32,
    -13.626690_f32,
    -13.582970_f32,
    -13.573870_f32,
    -13.473900_f32,
    -13.530630_f32,
    -13.483480_f32,
    -13.610470_f32,
    -13.647160_f32,
    -13.715460_f32,
    -13.791840_f32,
    -13.906140_f32,
    -14.030980_f32,
    -14.182050_f32,
    -14.358810_f32,
    -14.484190_f32,
    -14.601720_f32,
    -14.705910_f32,
    -14.833620_f32,
    -14.921220_f32,
    -15.006220_f32,
    -15.051220_f32,
    -15.031190_f32,
    -14.990280_f32,
    -14.923020_f32,
    -14.869270_f32,
    -14.826910_f32,
    -14.797200_f32,
    -14.769090_f32,
    -14.713560_f32,
    -14.612770_f32,
    -14.516960_f32,
    -14.422520_f32,
    -14.364050_f32,
    -14.304510_f32,
    -14.231610_f32,
    -14.198510_f32,
    -14.166330_f32,
    -14.156490_f32,
    -14.105040_f32,
    -13.995180_f32,
    -13.795620_f32,
    -13.399600_f32,
    -12.776700_f32,
    -11.712080_f32,
];

/// Embedded CMVN rescales for speech_fsmn_vad_zh-cn-16k-common.
#[allow(clippy::excessive_precision)]
pub const FSMN_CMVN_RESCALES: [f32; 80] = [
    0.155775_f32,
    0.154484_f32,
    0.152738_f32,
    0.151872_f32,
    0.150603_f32,
    0.148926_f32,
    0.147067_f32,
    0.144706_f32,
    0.143631_f32,
    0.144357_f32,
    0.145185_f32,
    0.145516_f32,
    0.145282_f32,
    0.144572_f32,
    0.143920_f32,
    0.143587_f32,
    0.143602_f32,
    0.143878_f32,
    0.144209_f32,
    0.144884_f32,
    0.145476_f32,
    0.145663_f32,
    0.146268_f32,
    0.146739_f32,
    0.147272_f32,
    0.147664_f32,
    0.148091_f32,
    0.148374_f32,
    0.148884_f32,
    0.149364_f32,
    0.149709_f32,
    0.150038_f32,
    0.150292_f32,
    0.150539_f32,
    0.150679_f32,
    0.150710_f32,
    0.150599_f32,
    0.150544_f32,
    0.150594_f32,
    0.150813_f32,
    0.150957_f32,
    0.151240_f32,
    0.151462_f32,
    0.151619_f32,
    0.151616_f32,
    0.151556_f32,
    0.151497_f32,
    0.151398_f32,
    0.151261_f32,
    0.151076_f32,
    0.151060_f32,
    0.151043_f32,
    0.151077_f32,
    0.151117_f32,
    0.151192_f32,
    0.151023_f32,
    0.150805_f32,
    0.150588_f32,
    0.150349_f32,
    0.150237_f32,
    0.150173_f32,
    0.150076_f32,
    0.150006_f32,
    0.149978_f32,
    0.150057_f32,
    0.150266_f32,
    0.150469_f32,
    0.150533_f32,
    0.150551_f32,
    0.150533_f32,
    0.150427_f32,
    0.150244_f32,
    0.149967_f32,
    0.149712_f32,
    0.149466_f32,
    0.149310_f32,
    0.149368_f32,
    0.149550_f32,
    0.149974_f32,
    0.150965_f32,
];

/// Cepstral Mean and Variance Normalization parameters.
#[derive(Clone, Debug)]
pub struct CmvnParams {
    pub shifts: [f32; 80],
    pub rescales: [f32; 80],
}

impl Default for CmvnParams {
    fn default() -> Self {
        Self {
            shifts: FSMN_CMVN_SHIFTS,
            rescales: FSMN_CMVN_RESCALES,
        }
    }
}

impl CmvnParams {
    pub fn apply(&self, feats: &mut [f32; 80]) {
        for (i, feat) in feats.iter_mut().enumerate() {
            *feat = (*feat + self.shifts[i]) * self.rescales[i];
        }
    }

    /// Loads CMVN parameters from an `am.mvn` or `vad.mvn` Kaldi-style text file.
    pub fn load_am_mvn(path: &Path) -> Result<Self, AsrPortError> {
        let content = std::fs::read_to_string(path).map_err(|err| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                format!("Failed to read CMVN file at {}: {err}", path.display()),
            )
        })?;

        let mut shifts = [0.0f32; 80];
        let mut rescales = [1.0f32; 80];
        let mut found_shift = false;
        let mut found_rescale = false;

        let lines: Vec<&str> = content.lines().collect();
        let mut i = 0;
        while i < lines.len() {
            let line = lines[i].trim();
            if line.starts_with("<AddShift>") {
                let (vals, next_i) = parse_kaldi_vector_multiline(&lines, i)?;
                if vals.len() != NUM_MEL_BINS && vals.len() != 400 {
                    return Err(AsrPortError::new(
                        AsrPortErrorKind::Model,
                        format!(
                            "Invalid <AddShift> vector dimension in {}: expected {} or 400, got {}",
                            path.display(),
                            NUM_MEL_BINS,
                            vals.len()
                        ),
                    ));
                }
                shifts.copy_from_slice(&vals[..NUM_MEL_BINS]);
                found_shift = true;
                i = next_i;
                continue;
            } else if line.starts_with("<Rescale>") {
                let (vals, next_i) = parse_kaldi_vector_multiline(&lines, i)?;
                if vals.len() != NUM_MEL_BINS && vals.len() != 400 {
                    return Err(AsrPortError::new(
                        AsrPortErrorKind::Model,
                        format!(
                            "Invalid <Rescale> vector dimension in {}: expected {} or 400, got {}",
                            path.display(),
                            NUM_MEL_BINS,
                            vals.len()
                        ),
                    ));
                }
                rescales.copy_from_slice(&vals[..NUM_MEL_BINS]);
                found_rescale = true;
                i = next_i;
                continue;
            }
            i += 1;
        }
        if !found_shift || !found_rescale {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Model,
                format!("Invalid CMVN file structure at {}", path.display()),
            ));
        }

        Ok(Self { shifts, rescales })
    }

    /// Loads CMVN parameters from a FireRedVAD `cmvn.json` file containing
    /// `means` and `inv_stddevs` 80-dim vectors (`(x - mean) * inv_stddev`).
    pub fn load_firered_json(path: &Path) -> Result<Self, AsrPortError> {
        let content = std::fs::read_to_string(path).map_err(|err| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "Failed to read FireRed CMVN JSON at {}: {err}",
                    path.display()
                ),
            )
        })?;
        Self::from_firered_json_str(&content, path)
    }

    pub fn from_firered_json_str(content: &str, source: &Path) -> Result<Self, AsrPortError> {
        let value: serde_json::Value = serde_json::from_str(content).map_err(|err| {
            AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "Failed to parse FireRed CMVN JSON at {}: {err}",
                    source.display()
                ),
            )
        })?;
        if let Some(dim) = value.get("dim") {
            let dim_val = dim.as_u64().ok_or_else(|| {
                AsrPortError::new(
                    AsrPortErrorKind::Model,
                    format!("Invalid 'dim' field in {}", source.display()),
                )
            })?;
            if dim_val != NUM_MEL_BINS as u64 {
                return Err(AsrPortError::new(
                    AsrPortErrorKind::Model,
                    format!(
                        "Invalid FireRed CMVN dim {dim_val} in {} (expected {NUM_MEL_BINS})",
                        source.display()
                    ),
                ));
            }
        }
        let means = value
            .get("means")
            .and_then(|v| v.as_array())
            .ok_or_else(|| {
                AsrPortError::new(
                    AsrPortErrorKind::Model,
                    format!("Missing 'means' array in {}", source.display()),
                )
            })?;
        let inv_stddevs = value
            .get("inv_stddevs")
            .and_then(|v| v.as_array())
            .ok_or_else(|| {
                AsrPortError::new(
                    AsrPortErrorKind::Model,
                    format!("Missing 'inv_stddevs' array in {}", source.display()),
                )
            })?;
        if means.len() != NUM_MEL_BINS || inv_stddevs.len() != NUM_MEL_BINS {
            return Err(AsrPortError::new(
                AsrPortErrorKind::Model,
                format!(
                    "Invalid FireRed CMVN dimension in {}: expected {NUM_MEL_BINS}, got means={} inv_stddevs={}",
                    source.display(),
                    means.len(),
                    inv_stddevs.len()
                ),
            ));
        }
        let mut shifts = [0.0f32; NUM_MEL_BINS];
        let mut rescales = [1.0f32; NUM_MEL_BINS];
        for i in 0..NUM_MEL_BINS {
            let m = means[i].as_f64().ok_or_else(|| {
                AsrPortError::new(
                    AsrPortErrorKind::Model,
                    format!("Non-numeric means[{i}] in {}", source.display()),
                )
            })? as f32;
            let s = inv_stddevs[i].as_f64().ok_or_else(|| {
                AsrPortError::new(
                    AsrPortErrorKind::Model,
                    format!("Non-numeric inv_stddevs[{i}] in {}", source.display()),
                )
            })? as f32;
            if !m.is_finite() || !s.is_finite() || s < 0.0 {
                return Err(AsrPortError::new(
                    AsrPortErrorKind::Model,
                    format!("Invalid CMVN value at index {i} in {}", source.display()),
                ));
            }
            shifts[i] = -m;
            rescales[i] = s;
        }
        Ok(Self { shifts, rescales })
    }
}

fn parse_kaldi_vector_multiline(
    lines: &[&str],
    start_idx: usize,
) -> Result<(Vec<f32>, usize), AsrPortError> {
    let mut out = Vec::with_capacity(80);
    let mut collecting = false;
    let mut current_idx = start_idx;

    while current_idx < lines.len() {
        let line = lines[current_idx].trim();
        let start = if !collecting {
            if current_idx > start_idx && line.starts_with('<') {
                if line.starts_with("<LearnRateCoef>") {
                    if let Some(pos) = line.find('[') {
                        collecting = true;
                        pos + 1
                    } else {
                        current_idx += 1;
                        continue;
                    }
                } else {
                    return Err(AsrPortError::new(
                        AsrPortErrorKind::Model,
                        format!("Unexpected tag '{line}' while searching for vector start '['"),
                    ));
                }
            } else if let Some(pos) = line.find('[') {
                collecting = true;
                pos + 1
            } else {
                current_idx += 1;
                continue;
            }
        } else {
            0
        };

        if collecting {
            let end = line[start..].find(']').map(|p| start + p);
            let slice = match end {
                Some(end_pos) => &line[start..end_pos],
                None => &line[start..],
            };

            for token in slice.split_whitespace() {
                let v = token.parse::<f32>().map_err(|err| {
                    AsrPortError::new(
                        AsrPortErrorKind::Model,
                        format!("Failed to parse CMVN float token '{token}': {err}"),
                    )
                })?;
                if !v.is_finite() {
                    return Err(AsrPortError::new(
                        AsrPortErrorKind::Model,
                        format!("Non-finite float token '{token}' in CMVN file"),
                    ));
                }
                out.push(v);
            }
            if end.is_some() {
                return Ok((out, current_idx + 1));
            }
        }
        current_idx += 1;
    }

    if collecting {
        Err(AsrPortError::new(
            AsrPortErrorKind::Model,
            "Unclosed '[' in Kaldi vector",
        ))
    } else {
        Err(AsrPortError::new(
            AsrPortErrorKind::Model,
            "Missing '[' in Kaldi vector",
        ))
    }
}

/// Sparse triangular mel filter definition.
#[derive(Clone, Debug)]
struct MelFilter {
    offset: usize,
    weights: Vec<f32>,
}

/// 80-dim Log-Mel Filterbank Extractor matching Kaldi and FunASR standard.
#[derive(Clone, Debug)]
pub struct FbankExtractor {
    tables: &'static FbankTables,
}

#[derive(Debug)]
struct FbankTables {
    window: [f32; FRAME_LENGTH_SAMPLES],
    filters: Vec<MelFilter>,
    bit_rev: [u16; FFT_SIZE],
    // Stage-local tables allow contiguous loads for both butterfly operands.
    twiddle_re: [f32; FFT_SIZE - 1],
    twiddle_im: [f32; FFT_SIZE - 1],
}

impl Default for FbankExtractor {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WindowKind {
    Hamming,
    Povey,
}

impl FbankTables {
    fn new(kind: WindowKind) -> Self {
        // 1. Precompute window (Hamming for FunASR FSMN-VAD, Povey for Kaldi/FireRedVAD)
        let mut window = [0.0f32; FRAME_LENGTH_SAMPLES];
        for (n, w) in window.iter_mut().enumerate() {
            let angle = 2.0 * PI * n as f32 / (FRAME_LENGTH_SAMPLES as f32 - 1.0);
            *w = match kind {
                WindowKind::Hamming => 0.54 - 0.46 * angle.cos(),
                WindowKind::Povey => (0.5 - 0.5 * angle.cos()).powf(0.85),
            };
        }

        // 2. Precompute triangular Mel filterbanks matching Kaldi mel-computations
        let low_mel = mel_scale(LOW_FREQ);
        let high_mel = mel_scale(HIGH_FREQ);
        let delta_mel = (high_mel - low_mel) / (NUM_MEL_BINS as f32 + 1.0);

        let mut filters = Vec::with_capacity(NUM_MEL_BINS);
        for bin in 0..NUM_MEL_BINS {
            let left_mel = low_mel + bin as f32 * delta_mel;
            let center_mel = low_mel + (bin as f32 + 1.0) * delta_mel;
            let right_mel = low_mel + (bin as f32 + 2.0) * delta_mel;

            let mut bin_weights = Vec::new();
            let mut first_idx = None;

            for k in 0..=FFT_SIZE / 2 {
                let freq = k as f32 * SAMPLE_RATE as f32 / FFT_SIZE as f32;
                let mel = mel_scale(freq);

                if mel > left_mel && mel < right_mel {
                    let weight = if mel <= center_mel {
                        (mel - left_mel) / (center_mel - left_mel)
                    } else {
                        (right_mel - mel) / (right_mel - center_mel)
                    };

                    if first_idx.is_none() {
                        first_idx = Some(k);
                    }
                    bin_weights.push(weight);
                } else if first_idx.is_some() {
                    // Filter is triangular and contiguous; exit loop once past right_mel
                    break;
                }
            }

            filters.push(MelFilter {
                offset: first_idx.unwrap_or(0),
                weights: bin_weights,
            });
        }

        // 3. Precompute bit reversal table for 512-point FFT
        let mut bit_rev = [0u16; FFT_SIZE];
        for (i, slot) in bit_rev.iter_mut().enumerate() {
            let mut r = 0u16;
            let mut val = i as u16;
            for _ in 0..9 {
                r = (r << 1) | (val & 1);
                val >>= 1;
            }
            *slot = r;
        }
        // A stage of width 2h uses h factors starting at offset h-1.
        let mut twiddle_re = [0.0; FFT_SIZE - 1];
        let mut twiddle_im = [0.0; FFT_SIZE - 1];
        let mut half = 1;
        while half < FFT_SIZE {
            for j in 0..half {
                let k = j * (FFT_SIZE / (2 * half));
                let angle = -2.0 * PI * k as f32 / FFT_SIZE as f32;
                twiddle_re[half - 1 + j] = angle.cos();
                twiddle_im[half - 1 + j] = angle.sin();
            }
            half *= 2;
        }

        Self {
            window,
            filters,
            bit_rev,
            twiddle_re,
            twiddle_im,
        }
    }
}

impl FbankExtractor {
    pub fn new() -> Self {
        // Frame size, sample rate and filter definitions are fixed for FSMN.
        static TABLES: std::sync::LazyLock<FbankTables> =
            std::sync::LazyLock::new(|| FbankTables::new(WindowKind::Hamming));
        Self { tables: &TABLES }
    }

    /// Creates an 80-dim Kaldi log-mel filterbank extractor with a Povey window
    /// (matching `kaldi_native_fbank` defaults used by FireRedVAD).
    pub fn new_povey() -> Self {
        static TABLES: std::sync::LazyLock<FbankTables> =
            std::sync::LazyLock::new(|| FbankTables::new(WindowKind::Povey));
        Self { tables: &TABLES }
    }

    // Each stage reads independent contiguous butterflies. Keeping the width
    // constant lets LLVM vectorize without changing the per-bin arithmetic.
    #[inline(always)]
    fn fft_stage<const WIDTH: usize>(&self, re: &mut [f32; FFT_SIZE], im: &mut [f32; FFT_SIZE]) {
        let half = WIDTH / 2;
        let wr = &self.tables.twiddle_re[half - 1..WIDTH - 1];
        let wi = &self.tables.twiddle_im[half - 1..WIDTH - 1];
        for (r, i) in re
            .as_chunks_mut::<WIDTH>()
            .0
            .iter_mut()
            .zip(im.as_chunks_mut::<WIDTH>().0)
        {
            let (lo_r, hi_r) = r.split_at_mut(half);
            let (lo_i, hi_i) = i.split_at_mut(half);
            for j in 0..half {
                let tr = wr[j] * hi_r[j] - wi[j] * hi_i[j];
                let ti = wr[j] * hi_i[j] + wi[j] * hi_r[j];
                hi_r[j] = lo_r[j] - tr;
                hi_i[j] = lo_i[j] - ti;
                lo_r[j] += tr;
                lo_i[j] += ti;
            }
        }
    }

    fn fft(&self, re: &mut [f32; FFT_SIZE], im: &mut [f32; FFT_SIZE]) {
        const { assert!(FFT_SIZE == 512) };
        self.fft_stage::<2>(re, im);
        self.fft_stage::<4>(re, im);
        self.fft_stage::<8>(re, im);
        self.fft_stage::<16>(re, im);
        self.fft_stage::<32>(re, im);
        self.fft_stage::<64>(re, im);
        self.fft_stage::<128>(re, im);
        self.fft_stage::<256>(re, im);
        self.fft_stage::<512>(re, im);
    }

    /// Extracts 80 log-mel filterbank energies from a single 400-sample (25ms) frame.
    ///
    /// # Panics
    /// Panics if `window_samples.len() != 400`.
    pub fn extract_frame(&self, window_samples: &[f32]) -> [f32; NUM_MEL_BINS] {
        self.frame_with_fft(window_samples, |re, im| self.fft(re, im))
    }

    fn frame_with_fft(
        &self,
        window_samples: &[f32],
        transform: impl FnOnce(&mut [f32; FFT_SIZE], &mut [f32; FFT_SIZE]),
    ) -> [f32; NUM_MEL_BINS] {
        assert_eq!(
            window_samples.len(),
            FRAME_LENGTH_SAMPLES,
            "Frame length must be exactly 400 samples"
        );

        // 1. Remove DC offset
        let sum: f32 = window_samples.iter().sum();
        let mean = sum / FRAME_LENGTH_SAMPLES as f32;

        let mut buf = [0.0f32; FFT_SIZE];
        for i in 0..FRAME_LENGTH_SAMPLES {
            buf[i] = (window_samples[i] - mean) * 32768.0;
        }
        // 2. Pre-emphasis: y[n] = x[n] - 0.97 * x[n-1]
        for i in (1..FRAME_LENGTH_SAMPLES).rev() {
            buf[i] -= PREEMPHASIS * buf[i - 1];
        }
        // Follows Kaldi spec: (*waveform)(0) -= preemph_coeff * (*waveform)(0) (feat/feature-window.cc)
        buf[0] -= PREEMPHASIS * buf[0];

        // 3. Apply window function (Hamming for FSMN, Povey for FireRedVAD)
        for (i, slot) in buf[..FRAME_LENGTH_SAMPLES].iter_mut().enumerate() {
            *slot *= self.tables.window[i];
        }

        // 4. In-place 512-point real-to-complex FFT
        let mut re = [0.0f32; FFT_SIZE];
        let mut im = [0.0f32; FFT_SIZE];
        for i in 0..FFT_SIZE {
            re[i] = buf[self.tables.bit_rev[i] as usize];
        }

        transform(&mut re, &mut im);

        // 5. Power spectrum for bins 0..=256
        let mut power = [0.0f32; FFT_SIZE / 2 + 1];
        for k in 0..=FFT_SIZE / 2 {
            power[k] = re[k] * re[k] + im[k] * im[k];
        }

        // 6. Mel filterbank energies
        let mut out = [0.0f32; NUM_MEL_BINS];
        for (bin_idx, filter) in self.tables.filters.iter().enumerate() {
            let mut energy = 0.0f32;
            for (w_idx, &weight) in filter.weights.iter().enumerate() {
                energy += weight * power[filter.offset + w_idx];
            }
            // Log energy with float epsilon floor matching Kaldi; propagate non-finite values
            // (+Inf/NaN) so callers' finiteness guards treat overflowed frames as silence.
            out[bin_idx] = if !energy.is_finite() {
                if energy.is_nan() {
                    f32::NAN
                } else {
                    f32::INFINITY
                }
            } else {
                energy.max(f32::EPSILON).ln()
            };
        }

        out
    }

    fn frames<'a>(
        &'a self,
        samples: &'a [f32],
    ) -> impl ExactSizeIterator<Item = [f32; NUM_MEL_BINS]> + 'a {
        samples
            .windows(FRAME_LENGTH_SAMPLES)
            .step_by(FRAME_SHIFT_SAMPLES)
            .map(|window| self.extract_frame(window))
    }

    /// Extracts 80-dim log-mel filterbanks for all frames in a 16kHz audio slice.
    pub fn extract_all(&self, samples: &[f32]) -> Vec<[f32; NUM_MEL_BINS]> {
        self.frames(samples).collect()
    }

    /// Produce the ONNX input directly, without retaining a second timeline of
    /// raw or normalized 80-bin frames.
    #[cfg(test)]
    pub(crate) fn fsmn_features(&self, samples: &[f32], cmvn: &CmvnParams) -> Vec<[f32; 400]> {
        stack_normalized_frames(self.frames(samples), cmvn, 1)
    }
}

/// Normalize each 80-bin frame once, then stack five consecutive frames
/// with stride `lfr_n`, repeating the edge frames for symmetric padding.
///
/// # Panics
/// Panics if `lfr_m != 5` or `lfr_n == 0`.
pub fn apply_lfr_and_cmvn(
    frames: &[[f32; NUM_MEL_BINS]],
    cmvn: &CmvnParams,
    lfr_m: usize,
    lfr_n: usize,
) -> Vec<[f32; 400]> {
    assert!(lfr_n > 0, "lfr_n must be greater than 0");
    assert_eq!(
        lfr_m, 5,
        "lfr_m must be 5 to produce 400-dim stacked frames"
    );
    stack_normalized_frames(frames.iter().copied(), cmvn, lfr_n)
}

fn stack_normalized_frames(
    frames: impl ExactSizeIterator<Item = [f32; NUM_MEL_BINS]>,
    cmvn: &CmvnParams,
    stride: usize,
) -> Vec<[f32; 400]> {
    let count = frames.len();
    let mut output = Vec::with_capacity(count.div_ceil(stride));
    let mut history = [[0.0; NUM_MEL_BINS]; 5];
    let mut frames = frames.enumerate();
    let mut loaded = 0;
    for center in (0..count).step_by(stride) {
        // Read only through the right context. Indices in the current window
        // differ by at most four, so they never collide in the five slots.
        let end = (center + 3).min(count);
        for (index, mut frame) in frames.by_ref().take(end - loaded) {
            cmvn.apply(&mut frame);
            history[index % 5] = frame;
        }
        loaded = end;
        let mut stacked = [0.0; 400];
        for (offset, dst) in stacked
            .as_chunks_mut::<NUM_MEL_BINS>()
            .0
            .iter_mut()
            .enumerate()
        {
            let index = (center + offset).saturating_sub(2).min(count - 1);
            *dst = history[index % 5];
        }
        output.push(stacked);
    }
    output
}

#[inline]
fn mel_scale(freq: f32) -> f32 {
    1127.0 * (1.0 + freq / 700.0).ln()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference_twiddles() -> [(f32, f32); FFT_SIZE / 2] {
        std::array::from_fn(|k| {
            let angle = -2.0 * PI * k as f32 / FFT_SIZE as f32;
            (angle.cos(), angle.sin())
        })
    }

    // The original strided implementation is the numerical reference.
    fn reference_fft(
        re: &mut [f32; FFT_SIZE],
        im: &mut [f32; FFT_SIZE],
        twiddles: &[(f32, f32); FFT_SIZE / 2],
    ) {
        let mut m = 2;
        while m <= FFT_SIZE {
            let half_m = m / 2;
            let step = FFT_SIZE / m;

            for j in 0..half_m {
                let (w_re, w_im) = twiddles[j * step];
                let mut k = 0;
                while k < FFT_SIZE {
                    let u_re = re[k + j];
                    let u_im = im[k + j];
                    let v_re = re[k + j + half_m];
                    let v_im = im[k + j + half_m];

                    let t_re = w_re * v_re - w_im * v_im;
                    let t_im = w_re * v_im + w_im * v_re;

                    re[k + j] = u_re + t_re;
                    im[k + j] = u_im + t_im;
                    re[k + j + half_m] = u_re - t_re;
                    im[k + j + half_m] = u_im - t_im;

                    k += m;
                }
            }
            m *= 2;
        }
    }

    fn fixture() -> Vec<f32> {
        let mut seed = 7u32;
        (0..SAMPLE_RATE * 3)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed as i32) as f32 / i32::MAX as f32
            })
            .collect()
    }

    #[test]
    fn contiguous_fft_preserves_every_log_mel_bit() {
        let extractor = FbankExtractor::new();
        let twiddles = reference_twiddles();
        let samples = fixture();
        let silence = [0.0; FRAME_LENGTH_SAMPLES];
        let mut impulse = silence;
        impulse[231] = 1.0;
        for window in samples
            .windows(FRAME_LENGTH_SAMPLES)
            .step_by(FRAME_SHIFT_SAMPLES)
            .chain([&silence[..], &impulse[..]])
        {
            let original =
                extractor.frame_with_fft(window, |re, im| reference_fft(re, im, &twiddles));
            assert_eq!(
                original.map(f32::to_bits),
                extractor.extract_frame(window).map(f32::to_bits)
            );
        }
    }

    #[test]
    #[ignore = "manual strided vs contiguous FFT measurement over complete log-mel frames"]
    fn measure_fbank_frames() {
        use std::{hint::black_box, time::Instant};
        let extractor = FbankExtractor::new();
        let twiddles = reference_twiddles();
        let samples = fixture();
        let measure = |reference: bool| {
            let start = Instant::now();
            for _ in 0..64 {
                for window in samples
                    .windows(FRAME_LENGTH_SAMPLES)
                    .step_by(FRAME_SHIFT_SAMPLES)
                {
                    let feats = if reference {
                        extractor.frame_with_fft(black_box(window), |re, im| {
                            reference_fft(re, im, &twiddles)
                        })
                    } else {
                        extractor.extract_frame(black_box(window))
                    };
                    black_box(feats);
                }
            }
            start.elapsed()
        };
        println!(
            "fbank frames={} strided={:?} contiguous={:?}",
            samples
                .windows(FRAME_LENGTH_SAMPLES)
                .step_by(FRAME_SHIFT_SAMPLES)
                .count()
                * 64,
            measure(true),
            measure(false)
        );
    }

    // Separate, materialized reference for the original batch frontend.
    fn reference_features(
        frames: &[[f32; NUM_MEL_BINS]],
        cmvn: &CmvnParams,
        stride: usize,
    ) -> Vec<[f32; 400]> {
        let mut normalized = frames.to_vec();
        for frame in &mut normalized {
            cmvn.apply(frame);
        }
        (0..frames.len())
            .step_by(stride)
            .map(|center| {
                let mut stacked = [0.0; 400];
                for offset in 0..5 {
                    let index = (center + offset).saturating_sub(2).min(frames.len() - 1);
                    stacked[offset * NUM_MEL_BINS..(offset + 1) * NUM_MEL_BINS]
                        .copy_from_slice(&normalized[index]);
                }
                stacked
            })
            .collect()
    }

    #[test]
    fn rolling_features_match_materialized_bits_for_short_tails_and_strides() {
        let extractor = FbankExtractor::new();
        let cmvn = CmvnParams::default();
        let samples = fixture();
        for len in [0, 399, 400, 559, 560, 720, 880, 1040, 1200, samples.len()] {
            let samples = &samples[..len];
            let frames = extractor.extract_all(samples);
            for stride in [1, 2, 3, 5, 8] {
                let expected = reference_features(&frames, &cmvn, stride);
                let actual = if stride == 1 {
                    extractor.fsmn_features(samples, &cmvn)
                } else {
                    apply_lfr_and_cmvn(&frames, &cmvn, 5, stride)
                };
                assert_eq!(actual.len(), expected.len());
                for (a, b) in actual.iter().zip(&expected) {
                    assert_eq!(a.map(f32::to_bits), b.map(f32::to_bits));
                }
            }
        }
    }

    #[test]
    #[ignore = "manual comparison of materialized vs rolling FSMN feature preparation"]
    fn measure_fsmn_features() {
        use std::{hint::black_box, time::Instant};
        let extractor = FbankExtractor::new();
        let cmvn = CmvnParams::default();
        let samples = fixture().repeat(60);
        let count = extractor.frames(&samples).len();
        for rolling in [false, true, true, false] {
            let start = Instant::now();
            let features = if rolling {
                extractor.fsmn_features(&samples, &cmvn)
            } else {
                reference_features(&extractor.extract_all(&samples), &cmvn, 1)
            };
            let elapsed = start.elapsed();
            assert_eq!(black_box(&features).len(), count);
            let context_bytes =
                if rolling { 5 } else { 2 * count } * size_of::<[f32; NUM_MEL_BINS]>();
            println!(
                "rolling={rolling} frames={count} context_bytes={context_bytes} elapsed={elapsed:?}"
            );
        }
    }

    #[test]
    fn extractor_initializes_with_valid_filters() {
        let extractor = FbankExtractor::new();
        assert!(std::ptr::eq(extractor.tables, FbankExtractor::new().tables));
        assert_eq!(extractor.tables.filters.len(), NUM_MEL_BINS);
        for filter in &extractor.tables.filters {
            assert!(!filter.weights.is_empty());
            assert!(filter.offset <= FFT_SIZE / 2);
        }
    }

    #[test]
    fn silence_frame_produces_finite_low_energies() {
        let extractor = FbankExtractor::new();
        let silence = [0.0f32; FRAME_LENGTH_SAMPLES];
        let frame = extractor.extract_frame(&silence);

        for &val in &frame {
            assert!(val.is_finite());
            // Since energy is floored to f32::EPSILON, ln(f32::EPSILON) is ~ -15.9
            assert!(val <= -15.0);
        }
    }

    #[test]
    fn sine_wave_energy_peaks_near_center_frequency() {
        let extractor = FbankExtractor::new();
        // 440 Hz sine wave @ 16kHz
        let mut samples = [0.0f32; FRAME_LENGTH_SAMPLES];
        for (i, s) in samples.iter_mut().enumerate() {
            *s = (2.0 * PI * 440.0 * (i as f32 / SAMPLE_RATE as f32)).sin();
        }

        let frame = extractor.extract_frame(&samples);
        // Find peak mel bin
        let (peak_bin, &peak_val) = frame
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
            .unwrap();

        // 440 Hz maps to mel bin ~15-20
        assert!((13..=16).contains(&peak_bin), "Peak bin was {peak_bin}");
        assert!(peak_val > 0.0, "Peak value should be positive");
    }

    #[test]
    fn extract_all_produces_expected_frame_count() {
        let extractor = FbankExtractor::new();
        // 16000 samples = 1.0 second = (16000 - 400) / 160 + 1 = 98 frames
        let samples = vec![0.0f32; 16_000];
        let frames = extractor.extract_all(&samples);
        assert_eq!(frames.len(), 98);
    }

    #[test]
    fn cmvn_normalization_applies_shift_and_rescale() {
        let cmvn = CmvnParams::default();
        let mut feat = [0.0f32; 80];
        cmvn.apply(&mut feat);

        for i in 0..80 {
            let expected = FSMN_CMVN_SHIFTS[i] * FSMN_CMVN_RESCALES[i];
            assert!((feat[i] - expected).abs() < 1e-6);
        }
    }

    #[test]
    fn lfr_splicing_matches_shape_and_padding() {
        // Construct 4 synthetic frames where frame k has all values equal to k as f32
        let mut frames = Vec::new();
        for k in 0..4 {
            frames.push([k as f32; NUM_MEL_BINS]);
        }
        let identity_cmvn = CmvnParams {
            shifts: [0.0; NUM_MEL_BINS],
            rescales: [1.0; NUM_MEL_BINS],
        };

        let lfr = apply_lfr_and_cmvn(&frames, &identity_cmvn, 5, 1);
        assert_eq!(lfr.len(), 4);
        assert_eq!(lfr[0].len(), 400);

        // Frame 0: left_pad=2, indices are [0, 0, 0, 1, 2]
        assert_eq!(lfr[0][0], 0.0);
        assert_eq!(lfr[0][80], 0.0);
        assert_eq!(lfr[0][160], 0.0);
        assert_eq!(lfr[0][240], 1.0);
        assert_eq!(lfr[0][320], 2.0);

        // Frame 1: indices are [0, 0, 1, 2, 3]
        assert_eq!(lfr[1][0], 0.0);
        assert_eq!(lfr[1][80], 0.0);
        assert_eq!(lfr[1][160], 1.0);
        assert_eq!(lfr[1][240], 2.0);
        assert_eq!(lfr[1][320], 3.0);

        // Frame 3 (last): clamped indices are [1, 2, 3, 3, 3]
        assert_eq!(lfr[3][0], 1.0);
        assert_eq!(lfr[3][80], 2.0);
        assert_eq!(lfr[3][160], 3.0);
        assert_eq!(lfr[3][240], 3.0);
        assert_eq!(lfr[3][320], 3.0);
    }

    #[test]
    fn parse_kaldi_vector_valid_and_invalid() {
        let mut valid_str = String::from("<AddShift> [\n");
        for _ in 0..80 {
            valid_str.push_str(" 1.5");
        }
        valid_str.push_str(" ]\n<Rescale> [\n");
        for _ in 0..80 {
            valid_str.push_str(" 2.0");
        }
        valid_str.push_str(" ]\n");

        let lines: Vec<&str> = valid_str.lines().collect();
        let (shifts, _) = parse_kaldi_vector_multiline(&lines, 0).expect("parses shifts");
        assert_eq!(shifts.len(), 80);
        assert_eq!(shifts[0], 1.5);

        // Test tag without vector before next tag
        let bad_str = "<AddShift>\n<Rescale> [ 1.0 ]";
        let bad_lines: Vec<&str> = bad_str.lines().collect();
        assert!(parse_kaldi_vector_multiline(&bad_lines, 0).is_err());
    }

    #[test]
    fn parse_kaldi_vector_with_learn_rate_coef_and_400_dim() {
        let mut cmvn_str = String::from("<AddShift> 400 400\n<LearnRateCoef> 0 [\n");
        for _ in 0..400 {
            cmvn_str.push_str(" -3.5");
        }
        cmvn_str.push_str(" ]\n<Rescale> 400 400\n<LearnRateCoef> 0 [\n");
        for _ in 0..400 {
            cmvn_str.push_str(" 0.5");
        }
        cmvn_str.push_str(" ]\n");

        let temp_dir = std::env::temp_dir();
        let file_path = temp_dir.join(format!("test_cmvn_{}.mvn", std::process::id()));
        std::fs::write(&file_path, &cmvn_str).unwrap();

        let loaded =
            CmvnParams::load_am_mvn(&file_path).expect("must parse 400-dim with learn rate coef");
        let _ = std::fs::remove_file(&file_path);

        assert_eq!(loaded.shifts.len(), 80);
        assert_eq!(loaded.rescales.len(), 80);
        assert!((loaded.shifts[0] - (-3.5)).abs() < 1e-5);
        assert!((loaded.rescales[0] - 0.5).abs() < 1e-5);
    }

    #[test]
    fn povey_window_properties_and_frame_extraction() {
        let povey = FbankExtractor::new_povey();
        let hamming = FbankExtractor::new();
        assert_eq!(povey.tables.window[0], 0.0);
        assert_eq!(povey.tables.window[FRAME_LENGTH_SAMPLES - 1], 0.0);
        let mid = FRAME_LENGTH_SAMPLES / 2;
        assert!((povey.tables.window[mid] - 1.0).abs() < 1e-3);
        assert!(
            (povey.tables.window[1] - povey.tables.window[FRAME_LENGTH_SAMPLES - 2]).abs() < 1e-6
        );
        assert!((povey.tables.window[0] - hamming.tables.window[0]).abs() > 0.05);

        let sine: Vec<f32> = (0..FRAME_LENGTH_SAMPLES)
            .map(|i| 0.2 * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 16_000.0).sin())
            .collect();
        let feat = povey.extract_frame(&sine);
        assert_eq!(feat.len(), NUM_MEL_BINS);
        assert!(feat.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn firered_cmvn_json_validates_schema_and_values() {
        let means = vec![1.0; NUM_MEL_BINS];
        let inv_stddevs = vec![0.5; NUM_MEL_BINS];
        let valid = serde_json::json!({
            "dim": NUM_MEL_BINS,
            "means": means,
            "inv_stddevs": inv_stddevs,
        })
        .to_string();
        let cmvn = CmvnParams::from_firered_json_str(&valid, Path::new("cmvn.json")).unwrap();
        assert!((cmvn.shifts[0] - (-1.0)).abs() < 1e-6);
        assert!((cmvn.rescales[0] - 0.5).abs() < 1e-6);

        let mut bad_inv = vec![0.5; NUM_MEL_BINS];
        bad_inv[3] = -0.1;
        for bad in [
            "not-json".to_string(),
            serde_json::json!({ "dim": 40, "means": means, "inv_stddevs": inv_stddevs })
                .to_string(),
            serde_json::json!({ "means": [1.0], "inv_stddevs": inv_stddevs }).to_string(),
            serde_json::json!({ "means": means, "inv_stddevs": bad_inv }).to_string(),
            serde_json::json!({ "means": means }).to_string(),
        ] {
            assert!(
                CmvnParams::from_firered_json_str(&bad, Path::new("cmvn.json")).is_err(),
                "expected error for {bad}"
            );
        }
    }

    #[test]
    fn extract_frame_propagates_nan_instead_of_masking_as_floor() {
        let povey = FbankExtractor::new_povey();
        let mut samples = vec![0.0f32; FRAME_LENGTH_SAMPLES];
        samples[10] = f32::NAN;
        let feat = povey.extract_frame(&samples);
        assert!(feat.iter().all(|v| v.is_nan()));
    }

    #[test]
    fn extract_frame_propagates_inf_on_power_overflow() {
        let povey = FbankExtractor::new_povey();
        let samples: Vec<f32> = (0..FRAME_LENGTH_SAMPLES)
            .map(|i| if i % 2 == 0 { 1e20f32 } else { -1e20f32 })
            .collect();
        let feat = povey.extract_frame(&samples);
        assert!(feat.iter().any(|v| v.is_infinite() && v.is_sign_positive()));
    }
}
