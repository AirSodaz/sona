//! Split the verified Marian decoder into a source-only graph and a one-token step.
//! Graphs are built in memory; neither the model files nor the encoder are modified.

use onnx_rs::ast::{
    Attribute, AttributeType, DataType, Dimension, Graph, Model, Node, OpType, TensorProto,
    TensorShape, TensorShapeDimension, TensorTypeProto, TypeProto, TypeValue, ValueInfo,
};
use std::collections::HashSet;

pub(super) const KV_COUNT: usize = 6 * 2;

// Both graphs are topologically ordered. Walking backwards also drops the original
// position range and the weights that now belong exclusively to the other graph.
fn prune(graph: &mut Graph<'_>) {
    let mut needed: HashSet<_> = graph.output.iter().map(|o| o.name).collect();
    graph.node.reverse();
    graph.node.retain(|node| {
        let keep = node.output.iter().any(|name| needed.contains(name));
        if keep {
            needed.extend(node.input.iter().copied());
        }
        keep
    });
    graph.node.reverse();
    graph
        .initializer
        .retain(|init| needed.contains(init.name()));
    graph.input.retain(|input| needed.contains(input.name));
    graph.value_info.clear(); // intermediate lengths now differ from the full-prefix export
}

fn indices(name: &'static str, length: Dimension<'static>) -> ValueInfo<'static> {
    ValueInfo {
        name,
        r#type: Some(TypeProto {
            value: Some(TypeValue::Tensor(TensorTypeProto {
                elem_type: DataType::Int64,
                shape: Some(TensorShape {
                    dim: vec![TensorShapeDimension {
                        value: length,
                        ..Default::default()
                    }],
                }),
            })),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn dims<'a, 'b>(value: &'b mut ValueInfo<'a>) -> Option<&'b mut [TensorShapeDimension<'a>]> {
    let TypeValue::Tensor(tensor) = value.r#type.as_mut()?.value.as_mut()? else {
        return None;
    };
    Some(&mut tensor.shape.as_mut()?.dim)
}

pub(super) fn split_decoder(bytes: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let past: Vec<_> = (0..KV_COUNT).map(|i| format!("past_{i}")).collect();
    let reordered: Vec<_> = (0..KV_COUNT).map(|i| format!("selected_{i}")).collect();
    let mut model = onnx_rs::parse(bytes).ok()?;
    let graph = model.graph.as_mut()?;
    // Source K/V reshapes originally read the decoder's batch dimension. Copy
    // it from their own projection instead, so the source runs once at batch 1.
    for node in &mut graph.node {
        if node.name.ends_with("/encoder_attn/Reshape")
            || node.name.ends_with("/encoder_attn/Reshape_1")
        {
            *node.input.get_mut(1)? = "source_shape";
        }
    }
    graph.initializer.push(TensorProto::from_i64(
        "source_shape",
        vec![4],
        vec![0, -1, 8, 64],
    ));
    let mut source = graph.clone();
    source.output.retain(|o| o.name.contains(".encoder."));
    prune(&mut source);
    if source.output.len() != KV_COUNT
        || source.input.len() != 1
        || source.input[0].name != "encoder_hidden_states"
    {
        return None;
    }
    // Cut the source graph at its outputs. The order here is also the session
    // input contract: mask, ids, source K/V, position, parents, past K/V.
    let cut: HashSet<_> = source.output.iter().map(|o| o.name).collect();
    graph
        .node
        .retain(|n| !n.output.iter().any(|name| cut.contains(name)));
    graph.output.retain(|o| !cut.contains(o.name));
    graph.input.retain(|i| i.name != "encoder_hidden_states");
    if graph
        .input
        .iter()
        .map(|i| i.name)
        .ne(["encoder_attention_mask", "input_ids"])
        || graph.output.len() != 1 + KV_COUNT
        || graph.output[0].name != "logits"
    {
        return None;
    }
    dims(&mut graph.input[1])?.get_mut(1)?.value = Dimension::Value(1);
    dims(&mut graph.output[0])?.get_mut(1)?.value = Dimension::Value(1);
    graph.input.extend(source.output.iter().cloned());
    graph.input.push(indices("position", Dimension::Value(1)));
    graph
        .input
        .push(indices("parents", Dimension::Param("batch_size")));
    let position = graph
        .node
        .iter_mut()
        .find(|n| n.name == "/model/decoder/embed_positions/Gather")?;
    *position.input.get_mut(1)? = "position";

    for (i, output) in graph.output[1..].iter_mut().enumerate() {
        dims(output)?.get_mut(2)?.value = Dimension::Param("total_length");
        let mut input = output.clone();
        input.name = &past[i];
        dims(&mut input)?.get_mut(0)?.value = Dimension::Param("past_batch");
        dims(&mut input)?.get_mut(2)?.value = Dimension::Param("past_length");
        graph.input.push(input);
        append_past(&mut graph.node, output.name, &past[i], &reordered[i])?;
    }
    prune(graph);
    if graph.input.len() != 4 + 2 * KV_COUNT {
        return None;
    }
    let source = Model {
        ir_version: model.ir_version,
        opset_import: model.opset_import.clone(),
        graph: Some(source),
        ..Default::default()
    };
    Some((onnx_rs::encode(&source), onnx_rs::encode(&model)))
}

