//! Transcript punctuation behind the Core `PunctuationEnginePort`.
//!
//! The crate ships every built-in punctuation engine and is composed by hosts
//! through [`built_in_engines`] so any local ASR adapter can add punctuation
//! without depending on sherpa-onnx itself.

mod cnn_bilstm;
mod ct_transformer;
mod firered_punc;
mod ort_runtime;
mod punct_cap_seg;
mod sentencepiece;
mod shared;
mod wordpiece;

pub use cnn_bilstm::CnnBiLstmEngine;
pub use ct_transformer::CtTransformerEngine;
pub use firered_punc::FireRedPuncOnnxEngine;
pub use punct_cap_seg::PunctCapSegOnnxEngine;
pub use shared::resolve_model_onnx_path;

use sona_core::ports::punctuation::PunctuationEngineSet;
use std::sync::Arc;

/// Every built-in punctuation engine, in dispatch order.
pub fn built_in_engines() -> PunctuationEngineSet {
    PunctuationEngineSet::empty()
        .register(Arc::new(FireRedPuncOnnxEngine))
        .register(Arc::new(PunctCapSegOnnxEngine))
        .register(Arc::new(CnnBiLstmEngine))
        .register(Arc::new(CtTransformerEngine))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sona_core::ports::punctuation::PunctuationEngineKind;
    use std::fs;

    #[test]
    fn built_in_engines_dispatch_order() {
        let engines = built_in_engines();

        let root = std::env::temp_dir().join(format!("sona-dispatch-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();

        // Dir with only onnx resolves to CtTransformer fallback
        let onnx_path = root.join("model.onnx");
        fs::write(&onnx_path, b"dummy onnx").unwrap();
        let engine = engines.resolve(Some(&root)).expect("engine found");
        assert_eq!(
            engine.engine_kind(),
            PunctuationEngineKind::CtTransformerOnnx
        );

        // Dir with onnx + bpe.vocab resolves to CnnBiLstm
        let vocab_path = root.join("bpe.vocab");
        fs::write(&vocab_path, b"dummy vocab").unwrap();
        let engine = engines.resolve(Some(&root)).expect("engine found");
        assert_eq!(engine.engine_kind(), PunctuationEngineKind::CnnBiLstmOnnx);

        // Dir with PunctCapSeg config.yaml + *.model resolves to PunctCapSeg
        let pcs_dir = root.join("pcs");
        fs::create_dir_all(&pcs_dir).unwrap();
        fs::write(pcs_dir.join("model.onnx"), b"dummy").unwrap();
        fs::write(pcs_dir.join("sp.model"), b"dummy").unwrap();
        fs::write(
            pcs_dir.join("config.yaml"),
            "max_length: 128\npre_labels: [\"<NULL>\"]\npost_labels: [\"<NULL>\", \".\"]\n",
        )
        .unwrap();
        let engine = engines.resolve(Some(&pcs_dir)).expect("pcs engine found");
        assert_eq!(engine.engine_kind(), PunctuationEngineKind::PunctCapSegOnnx);

        // Dir with FireRedPunc tokenizer.json + out_dict resolves to FireRedPunc
        let fr_dir = root.join("firered");
        fs::create_dir_all(&fr_dir).unwrap();
        fs::write(fr_dir.join("punc.q8w.onnx"), b"dummy").unwrap();
        fs::write(fr_dir.join("tokenizer.json"), b"{}").unwrap();
        fs::write(fr_dir.join("out_dict"), b"<space> 0\n").unwrap();
        let engine = engines
            .resolve(Some(&fr_dir))
            .expect("firered engine found");
        assert_eq!(engine.engine_kind(), PunctuationEngineKind::FireRedPuncOnnx);

        let _ = fs::remove_dir_all(&root);
    }
}
