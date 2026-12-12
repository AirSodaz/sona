//! ONNX Neural Machine Translation (NMT) provider for Sona.

mod adapter;
mod decoder;
mod decoding;
mod incremental;
pub mod model;
mod projection;
pub mod tokenizer;

pub use adapter::OnnxNmtAdapter;
pub use model::{OnnxNmtModel, should_try_onnx_cuda};
pub use tokenizer::{
    PieceEntry, SentencePieceTokenizer, TokenizerError, decode_sentencepiece_text,
};
