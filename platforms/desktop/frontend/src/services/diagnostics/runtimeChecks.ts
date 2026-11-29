import type { DiagnosticCheck, DiagnosticsCoreFactsSnapshot } from '../../types/diagnostics';
import {
  check,
  openInputDeviceAction,
  openLogFolderAction,
  openVoiceTypingAction,
  retryVoiceTypingWarmupAction,
  runtimeMessage,
  tr,
} from './helpers';
import type { BuiltChecks, Translate } from './types';

function buildVoiceTypingCheck(
  t: Translate,
  snapshot: DiagnosticsCoreFactsSnapshot
): DiagnosticCheck {
  const title = tr(t, 'settings.diagnostics.voice_typing_title', 'Voice Typing Runtime');
  const readiness = snapshot.voiceTypingReadiness;
  switch (readiness.state) {
    case 'off':
      return check(
        'voice-typing',
        title,
        'info',
        tr(t, 'settings.diagnostics.voice_typing_off', 'Voice Typing is currently turned off.'),
        openVoiceTypingAction(t)
      );
    case 'needs_shortcut':
    case 'needs_live_model':
    case 'needs_vad': {
      const key =
        readiness.state === 'needs_shortcut'
          ? 'settings.voice_typing_status_summary_missing_shortcut'
          : readiness.state === 'needs_vad'
            ? 'settings.voice_typing_status_summary_missing_vad'
            : 'settings.voice_typing_status_summary_missing_model';
      const defaultMsg =
        readiness.state === 'needs_shortcut'
          ? 'Voice Typing needs a keyboard shortcut before it can run.'
          : readiness.state === 'needs_vad'
            ? 'Voice Typing needs a VAD model before it can run.'
            : 'Voice Typing needs a Live Record model before it can run.';
      return check(
        'voice-typing',
        title,
        'missing',
        readiness.lastErrorMessage
          ? runtimeMessage(t, readiness.lastErrorMessage)
          : tr(t, key, defaultMsg),
        openVoiceTypingAction(t)
      );
    }
    case 'failed':
      return check(
        'voice-typing',
        title,
        'failed',
        readiness.lastErrorMessage
          ? runtimeMessage(t, readiness.lastErrorMessage)
          : tr(
              t,
              'settings.voice_typing_status_summary_failed',
              'Voice Typing hit a runtime problem.'
            ),
        retryVoiceTypingWarmupAction(t)
      );
    case 'preparing':
      return check(
        'voice-typing',
        title,
        'info',
        tr(
          t,
          'settings.voice_typing_status_summary_preparing',
          'Voice Typing is getting ready in the background.'
        )
      );
    case 'ready':
    default:
      return check(
        'voice-typing',
        title,
        'ready',
        tr(
          t,
          'settings.voice_typing_status_summary_ready',
          'Voice Typing is ready to dictate into other apps.'
        )
      );
  }
}

export function buildRuntimeChecks(
  t: Translate,
  snapshot: DiagnosticsCoreFactsSnapshot
): BuiltChecks['runtime'] {
  const voiceTypingCheck = buildVoiceTypingCheck(t, snapshot);
  const decoderReady = snapshot.runtimeEnvironment.builtinAudioDecoderReady ?? true;
  const builtinDecoderCheck = decoderReady
    ? check(
        'builtin-audio-decoder',
        tr(t, 'settings.diagnostics.builtin_decoder_title', 'Built-in Audio Decoder'),
        'ready',
        tr(
          t,
          'settings.diagnostics.builtin_decoder_ready',
          'Built-in audio decoder is ready (MP3, WAV, M4A, FLAC, OGG).'
        )
      )
    : check(
        'builtin-audio-decoder',
        tr(t, 'settings.diagnostics.builtin_decoder_title', 'Built-in Audio Decoder'),
        'warning',
        tr(
          t,
          'settings.diagnostics.builtin_decoder_unavailable',
          'Built-in audio decoder is unavailable; FFmpeg may be required for media files.'
        ),
        openInputDeviceAction(t)
      );

  const ffmpegEnabled = snapshot.config.ffmpegEnabled ?? false;
  const customFfmpegPath = (snapshot.config.ffmpegPath || '').trim();
  const ffmpegCustomMissing =
    ffmpegEnabled && customFfmpegPath.length > 0 && !snapshot.runtimeEnvironment.ffmpegExists;
  const ffmpegCheck = !ffmpegEnabled
    ? check(
        'ffmpeg',
        tr(t, 'settings.diagnostics.ffmpeg_title', 'FFmpeg Tool'),
        'info',
        tr(
          t,
          'settings.diagnostics.ffmpeg_optional',
          'Built-in audio decoder is ready (MP3, WAV, M4A, FLAC, OGG). FFmpeg is optional for video extraction.'
        ),
        undefined,
        snapshot.runtimeEnvironment.ffmpegPath || undefined
      )
    : snapshot.runtimeEnvironment.ffmpegExists
      ? check(
          'ffmpeg',
          tr(t, 'settings.diagnostics.ffmpeg_title', 'FFmpeg Tool'),
          'ready',
          tr(
            t,
            'settings.diagnostics.ffmpeg_ready',
            'FFmpeg is available for extended media formats.'
          ),
          undefined,
          snapshot.runtimeEnvironment.ffmpegPath
        )
      : ffmpegCustomMissing
        ? check(
            'ffmpeg',
            tr(t, 'settings.diagnostics.ffmpeg_title', 'FFmpeg Tool'),
            'warning',
            tr(
              t,
              'settings.ffmpeg_hint_custom_missing',
              'The specified custom FFmpeg executable was not found. Please verify the file path.'
            ),
            openInputDeviceAction(t),
            customFfmpegPath
          )
        : check(
            'ffmpeg',
            tr(t, 'settings.diagnostics.ffmpeg_title', 'FFmpeg Tool'),
            'info',
            tr(
              t,
              'settings.diagnostics.ffmpeg_missing',
              'FFmpeg is not installed (optional). Built-in decoder is active.'
            ),
            undefined,
            snapshot.runtimeEnvironment.ffmpegPath || undefined
          );
  const logDirCheck =
    snapshot.runtimeEnvironment.logDirPath.trim().length === 0
      ? check(
          'log-dir',
          tr(t, 'settings.diagnostics.log_dir_title', 'Log Directory'),
          'failed',
          tr(
            t,
            'settings.diagnostics.log_dir_missing',
            'Sona could not resolve the runtime log directory.'
          )
        )
      : check(
          'log-dir',
          tr(t, 'settings.diagnostics.log_dir_title', 'Log Directory'),
          'ready',
          tr(
            t,
            'settings.diagnostics.log_dir_ready',
            'Runtime logs can be resolved for troubleshooting.'
          ),
          openLogFolderAction(t),
          snapshot.runtimeEnvironment.logDirPath
        );

  return {
    voiceTypingCheck,
    builtinDecoderCheck,
    ffmpegCheck,
    logDirCheck,
  };
}
