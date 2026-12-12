//! Project only the last decoder state into the vocabulary for verified Opus-MT exports.

use onnx_rs::ast::{Attribute, AttributeType, Dimension, Node, OpType, TensorProto, TypeValue};
use sha2::{Digest, Sha256};
use std::path::Path;

// A new export must be checked for equivalent logits and translations before opting it in.
const EN_ZH_SIZE: u64 = 235_591_974;
const EN_ZH_SHA256: &str = "aecdf193206d433ef3725ac4ce2104058f0a3550066a8747da14e7fc69d48cc2";

pub(super) fn verified_decoder(path: &Path) -> Option<Vec<u8>> {
    if path.metadata().ok()?.len() != EN_ZH_SIZE {
        return None;
    }
    // Verify the exact bytes we parse. Other exports (including FP16) may round
    // differently when the projection's matrix dimensions change.
    let bytes = std::fs::read(path).ok()?;
    if hex::encode(Sha256::digest(&bytes)) != EN_ZH_SHA256 {
        return None;
    }
    Some(bytes)
}

pub(super) fn rewrite_projection(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut model = onnx_rs::parse(bytes).ok()?;
    let graph = model.graph.as_mut()?;
    let index = graph
        .node
        .iter()
        .position(|node| node.name == "/lm_head/MatMul" && node.op_type == OpType::MatMul)?;
    let head = &mut graph.node[index];
    let hidden = *head.input.first()?;
    let projected = *head.output.first()?;
    head.input[0] = "sona_last_hidden";
    // A vector index preserves rank: [batch, target_len, hidden] -> [batch, 1, hidden].
    graph
        .initializer
        .push(TensorProto::from_i64("sona_last_index", vec![1], vec![-1]));
    graph.node.insert(
        index,
        Node {
            op_type: OpType::Gather,
            input: vec![hidden, "sona_last_index"],
            output: vec!["sona_last_hidden"],
            attribute: vec![Attribute {
                name: "axis",
                r#type: AttributeType::Int,
                i: 1,
                ..Default::default()
            }],
            ..Default::default()
        },
    );
    for info in graph.value_info.iter_mut().chain(&mut graph.output) {
        if info.name == projected || info.name == "logits" {
            let TypeValue::Tensor(tensor) = info.r#type.as_mut()?.value.as_mut()? else {
                return None;
            };
            tensor.shape.as_mut()?.dim.get_mut(1)?.value = Dimension::Value(1);
        }
    }
    Some(onnx_rs::encode(&model))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_allowlist_matches_the_verified_preset() {
        let preset = sona_core::models::preset_models::find_preset_model("opus-mt-en-zh").unwrap();
        let decoder = preset
            .artifacts
            .iter()
            .find(|a| a.filename == "decoder_model.onnx")
            .unwrap();
        assert_eq!(decoder.size_bytes, Some(EN_ZH_SIZE));
        assert_eq!(decoder.sha256.as_deref(), Some(EN_ZH_SHA256));
    }

    #[test]
    fn projection_gathers_before_matmul_and_keeps_the_bias_and_batch_dimension() {
        use onnx_rs::ast::*;
        let value = |name| ValueInfo {
            name,
            r#type: Some(TypeProto {
                value: Some(TypeValue::Tensor(TensorTypeProto {
                    elem_type: DataType::Float,
                    shape: Some(TensorShape {
                        dim: [
                            Dimension::Param("batch"),
                            Dimension::Param("target"),
                            Dimension::Value(5),
                        ]
                        .map(|value| TensorShapeDimension {
                            value,
                            ..Default::default()
                        })
                        .to_vec(),
                    }),
                })),
                ..Default::default()
            }),
            ..Default::default()
        };
        let graph = Graph {
            node: vec![
                Node {
                    name: "/lm_head/MatMul",
                    op_type: OpType::MatMul,
                    input: vec!["hidden", "weight"],
                    output: vec!["projected"],
                    ..Default::default()
                },
                Node {
                    op_type: OpType::Add,
                    input: vec!["projected", "bias"],
                    output: vec!["logits"],
                    ..Default::default()
                },
            ],
            value_info: vec![value("hidden"), value("projected"), value("logits")],
            output: vec![value("logits")],
            ..Default::default()
        };
        let original = onnx_rs::encode(&Model {
            graph: Some(graph.clone()),
            ..Default::default()
        });
        let bytes = rewrite_projection(&original).unwrap();
        let result = onnx_rs::parse(&bytes).unwrap().graph.unwrap();
        assert_eq!(result.node.len(), 3);
        let gather = &result.node[0];
        assert_eq!(gather.op_type, OpType::Gather);
        assert_eq!(gather.input, ["hidden", result.initializer[0].name()]);
        assert_eq!(gather.attribute[0].name, "axis");
        assert_eq!(gather.attribute[0].i, 1);
        assert_eq!(result.initializer[0].dims(), [1]);
        assert_eq!(result.initializer[0].as_i64().unwrap().as_ref(), [-1]);
        assert_eq!(result.node[1].input, [gather.output[0], "weight"]);
        assert_eq!(result.node[2], graph.node[1]);
        assert_eq!(result.value_info[0], graph.value_info[0]);
        for info in result.value_info[1..].iter().chain(&result.output) {
            let Some(TypeValue::Tensor(tensor)) = &info.r#type.as_ref().unwrap().value else {
                panic!("missing tensor");
            };
            assert_eq!(
                tensor
                    .shape
                    .as_ref()
                    .unwrap()
                    .dim
                    .iter()
                    .map(|dim| &dim.value)
                    .collect::<Vec<_>>(),
                [
                    &Dimension::Param("batch"),
                    &Dimension::Value(1),
                    &Dimension::Value(5)
                ]
            );
        }
        assert!(rewrite_projection(&[]).is_none());
    }

    #[test]
    #[ignore = "compare all last-step scores with the original CPU decoder using SONA_NMT_BENCH_MODEL_DIR"]
    fn compare_last_step_projection() {
        use ort::{session::Session, value::Tensor};
        use std::time::Instant;

        crate::model::ensure_ort_initialized().unwrap();
        let dir = std::env::var_os("SONA_NMT_BENCH_MODEL_DIR")
            .expect("Set SONA_NMT_BENCH_MODEL_DIR to the verified Opus-MT en-zh preset");
        let path = Path::new(&dir).join("decoder_model.onnx");
        let mut builder = Session::builder()
            .unwrap()
            .with_optimization_level(ort::session::builder::GraphOptimizationLevel::Level3)
            .unwrap()
            .with_intra_threads(2)
            .unwrap();
        let start = Instant::now();
        let bytes = verified_decoder(&path)
            .and_then(|bytes| rewrite_projection(&bytes))
            .expect("expected a verified decoder");
        let rewrite = start.elapsed();
        let mut edited = builder.commit_from_memory(&bytes).unwrap();
        drop(bytes);
        let optimized_load = start.elapsed();
        let start = Instant::now();
        let mut stock = builder.commit_from_file(&path).unwrap();
        println!(
            "projection rewrite={rewrite:?} optimized_load={optimized_load:?} original_load={:?}",
            start.elapsed()
        );
        for (batch, target_len) in [(1, 1), (1, 11), (4, 11), (4, 128)] {
            let ids = Tensor::from_array((
                [batch, target_len],
                (0..batch * target_len)
                    .map(|i| (i * 31 % 1234) as i64)
                    .collect::<Vec<_>>(),
            ))
            .unwrap();
            let mask = Tensor::from_array(([batch, 32], vec![1i64; batch * 32])).unwrap();
            let hid = Tensor::from_array((
                [batch, 32, 512],
                (0..batch * 32 * 512)
                    .map(|i| (i as f32).sin())
                    .collect::<Vec<_>>(),
            ))
            .unwrap();
            let run = |session: &mut Session, steps: usize| {
                let out = session
                    .run(ort::inputs![
                        "input_ids" => ids.view(),
                        "encoder_attention_mask" => mask.view(),
                        "encoder_hidden_states" => hid.view(),
                    ])
                    .unwrap();
                let (shape, data) = out["logits"].try_extract_tensor::<f32>().unwrap();
                assert_eq!(&shape[..], &[batch as i64, steps as i64, 65_001]);
                crate::decoding::last_step_rows(data, steps, 65_001, batch)
                    .unwrap()
                    .flatten()
                    .copied()
                    .collect::<Vec<_>>()
            };
            let expected = run(&mut stock, target_len);
            let actual = run(&mut edited, 1);
            for (i, (a, b)) in actual.iter().zip(&expected).enumerate() {
                assert_eq!(
                    a.to_bits(),
                    b.to_bits(),
                    "batch={batch} target_len={target_len} index={i}"
                );
            }
        }
    }
}
