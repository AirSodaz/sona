//! Decoder sessions are shared. Each translation owns its source and beam state.

use crate::incremental::{KV_COUNT, split_decoder};
use crate::projection::{rewrite_projection, verified_decoder};
use ort::session::{Session, SessionInputValue, builder::SessionBuilder};
use ort::value::{DynValue, Tensor};
use sona_core::ports::translation::TranslationPortError as Error;
use std::{path::Path, sync::Mutex};

pub(super) struct BeamHypothesis {
    pub(super) tokens: Vec<i64>,
    pub(super) score: f32,
    pub(super) parent: usize,
}

pub(super) struct Decoder {
    step: Mutex<Session>,
    source: Option<Mutex<Session>>,
}

impl Decoder {
    pub(super) fn full_prefix(step: Session) -> Self {
        Self {
            step: Mutex::new(step),
            source: None,
        }
    }

    pub(super) fn cpu(mut builder: SessionBuilder, path: &Path) -> Result<Self, Error> {
        if let Some((source, step)) = verified_decoder(path).and_then(|bytes| split_decoder(&bytes))
        {
            match Self::incremental(builder.clone(), &source, &step) {
                Ok(decoder) => {
                    log::debug!("[onnx-nmt] Using incremental CPU decoder");
                    return Ok(decoder);
                }
                Err(err) => log::warn!("[onnx-nmt] Incremental decoder unavailable: {err}"),
            }
            // Only re-read on a failed build. Keeping the original export alive
            // during ORT initialization would retain another 225 MiB of weights.
            drop((source, step));
            if let Some(bytes) = verified_decoder(path).and_then(|bytes| rewrite_projection(&bytes))
            {
                match builder.clone().commit_from_memory(&bytes) {
                    Ok(session) => return Ok(Self::full_prefix(session)),
                    Err(err) => log::warn!("[onnx-nmt] Last-step projection unavailable: {err}"),
                }
            }
        }
        builder
            .commit_from_file(path)
            .map(Self::full_prefix)
            .map_err(Error::engine_failed)
    }

    fn incremental(
        mut builder: SessionBuilder,
        source: &[u8],
        step: &[u8],
    ) -> Result<Self, String> {
        // A source projection runs only once, so avoid a third ORT worker pool.
        let source = builder
            .clone()
            .with_intra_threads(1)
            .map_err(|e| e.to_string())?
            .commit_from_memory(source)
            .map_err(|e| e.to_string())?;
        let step = builder
            .commit_from_memory(step)
            .map_err(|e| e.to_string())?;
        Ok(Self {
            step: Mutex::new(step),
            source: Some(Mutex::new(source)),
        })
    }

    pub(super) fn is_incremental(&self) -> bool {
        self.source.is_some()
    }

    pub(super) fn start(&self, hidden: DynValue, seq_len: usize) -> Result<DecodeState<'_>, Error> {
        let (shape, _) = hidden
            .try_extract_tensor::<f32>()
            .map_err(Error::inference_failed)?;
        if shape.len() != 3 || shape[0] != 1 || shape[1] != seq_len as i64 {
            return Err(Error::inference_failed(
                "Invalid encoder hidden state shape",
            ));
        }
        let source = if let Some(session) = &self.source {
            let mut session = session.lock().unwrap_or_else(|e| e.into_inner());
            session
                .run(ort::inputs![hidden])
                .map_err(Error::inference_failed)?
                .into_iter()
                .map(|(_, value)| value)
                .collect()
        } else {
            vec![hidden]
        };
        Ok(DecodeState {
            decoder: self,
            source,
            seq_len,
            expanded: Vec::new(),
            mask: attention_mask(1, seq_len)?,
            batch: 1,
            past: Vec::new(),
        })
    }
}

pub(super) struct DecodeState<'a> {
    decoder: &'a Decoder,
    source: Vec<DynValue>,
    seq_len: usize,
    expanded: Vec<DynValue>,
    mask: Tensor<i64>,
    batch: usize,
    past: Vec<DynValue>,
}

