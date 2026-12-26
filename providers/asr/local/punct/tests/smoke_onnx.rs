use sona_core::ports::punctuation::PunctuationEngineKind;
use sona_punct::built_in_engines;
use std::path::PathBuf;

fn smoke_model_dir(name: &str) -> Option<PathBuf> {
    let base = std::env::var_os("SONA_SMOKE_MODELS_DIR")?;
    let dir = PathBuf::from(base).join(name);
    dir.is_dir().then_some(dir)
}

#[test]
#[ignore = "requires SONA_SMOKE_MODELS_DIR"]
fn firered_punc_real_model_smoke_test() {
    let dir = smoke_model_dir("firered-punc-q8w").expect(
        "SONA_SMOKE_MODELS_DIR/firered-punc-q8w must exist when running ignored smoke tests",
    );

    let engines = built_in_engines();
    let engine = engines.resolve(Some(&dir)).expect("resolves FireRedPunc");
    assert_eq!(engine.engine_kind(), PunctuationEngineKind::FireRedPuncOnnx);

    let model = engine.load(&dir, 2).expect("loads FireRedPunc ONNX");

    let zh = model
        .punctuate("今天天气真不错我们一起去公园散步吧你觉得怎么样")
        .expect("punctuates zh");
    println!("FireRedPunc ZH => {zh}");
    assert!(
        zh.contains('，') || zh.contains('。') || zh.contains('？') || zh.contains('！'),
        "Expected Chinese punctuation in '{zh}'"
    );

    let mixed = model
        .punctuate("我今天用 OpenAI 和 Rust 写了一个语音识别程序效果非常好")
        .expect("punctuates mixed");
    println!("FireRedPunc Mixed => {mixed}");
    assert!(
        mixed.contains("OpenAI") && mixed.contains("Rust"),
        "Expected original English casing preserved in '{mixed}'"
    );

    let en = model
        .punctuate("Hello everyone how are you doing today I am testing FireRedPunc")
        .expect("punctuates en");
    println!("FireRedPunc EN => {en}");
    assert!(
        en.contains("Hello") && en.contains("FireRedPunc"),
        "Expected original English casing preserved in '{en}'"
    );
    assert!(
        en.contains(',') || en.contains('.') || en.contains('?') || en.contains('!'),
        "Expected ASCII punctuation in pure English output '{en}'"
    );
    assert_eq!(model.punctuate("").expect("empty input"), "");
    assert_eq!(model.punctuate("   ").expect("whitespace input"), "   ");
}

#[test]
#[ignore = "requires SONA_SMOKE_MODELS_DIR"]
fn punct_pcs_47lang_real_model_smoke_test() {
    let dir = smoke_model_dir("punct-pcs-47lang-int8").expect(
        "SONA_SMOKE_MODELS_DIR/punct-pcs-47lang-int8 must exist when running ignored smoke tests",
    );

    let engines = built_in_engines();
    let engine = engines.resolve(Some(&dir)).expect("resolves PunctCapSeg");
    assert_eq!(engine.engine_kind(), PunctuationEngineKind::PunctCapSegOnnx);

    let model = engine.load(&dir, 2).expect("loads PCS-47lang ONNX");

    let en = model
        .punctuate("hello friend how is it going today it is sunny outside")
        .expect("punctuates en");
    println!("PCS-47lang EN => {en}");
    assert!(
        en.starts_with("Hello"),
        "Expected truecased 'Hello' in '{en}'"
    );
    assert!(
        en.contains('?') || en.contains('.') || en.contains(','),
        "Expected punctuation in '{en}'"
    );

    let ja = model
        .punctuate("今日はいい天気ですねこれから公園に行きませんか")
        .expect("punctuates ja");
    println!("PCS-47lang JA => {ja}");
    assert!(
        ja.contains('。') || ja.contains('、') || ja.contains('？') || ja.contains('?'),
        "Expected Japanese punctuation in '{ja}'"
    );

    let zh = model
        .punctuate("今天天气很好我们一起去吃饭吧")
        .expect("punctuates zh");
    println!("PCS-47lang ZH => {zh}");
    assert!(
        zh.contains('，') || zh.contains('。') || zh.contains('？'),
        "Expected Chinese punctuation in '{zh}'"
    );
}