// Reuse the original present name so downstream attention and the next step
// both read the complete history, not just the new projection.
fn append_past<'a>(
    nodes: &mut Vec<Node<'a>>,
    present: &'a str,
    past: &'a str,
    selected: &'a str,
) -> Option<()> {
    let idx = nodes
        .iter()
        .position(|n| n.op_type == OpType::Transpose && n.output == [present])?;
    let current = nodes[idx].name;
    nodes[idx].output[0] = current;
    // Parents may repeat, change order or shrink. Gather across beams first,
    // then append the current token along the time axis [batch, 8, time, 64].
    nodes.insert(
        idx + 1,
        Node {
            op_type: OpType::Gather,
            input: vec![past, "parents"],
            output: vec![selected],
            ..Default::default()
        },
    );
    nodes.insert(
        idx + 2,
        Node {
            op_type: OpType::Concat,
            input: vec![selected, current],
            output: vec![present],
            attribute: vec![Attribute {
                name: "axis",
                r#type: AttributeType::Int,
                i: 2,
                ..Default::default()
            }],
            ..Default::default()
        },
    );
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_attention_selects_parents_before_appending_along_time() {
        let mut nodes = vec![
            Node {
                name: "current",
                op_type: OpType::Transpose,
                input: vec!["projection"],
                output: vec!["present"],
                ..Default::default()
            },
            Node {
                op_type: OpType::Reshape,
                input: vec!["present", "shape"],
                ..Default::default()
            },
        ];
        append_past(&mut nodes, "present", "past", "selected").unwrap();
        assert_eq!(nodes[0].output, ["current"]);
        assert_eq!(nodes[1].op_type, OpType::Gather);
        assert_eq!(nodes[1].input, ["past", "parents"]);
        assert_eq!(nodes[1].output, ["selected"]);
        assert_eq!(nodes[2].op_type, OpType::Concat);
        assert_eq!(nodes[2].input, ["selected", "current"]);
        assert_eq!(nodes[2].attribute[0].i, 2);
        assert_eq!(nodes[2].output, [nodes[3].input[0]]);
        assert!(append_past(&mut nodes, "missing", "past", "selected").is_none());
    }

    #[test]
    fn source_pruning_preserves_order_and_removes_unrelated_weights() {
        let value = |name| ValueInfo {
            name,
            ..Default::default()
        };
        let mut graph = Graph {
            input: vec![value("hidden"), value("ids")],
            output: vec![value("source")],
            initializer: ["weights", "unused"]
                .map(|name| TensorProto::from_i64(name, vec![1], vec![1]))
                .to_vec(),
            node: vec![
                Node {
                    input: vec!["hidden", "weights"],
                    output: vec!["projection"],
                    ..Default::default()
                },
                Node {
                    input: vec!["ids", "unused"],
                    output: vec!["positions"],
                    ..Default::default()
                },
                Node {
                    input: vec!["projection"],
                    output: vec!["source"],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        prune(&mut graph);
        assert_eq!(graph.input, [value("hidden")]);
        assert_eq!(graph.node.len(), 2);
        assert_eq!(graph.node[0].output, ["projection"]);
        assert_eq!(graph.node[1].output, ["source"]);
        assert_eq!(graph.initializer.len(), 1);
        assert_eq!(graph.initializer[0].name(), "weights");
        assert!(split_decoder(&[]).is_none());
    }
}