fn attention_mask(batch: usize, seq_len: usize) -> Result<Tensor<i64>, Error> {
    Tensor::from_array(([batch, seq_len], vec![1i64; batch * seq_len]))
        .map_err(Error::inference_failed)
}

impl DecodeState<'_> {
    // Every live beam attends to the same source, regardless of its ancestry.
    fn resize_source(&mut self, batch: usize) -> Result<(), Error> {
        if self.batch == batch {
            return Ok(());
        }
        self.expanded.clear();
        if batch > 1 {
            for source in &self.source {
                let (shape, data) = source
                    .try_extract_tensor::<f32>()
                    .map_err(Error::inference_failed)?;
                let mut shape = shape.to_vec();
                shape[0] = batch as i64;
                self.expanded.push(
                    Tensor::from_array((shape, data.repeat(batch)))
                        .map_err(Error::inference_failed)?
                        .into_dyn(),
                );
            }
        }
        self.mask = attention_mask(batch, self.seq_len)?;
        self.batch = batch;
        Ok(())
    }

    pub(super) fn run(&mut self, beams: &[BeamHypothesis]) -> Result<DynValue, Error> {
        let batch = beams.len();
        self.resize_source(batch)?;
        let source = if batch == 1 {
            &self.source
        } else {
            &self.expanded
        };
        let length = beams[0].tokens.len();
        let missing = || Error::inference_failed("Decoder missing logits output");
        if !self.decoder.is_incremental() {
            let tokens = beams
                .iter()
                .flat_map(|b| b.tokens.iter().copied())
                .collect::<Vec<_>>();
            let ids =
                Tensor::from_array(([batch, length], tokens)).map_err(Error::inference_failed)?;
            let mut session = self.decoder.step.lock().unwrap_or_else(|e| e.into_inner());
            let mut outputs = session
                .run(ort::inputs![
                    "input_ids" => ids,
                    "encoder_hidden_states" => &source[0],
                    "encoder_attention_mask" => &self.mask,
                ])
                .map_err(Error::inference_failed)?;
            return outputs.remove("logits").ok_or_else(missing);
        }

        let tokens = beams
            .iter()
            .map(|b| b.tokens[length - 1])
            .collect::<Vec<_>>();
        let parents = beams.iter().map(|b| b.parent as i64).collect::<Vec<_>>();
        let ids = Tensor::from_array(([batch, 1], tokens)).map_err(Error::inference_failed)?;
        let position = Tensor::from_array(([1], vec![(length - 1) as i64]))
            .map_err(Error::inference_failed)?;
        let parents = Tensor::from_array(([batch], parents)).map_err(Error::inference_failed)?;
        // Positional inputs follow split_decoder. No cache exists before the pad token.
        let mut inputs = Vec::<SessionInputValue>::with_capacity(4 + KV_COUNT * 2);
        inputs.push((&self.mask).into());
        inputs.push(ids.into());
        inputs.extend(source.iter().map(SessionInputValue::from));
        inputs.push(position.into());
        inputs.push(parents.into());
        let empty;
        if self.past.is_empty() {
            empty = Tensor::from_array(([1, 8, 0, 64], Vec::<f32>::new()))
                .map_err(Error::inference_failed)?;
            inputs.extend((0..KV_COUNT).map(|_| SessionInputValue::from(&empty)));
        } else {
            inputs.extend(self.past.iter().map(SessionInputValue::from));
        }
        let mut session = self.decoder.step.lock().unwrap_or_else(|e| e.into_inner());
        // Consume in graph order, without removing entries from SessionOutputs:
        // logits, then the K/V tensors in precisely the next call's past order.
        let mut outputs = session
            .run(inputs.as_slice())
            .map_err(Error::inference_failed)?
            .into_iter();
        let (_, logits) = outputs
            .next()
            .filter(|(name, _)| *name == "logits")
            .ok_or_else(missing)?;
        drop(inputs);
        self.past = outputs.map(|(_, value)| value).collect();
        Ok(logits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "compare a branching beam trace against the original CPU decoder using SONA_NMT_BENCH_MODEL_DIR"]
    fn compare_incremental_decoder() {
        crate::model::ensure_ort_initialized().unwrap();
        let dir = std::env::var_os("SONA_NMT_BENCH_MODEL_DIR").unwrap();
        let path = Path::new(&dir).join("decoder_model.onnx");
        let mut builder = Session::builder()
            .unwrap()
            .with_optimization_level(ort::session::builder::GraphOptimizationLevel::Level3)
            .unwrap()
            .with_intra_threads(2)
            .unwrap();
        let start = std::time::Instant::now();
        let cached = Decoder::cpu(builder.clone(), &path).unwrap();
        assert!(cached.is_incremental());
        println!("incremental_load={:?}", start.elapsed());
        let stock = Decoder::full_prefix(builder.commit_from_file(&path).unwrap());
        let hidden = || {
            Tensor::from_array((
                [1, 32, 512],
                (0..32 * 512).map(|i| (i as f32).sin()).collect::<Vec<_>>(),
            ))
            .unwrap()
            .into_dyn()
        };
        let mut reference = stock.start(hidden(), 32).unwrap();
        let mut state = cached.start(hidden(), 32).unwrap();
        let mut beams = vec![BeamHypothesis {
            tokens: vec![65000],
            score: 0.,
            parent: 0,
        }];
        for step in 1..=128 {
            let actual = state.run(&beams).unwrap();
            if step <= 8 || [16, 32, 64, 128].contains(&step) {
                let expected = reference.run(&beams).unwrap();
                let (_, values) = expected.try_extract_tensor::<f32>().unwrap();
                let expected = crate::decoding::last_step_rows(values, step, 65001, beams.len())
                    .unwrap()
                    .flatten()
                    .copied()
                    .collect::<Vec<_>>();
                let (shape, actual) = actual.try_extract_tensor::<f32>().unwrap();
                assert_eq!(&shape[..], &[beams.len() as i64, 1, 65001]);
                let max_err = actual
                    .iter()
                    .zip(&expected)
                    .map(|(a, b)| (a - b).abs())
                    .fold(0f32, f32::max);
                println!("step={step} batch={} max_err={max_err}", beams.len());
                assert!(
                    actual
                        .iter()
                        .zip(&expected)
                        .all(|(a, b)| (a - b).abs() < 1e-4)
                );
                for (a, b) in actual
                    .as_chunks::<65001>()
                    .0
                    .iter()
                    .zip(expected.as_chunks::<65001>().0)
                {
                    let ranked_tokens = |row: &[f32]| {
                        let mut scores = Vec::new();
                        crate::decoding::select_top_token_scores(row, 65000, 8, &mut scores);
                        // Selection partitions the top k but does not sort them.
                        scores.sort_by(|a, b| b.1.total_cmp(&a.1));
                        scores.into_iter().map(|(id, _)| id).collect::<Vec<_>>()
                    };
                    assert_eq!(ranked_tokens(a), ranked_tokens(b), "step={step}");
                }
            }
            let parents: &[usize] = match step {
                1 | 2 => &[0],
                3 | 6 => &[0, 0, 0, 0],
                4 => &[3, 1],
                5 => &[1],
                _ => &[1, 3, 3, 0],
            };
            beams = parents
                .iter()
                .enumerate()
                .map(|(idx, &parent)| {
                    let mut tokens = beams[parent].tokens.clone();
                    tokens.push(((step * 31 + idx * 103) % 1234) as i64);
                    BeamHypothesis {
                        tokens,
                        parent,
                        score: 0.,
                    }
                })
                .collect();
        }
    }
}
