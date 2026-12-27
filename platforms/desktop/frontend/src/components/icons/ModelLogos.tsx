import type React from 'react';
import assemblyaiImg from '../../assets/models/assemblyai.png';
import deepgramImg from '../../assets/models/deepgram.png';
import dolphinImg from '../../assets/models/dolphin.png';
import elevenlabsImg from '../../assets/models/elevenlabs.png';
import fireredImg from '../../assets/models/firered.png';
import funasrImg from '../../assets/models/funasr.png';
import groqImg from '../../assets/models/groq.png';
import haasImg from '../../assets/models/haas.png';
import hunyuanImg from '../../assets/models/hunyuan.png';
import indexTranslateSvg from '../../assets/models/index-translate.svg';
import metaImg from '../../assets/models/meta.png';
import minicpmImg from '../../assets/models/minicpm.png';
import mistralImg from '../../assets/models/mistral.png';
import moonshineImg from '../../assets/models/moonshine.png';
import nvidiaImg from '../../assets/models/nvidia.png';
import openaiImg from '../../assets/models/openai.png';
import paraformerImg from '../../assets/models/paraformer.png';
import r2t2Img from '../../assets/models/r2t2.png';
import rumbleImg from '../../assets/models/rumble.png';
import sensevoiceImg from '../../assets/models/sensevoice.png';
import volcengineImg from '../../assets/models/volcengine.png';
import whisperImg from '../../assets/models/whisper.png';
import zipformerImg from '../../assets/models/zipformer.png';
import azureSvg from '../../assets/providers/azure.svg';
import falSvg from '../../assets/providers/fal.svg';
import geminiSvg from '../../assets/providers/gemini.svg';
import gladiaSvg from '../../assets/providers/gladia.svg';
import revaiSvg from '../../assets/providers/revai.svg';
import xaiSvg from '../../assets/providers/xai.svg';

/**
 * Supported brand identifiers for ASR, LLM, and translation model logos.
 */
export type AsrBrand =
  | 'qwen'
  | 'r2t2'
  | 'rumble'
  | 'haas'
  | 'sensevoice'
  | 'firered'
  | 'whisper'
  | 'meta'
  | 'paraformer'
  | 'funasr-nano'
  | 'zipformer'
  | 'nvidia'
  | 'dolphin'
  | 'moonshine'
  | 'volcengine'
  | 'groq'
  | 'mistral'
  | 'openai'
  | 'deepgram'
  | 'assemblyai'
  | 'elevenlabs'
  | 'azure'
  | 'gemini'
  | 'xai'
  | 'gladia'
  | 'revai'
  | 'fal'
  | 'minicpm'
  | 'hunyuan'
  | 'index-translate'
  | 'generic';

export interface ModelLogoProps extends React.ImgHTMLAttributes<HTMLImageElement> {
  size?: number;
}

export interface GenericLogoProps extends React.SVGProps<SVGSVGElement> {
  size?: number;
}

