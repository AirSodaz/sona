import { render } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { isAsrModel, ModelBrandLogo, resolveModelBrand } from '../ModelLogos';

describe('ModelLogos - resolveModelBrand', () => {
  it('correctly resolves Qwen ASR models', () => {
    expect(resolveModelBrand({ id: 'qwen3-asr-0.6b-q8-gguf', groupId: 'qwen3-asr' })).toBe('qwen');
    expect(resolveModelBrand({ id: 'sherpa-onnx-qwen3-asr-0.6B-int8-2026-03-25' })).toBe('qwen');
  });
  it('correctly resolves Confucius4-R2T2 models', () => {
    expect(
      resolveModelBrand({
        id: 'confucius4-r2t2-q8-gguf',
        groupId: 'confucius4-r2t2',
        type: 'qwen3-asr',
      })
    ).toBe('r2t2');
  });

  it('correctly classifies Confucius4-R2T2 as ASR even without an explicit ASR type', () => {
    expect(isAsrModel({ id: 'confucius4-r2t2' })).toBe(true);
    expect(isAsrModel({ id: 'Confucius4-R2T2-Q8_0.gguf' })).toBe(true);
    expect(isAsrModel({ type: 'confucius4-r2t2' })).toBe(true);
    expect(resolveModelBrand({ id: 'confucius4-r2t2' })).toBe('r2t2');
  });
  it('does not falsely classify non-R2T2 Confucius models as ASR or R2T2 brand', () => {
    expect(
      isAsrModel({
        id: 'confucius4-t3po',
        name: 'Confucius4-T3PO',
        type: 'custom',
      })
    ).toBe(false);
    expect(
      resolveModelBrand({
        id: 'confucius4-t3po',
        name: 'Confucius4-T3PO',
        type: 'custom',
      })
    ).toBeNull();
  });

  it('correctly resolves SenseVoice models', () => {
    expect(
      resolveModelBrand({
        id: 'sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17',
        groupId: 'sensevoice',
      })
    ).toBe('sensevoice');
  });

  it('correctly resolves FireRedASR models', () => {
    expect(
      resolveModelBrand({
        id: 'sherpa-onnx-fire-red-asr2-zh_en-int8-2026-02-26',
        groupId: 'firered-asr2',
      })
    ).toBe('firered');
    expect(
      resolveModelBrand({
        id: 'sherpa-onnx-fire-red-asr2-ctc-zh_en-int8-2026-02-25',
        groupId: 'firered-asr2',
        type: 'fire-red-asr-ctc',
      })
    ).toBe('firered');
  });

  it('correctly resolves Whisper models', () => {
    expect(resolveModelBrand({ id: 'sherpa-onnx-whisper-turbo', groupId: 'whisper' })).toBe(
      'whisper'
    );
    expect(resolveModelBrand({ id: 'sherpa-onnx-whisper-large-v3' })).toBe('whisper');
  });

  it('correctly resolves Omnilingual (Meta) models', () => {
    expect(
      resolveModelBrand({
        id: 'sherpa-onnx-omnilingual-asr-1600-languages-1B-ctc-v2-int8-2026-02-05',
        groupId: 'omnilingual-asr',
      })
    ).toBe('meta');
  });

  it('correctly resolves Paraformer models', () => {
    expect(
      resolveModelBrand({
        id: 'sherpa-onnx-streaming-paraformer-trilingual-zh-cantonese-en-int8',
        groupId: 'paraformer',
      })
    ).toBe('paraformer');
  });

  it('correctly resolves FunASR Nano models', () => {
    expect(
      resolveModelBrand({
        id: 'sherpa-onnx-funasr-nano-int8-2025-12-30',
        groupId: 'funasr-nano',
      })
    ).toBe('funasr-nano');
  });

  it('correctly resolves Zipformer models', () => {
    expect(
      resolveModelBrand({
        id: 'sherpa-onnx-streaming-zipformer-zh-xlarge-int8-2025-06-30',
        type: 'zipformer',
      })
    ).toBe('zipformer');
  });

  it('correctly resolves X-ASR models', () => {
    expect(
      resolveModelBrand({
        id: 'sherpa-onnx-x-asr-160ms-streaming-zipformer-transducer-zh-en-punct-int8-2026-06-05',
        groupId: 'x-asr',
        type: 'zipformer',
      })
    ).toBe('zipformer');
    expect(
      resolveModelBrand({
        id: 'sherpa-onnx-x-asr-1920ms-streaming-zipformer-transducer-zh-en-punct-2026-06-05',
        groupId: 'x-asr',
      })
    ).toBe('zipformer');
  });

  it('correctly resolves Parakeet TDT and Unified (NVIDIA) models', () => {
    expect(
      resolveModelBrand({
        id: 'sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8',
        groupId: 'parakeet-tdt',
      })
    ).toBe('nvidia');
    expect(
      resolveModelBrand({
        id: 'sherpa-onnx-nemo-parakeet-unified-en-0.6b-int8-streaming-240ms',
        groupId: 'parakeet-unified',
        type: 'parakeet-unified',
      })
    ).toBe('nvidia');
  });

  it('correctly resolves Canary (NVIDIA) models', () => {
    expect(
      resolveModelBrand({
        id: 'sherpa-onnx-nemo-canary-180m-flash-en-es-de-fr-int8',
        groupId: 'canary',
        type: 'canary',
      })
    ).toBe('nvidia');
    expect(isAsrModel({ type: 'canary' })).toBe(true);
  });

  it('correctly resolves Rumble-2-Flash (Reson8) and Haas-ja (Third Intelligence) models', () => {
    expect(
      resolveModelBrand({
        id: 'sherpa-onnx-rumble-2-flash-int8-2026-12-04',
        groupId: 'rumble-2-flash',
        type: 'qwen3-asr',
      })
    ).toBe('rumble');
    expect(
      resolveModelBrand({
        id: 'sherpa-onnx-nemo-haas-ja-v1.0-int8',
        groupId: 'haas-ja',
        type: 'parakeet-tdt',
      })
    ).toBe('haas');
  });

  it('correctly resolves Dolphin models', () => {
    expect(
      resolveModelBrand({
        id: 'sherpa-onnx-dolphin-small-ctc-multi-lang-int8-2025-04-02',
        groupId: 'dolphin',
      })
    ).toBe('dolphin');
  });

  it('correctly resolves Moonshine models', () => {
    expect(
      resolveModelBrand({
        id: 'sherpa-onnx-moonshine-base-zh-quantized-2026-02-27',
        groupId: 'moonshine-v2',
      })
    ).toBe('moonshine');
  });

  it('correctly resolves online cloud ASR provider models', () => {
    expect(resolveModelBrand({ id: 'volcengine-doubao', name: '火山引擎' })).toBe('volcengine');
    expect(resolveModelBrand({ id: 'volcengine-doubao', name: '豆包语音 (火山)' })).toBe(
      'volcengine'
    );
    expect(resolveModelBrand({ id: 'groq-whisper', name: 'Groq' })).toBe('groq');
    expect(resolveModelBrand({ id: 'groq-whisper', name: 'Whisper (Groq)' })).toBe('groq');
    expect(resolveModelBrand({ id: 'mistral-voxtral', name: 'Mistral' })).toBe('mistral');
    expect(resolveModelBrand({ id: 'mistral-voxtral', name: 'Voxtral (Mistral)' })).toBe('mistral');
    expect(resolveModelBrand({ id: 'openai-whisper', name: 'OpenAI' })).toBe('openai');
    expect(resolveModelBrand({ id: 'openai-whisper', name: 'Whisper (OpenAI)' })).toBe('openai');
    expect(resolveModelBrand({ id: 'deepgram', name: 'Deepgram' })).toBe('deepgram');
    expect(resolveModelBrand({ id: 'assemblyai', name: 'AssemblyAI' })).toBe('assemblyai');
    expect(resolveModelBrand({ id: 'elevenlabs', name: 'ElevenLabs' })).toBe('elevenlabs');
    expect(resolveModelBrand({ id: 'azure-speech', name: 'Azure Speech' })).toBe('azure');
    expect(resolveModelBrand({ id: 'google-gemini', name: 'Google Gemini' })).toBe('gemini');
    expect(resolveModelBrand({ id: 'xai', name: 'xAI Audio' })).toBe('xai');
    expect(resolveModelBrand({ id: 'gladia', name: 'Gladia' })).toBe('gladia');
    expect(resolveModelBrand({ id: 'revai', name: 'Rev.ai' })).toBe('revai');
    expect(resolveModelBrand({ id: 'fal-whisper', name: 'FAL AI Whisper' })).toBe('fal');
  });

  it('falls back to generic for unrecognized ASR models', () => {
    expect(resolveModelBrand({ id: 'my-custom-fine-tuned-asr-v1', name: 'Custom ASR' })).toBe(
      'generic'
    );
  });

  it('returns null for non-ASR models (VAD, punctuation, speaker diarization/embedding)', () => {
    expect(resolveModelBrand({ id: 'silero-vad', type: 'vad' })).toBeNull();
    expect(
      resolveModelBrand({ id: 'sherpa-onnx-punct-ct-transformer', type: 'punctuation' })
    ).toBeNull();
    expect(isAsrModel({ id: 'firered-punc-q8w', name: 'FireRedPunc' })).toBe(false);
    expect(resolveModelBrand({ id: 'firered-punc-q8w', name: 'FireRedPunc' })).toBeNull();
    expect(
      resolveModelBrand({ id: 'pyannote-segmentation-3-0', type: 'speaker-segmentation' })
    ).toBeNull();
    expect(
      resolveModelBrand({ id: '3dspeaker_speech_campplus', type: 'speaker-embedding' })
    ).toBeNull();
    expect(isAsrModel({ id: 'opus-mt-en-zh-whisper-like', type: 'onnx-nmt' })).toBe(false);
    expect(isAsrModel({ id: 'wav2vec2-aligner-asr', type: 'alignment' })).toBe(false);
  });
});

