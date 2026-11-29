import type { DiagnosticCheck } from '../../types/diagnostics';

export type Translate = (key: string, options?: Record<string, unknown>) => string;

export interface BuiltChecks {
  model: {
    liveModelCheck: DiagnosticCheck;
    batchModelCheck: DiagnosticCheck;
    vadCheck: DiagnosticCheck;
    punctuationCheck: DiagnosticCheck;
  };
  input: {
    permissionCheck: DiagnosticCheck;
    microphoneCheck: DiagnosticCheck;
    systemAudioCheck: DiagnosticCheck;
  };
  hardware: {
    gpuCheck: DiagnosticCheck;
    cudaAddonCheck?: DiagnosticCheck;
  };
  runtime: {
    voiceTypingCheck: DiagnosticCheck;
    builtinDecoderCheck: DiagnosticCheck;
    ffmpegCheck: DiagnosticCheck;
    logDirCheck: DiagnosticCheck;
  };
}