/** 1. Qwen (通义千问) Logo: Official QwenAudio project avatar (unified with SenseVoice) */
export function QwenLogo({
  size = 32,
  className = '',
  alt = 'Qwen',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={sensevoiceImg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** 2. SenseVoice (QwenAudio) Logo: Official QwenAudio project avatar */
export function SenseVoiceLogo({
  size = 32,
  className = '',
  alt = 'SenseVoice',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={sensevoiceImg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** 3. FireRed (小红书 FireRedASR) Logo: Official FireRedTeam project avatar */
export function FireRedLogo({
  size = 32,
  className = '',
  alt = 'FireRedASR',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={fireredImg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** 4. Whisper (OpenAI) Logo: Official OpenAI project avatar */
export function WhisperLogo({
  size = 32,
  className = '',
  alt = 'Whisper',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={whisperImg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** 5. Meta (Omnilingual ASR) Logo: Official Meta / facebookresearch project avatar */
export function MetaLogo({
  size = 32,
  className = '',
  alt = 'Meta Omnilingual',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={metaImg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** 6. Paraformer (阿里 FunASR / ModelScope) Logo: Official ModelScope project avatar */
export function ParaformerLogo({
  size = 32,
  className = '',
  alt = 'Paraformer',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={paraformerImg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** 7. FunASR Nano (阿里 FunASR / ModelScope) Logo: Official ModelScope project avatar */
export function FunAsrNanoLogo({
  size = 32,
  className = '',
  alt = 'FunASR Nano',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={funasrImg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** 8. Zipformer (k2-fsa) Logo: Official k2-fsa project avatar */
export function ZipformerLogo({
  size = 32,
  className = '',
  alt = 'Zipformer',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={zipformerImg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** 9. Parakeet TDT (NVIDIA NeMo) Logo: Official NVIDIA emblem without text */
export function NvidiaLogo({
  size = 32,
  className = '',
  alt = 'NVIDIA Parakeet',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={nvidiaImg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}
/** R2T2 (Confucius4-R2T2) Logo: Official NetEase Youdao project emblem */
export function R2t2Logo({
  size = 32,
  className = '',
  alt = 'Confucius4-R2T2',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={r2t2Img}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** Rumble-2-Flash Logo: Official Reson8 emblem */
export function RumbleLogo({
  size = 32,
  className = '',
  alt = 'Reson8 Rumble',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={rumbleImg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** Haas-ja Logo: Official Third Intelligence emblem */
export function HaasLogo({
  size = 32,
  className = '',
  alt = 'Third Intelligence Haas-ja',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={haasImg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** 10. Dolphin (Dataocean AI) Logo: Official DataoceanAI project avatar */
export function DolphinLogo({
  size = 32,
  className = '',
  alt = 'Dolphin',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={dolphinImg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** 11. Moonshine Logo: Official Moonshine AI project logo (https://github.com/moonshine-ai/moonshine) */
export function MoonshineLogo({
  size = 32,
  className = '',
  alt = 'Moonshine',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={moonshineImg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** 12. Volcengine / Doubao (火山引擎 / 豆包) Logo */
export function VolcengineLogo({
  size = 32,
  className = '',
  alt = 'Volcengine',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={volcengineImg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** 13. Groq Logo */
export function GroqLogo({
  size = 32,
  className = '',
  alt = 'Groq',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={groqImg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** 14. Mistral AI Logo */
export function MistralLogo({
  size = 32,
  className = '',
  alt = 'Mistral AI',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={mistralImg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** 15. OpenAI Logo */
export function OpenAILogo({
  size = 32,
  className = '',
  alt = 'OpenAI',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={openaiImg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** 16. Deepgram Logo */
export function DeepgramLogo({
  size = 32,
  className = '',
  alt = 'Deepgram',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={deepgramImg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** 17. AssemblyAI Logo */
export function AssemblyAiLogo({
  size = 32,
  className = '',
  alt = 'AssemblyAI',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={assemblyaiImg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** 18. ElevenLabs Logo */
export function ElevenLabsLogo({
  size = 32,
  className = '',
  alt = 'ElevenLabs',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={elevenlabsImg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** 19. Azure Speech Logo */
export function AzureSpeechLogo({
  size = 32,
  className = '',
  alt = 'Azure Speech',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={azureSvg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** 20. Google Gemini ASR Logo */
export function GoogleGeminiLogo({
  size = 32,
  className = '',
  alt = 'Google Gemini',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={geminiSvg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** 21. xAI Grok Audio Logo */
export function XAiLogo({
  size = 32,
  className = '',
  alt = 'xAI',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={xaiSvg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** 22. Gladia Logo */
export function GladiaLogo({
  size = 32,
  className = '',
  alt = 'Gladia',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={gladiaSvg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** 23. Rev.ai Logo */
export function RevAiLogo({
  size = 32,
  className = '',
  alt = 'Rev.ai',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={revaiSvg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** 24. FAL AI Whisper Logo */
export function FalLogo({
  size = 32,
  className = '',
  alt = 'FAL AI',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={falSvg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** Generic fallback model logo */
export function GenericModelLogo({ size = 32, ...props }: GenericLogoProps): React.JSX.Element {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 48 48"
      fill="none"
      xmlns="http://www.w3.org/2000/svg"
      aria-hidden="true"
      {...props}
    >
      <rect width="48" height="48" rx="10" fill="#1E293B" />
      {/* CPU / Neural Chip with speech audio waveform */}
      <rect x="14" y="14" width="20" height="20" rx="4" stroke="#94A3B8" strokeWidth="2" />
      <path
        d="M19 24V24M22 21V27M25 18V30M28 22V26M31 24V24"
        stroke="#38BDF8"
        strokeWidth="2.5"
        strokeLinecap="round"
      />
      <path
        d="M20 10V14M24 10V14M28 10V14M20 34V38M24 34V38M28 34V38M10 20H14M10 24H14M10 28H14M34 20H38M34 24H38M34 28H38"
        stroke="#64748B"
        strokeWidth="2"
        strokeLinecap="round"
      />
    </svg>
  );
}

export const ASR_MODEL_TYPES = new Set([
  'zipformer',
  'sensevoice',
  'paraformer',
  'whisper',
  'funasr-nano',
  'fire-red-asr',
  'fire-red-asr-ctc',
  'dolphin',
  'qwen3-asr',
  'confucius4-r2t2',
  'parakeet-tdt',
  'parakeet-unified',
  'moonshine',
  'omnilingual',
  'volcengine',
  'doubao',
  'groq',
  'mistral',
  'voxtral',
  'openai',
  'deepgram',
  'assemblyai',
  'elevenlabs',
  'azure-speech',
  'azure',
  'google-gemini',
  'gemini',
  'xai',
  'gladia',
  'revai',
  'rev.ai',
  'fal-whisper',
  'fal',
  'canary',
]);

const NON_ASR_MODEL_TYPES = new Set([
  'punctuation',
  'vad',
  'itn',
  'speaker-segmentation',
  'speaker-embedding',
  'onnx-nmt',
  'alignment',
]);

/**
 * Checks whether a given model is a speech recognition (ASR) model.
 */
export function isAsrModel(model: {
  id?: string;
  groupId?: string;
  name?: string;
  type?: string;
}): boolean {
  if (model.type && ASR_MODEL_TYPES.has(model.type)) {
    return true;
  }
  if (model.type && NON_ASR_MODEL_TYPES.has(model.type)) {
    return false;
  }
  const token = `${model.groupId ?? ''} ${model.id ?? ''} ${model.type ?? ''} ${model.name ?? ''}`
    .trimStart()
    .toLowerCase();
  if (
    (token.includes('punc') && !token.includes('asr') && !token.includes('zipformer')) ||
    token.includes('ct-transformer') ||
    token.includes('vad') ||
    token.includes('silero') ||
    token.includes('speaker') ||
    token.includes('pyannote') ||
    token.includes('campplus') ||
    token.includes('eres2net')
  ) {
    return false;
  }
  if (
    token.includes('asr') ||
    token.includes('speech') ||
    token.includes('recogni') ||
    token.includes('qwen') ||
    token.includes('sense-voice') ||
    token.includes('sensevoice') ||
    token.includes('fire-red') ||
    token.includes('firered') ||
    token.includes('whisper') ||
    token.includes('omnilingual') ||
    token.includes('paraformer') ||
    token.includes('funasr') ||
    token.includes('zipformer') ||
    token.includes('icefall') ||
    token.includes('k2') ||
    token.includes('parakeet') ||
    token.includes('nemo') ||
    token.includes('dolphin') ||
    token.includes('moonshine') ||
    token.includes('volcengine') ||
    token.includes('doubao') ||
    token.includes('groq') ||
    token.includes('mistral') ||
    token.includes('voxtral') ||
    token.includes('deepgram') ||
    token.includes('assemblyai') ||
    token.includes('assembly') ||
    token.includes('elevenlabs') ||
    token.includes('azure') ||
    token.includes('gemini') ||
    token.includes('xai') ||
    token.includes('gladia') ||
    token.includes('revai') ||
    token.includes('rev.ai') ||
    token.includes('fal-whisper') ||
    token.includes('fal.ai') ||
    token.includes('fal_ai') ||
    token.startsWith('fal-') ||
    token.includes(' fal') ||
    token.includes('r2t2') ||
    token.includes('canary') ||
    token.includes('rumble') ||
    token.includes('haas')
  ) {
    return true;
  }
  return false;
}

/**
 * Resolves an ASR model's brand identity based on its ID, group ID, or model type.
 * Returns null for non-ASR models.
 */
export function resolveModelBrand(model: {
  id?: string;
  groupId?: string;
  name?: string;
  type?: string;
}): AsrBrand | null {
  if (!isAsrModel(model)) {
    return null;
  }

  const token = `${model.groupId ?? ''} ${model.id ?? ''} ${model.type ?? ''} ${model.name ?? ''}`
    .trimStart()
    .toLowerCase();

  if (token.includes('volcengine') || token.includes('doubao')) {
    return 'volcengine';
  }
  if (token.includes('groq')) {
    return 'groq';
  }
  if (token.includes('mistral') || token.includes('voxtral')) {
    return 'mistral';
  }
  if (token.includes('openai')) {
    return 'openai';
  }
  if (token.includes('deepgram')) {
    return 'deepgram';
  }
  if (token.includes('assemblyai') || token.includes('assembly')) {
    return 'assemblyai';
  }
  if (token.includes('elevenlabs')) {
    return 'elevenlabs';
  }
  if (token.includes('azure-speech') || token.includes('azure')) {
    return 'azure';
  }
  if (token.includes('google-gemini') || token.includes('gemini')) {
    return 'gemini';
  }
  if (
    token.includes('fal-whisper') ||
    token.includes('fal.ai') ||
    token.includes('fal_ai') ||
    token.startsWith('fal-') ||
    token.includes(' fal')
  ) {
    return 'fal';
  }
  if (token.includes('gladia')) {
    return 'gladia';
  }
  if (token.includes('revai') || token.includes('rev.ai')) {
    return 'revai';
  }
  if (token.includes('xai') || token.includes('x.ai')) {
    return 'xai';
  }
  if (token.includes('r2t2')) {
    return 'r2t2';
  }
  if (token.includes('rumble')) {
    return 'rumble';
  }
  if (token.includes('haas')) {
    return 'haas';
  }
  if (token.includes('qwen')) {
    return 'qwen';
  }
  if (token.includes('sense-voice') || token.includes('sensevoice')) {
    return 'sensevoice';
  }
  if (token.includes('fire-red') || token.includes('firered')) {
    return 'firered';
  }
  if (token.includes('whisper')) {
    return 'whisper';
  }
  if (token.includes('omnilingual')) {
    return 'meta';
  }
  if (token.includes('paraformer')) {
    return 'paraformer';
  }
  if (token.includes('funasr-nano') || token.includes('funasr_nano') || token.includes('funasr')) {
    return 'funasr-nano';
  }
  if (
    token.includes('zipformer') ||
    token.includes('icefall') ||
    token.includes('k2') ||
    token.includes('x-asr')
  ) {
    return 'zipformer';
  }
  if (token.includes('parakeet') || token.includes('nemo') || token.includes('canary')) {
    return 'nvidia';
  }
  if (token.includes('dolphin')) {
    return 'dolphin';
  }
  if (token.includes('moonshine')) {
    return 'moonshine';
  }

  return 'generic';
}

export interface ModelBrandLogoProps extends React.HTMLAttributes<HTMLElement> {
  brand?: AsrBrand;
  model?: { id?: string; groupId?: string; name?: string; type?: string };
  size?: number;
  className?: string;
  alt?: string;
}

// ---------------------------------------------------------------------------
// Local LLM & Translation Model Brand Logos
// ---------------------------------------------------------------------------

/** MiniCPM (OpenBMB) Logo: Official OpenBMB organization avatar */
export function MiniCpmLogo({
  size = 32,
  className = '',
  alt = 'MiniCPM',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={minicpmImg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** Hunyuan-MT (Tencent Hunyuan) Logo: Official Tencent-Hunyuan organization avatar */
export function HunyuanLogo({
  size = 32,
  className = '',
  alt = 'Hunyuan-MT',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={hunyuanImg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/** Index-Translate (Bilibili IndexTeam) Logo: Official Bilibili vector TV icon */
export function IndexTranslateLogo({
  size = 32,
  className = '',
  alt = 'Index-Translate',
  ...props
}: ModelLogoProps): React.JSX.Element {
  return (
    <img
      src={indexTranslateSvg}
      alt={alt}
      width={size}
      height={size}
      className={`model-brand-logo ${className}`.trim()}
      loading="lazy"
      decoding="async"
      {...props}
    />
  );
}

/**
 * Unified Model Brand Logo component for ASR, local LLM, and translation models.
 * Pass either `brand` or the `model` metadata object directly.
 * Unrecognized non-ASR models render null.
 */
export function ModelBrandLogo({
  brand,
  model,
  size = 36,
  className = '',
  ...props
}: ModelBrandLogoProps): React.JSX.Element | null {
  const resolvedBrand = brand ?? (model ? resolveModelBrand(model) : null);
  if (!resolvedBrand) {
    return null;
  }

  switch (resolvedBrand) {
    case 'qwen':
      return <QwenLogo size={size} className={className} {...props} />;
    case 'sensevoice':
      return <SenseVoiceLogo size={size} className={className} {...props} />;
    case 'firered':
      return <FireRedLogo size={size} className={className} {...props} />;
    case 'whisper':
      return <WhisperLogo size={size} className={className} {...props} />;
    case 'meta':
      return <MetaLogo size={size} className={className} {...props} />;
    case 'paraformer':
      return <ParaformerLogo size={size} className={className} {...props} />;
    case 'funasr-nano':
      return <FunAsrNanoLogo size={size} className={className} {...props} />;
    case 'zipformer':
      return <ZipformerLogo size={size} className={className} {...props} />;
    case 'nvidia':
      return <NvidiaLogo size={size} className={className} {...props} />;
    case 'dolphin':
      return <DolphinLogo size={size} className={className} {...props} />;
    case 'moonshine':
      return <MoonshineLogo size={size} className={className} {...props} />;
    case 'r2t2':
      return <R2t2Logo size={size} className={className} {...props} />;
    case 'rumble':
      return <RumbleLogo size={size} className={className} {...props} />;
    case 'haas':
      return <HaasLogo size={size} className={className} {...props} />;
    case 'volcengine':
      return <VolcengineLogo size={size} className={className} {...props} />;
    case 'groq':
      return <GroqLogo size={size} className={className} {...props} />;
    case 'mistral':
      return <MistralLogo size={size} className={className} {...props} />;
    case 'openai':
      return <OpenAILogo size={size} className={className} {...props} />;
    case 'deepgram':
      return <DeepgramLogo size={size} className={className} {...props} />;
    case 'assemblyai':
      return <AssemblyAiLogo size={size} className={className} {...props} />;
    case 'elevenlabs':
      return <ElevenLabsLogo size={size} className={className} {...props} />;
    case 'azure':
      return <AzureSpeechLogo size={size} className={className} {...props} />;
    case 'gemini':
      return <GoogleGeminiLogo size={size} className={className} {...props} />;
    case 'xai':
      return <XAiLogo size={size} className={className} {...props} />;
    case 'gladia':
      return <GladiaLogo size={size} className={className} {...props} />;
    case 'revai':
      return <RevAiLogo size={size} className={className} {...props} />;
    case 'fal':
      return <FalLogo size={size} className={className} {...props} />;
    case 'minicpm':
      return <MiniCpmLogo size={size} className={className} {...props} />;
    case 'hunyuan':
      return <HunyuanLogo size={size} className={className} {...props} />;
    case 'index-translate':
      return <IndexTranslateLogo size={size} className={className} {...props} />;
    case 'generic':
      return <GenericModelLogo size={size} className={className} />;
    default:
      return null;
  }
}