describe('ModelLogos - Component Rendering', () => {
  it('routes model metadata, known brands, and the generic fallback through one component', () => {
    const { container, rerender } = render(
      <ModelBrandLogo model={{ id: 'qwen3-asr-0.6b-q8-gguf' }} size={40} className="test-badge" />
    );
    const modelImage = container.querySelector('img');
    expect(modelImage).toBeTruthy();
    expect(modelImage?.getAttribute('width')).toBe('40');
    expect(modelImage?.getAttribute('class')).toContain('test-badge');

    rerender(<ModelBrandLogo brand="generic" size={24} />);
    expect(container.querySelector('svg')).toBeTruthy();
  });

  it('renders null for non-ASR models', () => {
    const { container } = render(
      <ModelBrandLogo model={{ id: 'silero-vad', type: 'vad', name: 'Silero VAD' }} />
    );
    expect(container.firstChild).toBeNull();
  });

  it('renders representative provider and local-model brands through the dispatcher', () => {
    const brands = [
      'whisper',
      'r2t2',
      'rumble',
      'haas',
      'azure',
      'gemini',
      'gladia',
      'fal',
      'minicpm',
      'hunyuan',
      'index-translate',
    ] as const;

    for (const brand of brands) {
      const { container } = render(<ModelBrandLogo brand={brand} size={28} />);
      const img = container.querySelector('img');
      expect(img).toBeTruthy();
      expect(img?.getAttribute('width')).toBe('28');
      expect(img?.getAttribute('class')).toContain('model-brand-logo');
    }
  });
});
