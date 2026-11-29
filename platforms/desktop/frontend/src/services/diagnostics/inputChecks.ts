import type { DiagnosticCheck, DiagnosticsCoreFactsSnapshot } from '../../types/diagnostics';
import {
  check,
  openInputDeviceAction,
  requestMicrophonePermissionAction,
  runtimeMessage,
  tr,
} from './helpers';
import type { BuiltChecks, Translate } from './types';

function buildPermissionCheck(
  t: Translate,
  snapshot: DiagnosticsCoreFactsSnapshot
): DiagnosticCheck {
  const permissionTitle = tr(t, 'settings.diagnostics.permission_title', 'Microphone Permission');
  const probeSource = snapshot.microphoneProbe.source;

  // Desktop audio capture runs natively via Rust; if native enumeration succeeded
  // without falling back to WebView mediaDevices, do not surface WebView permission warnings.
  if (probeSource === 'native' && snapshot.microphoneProbe.available) {
    return check(
      'microphone-permission',
      permissionTitle,
      'ready',
      tr(
        t,
        'settings.diagnostics.permission_native_ready',
        'Native audio capture is active; WebView microphone permission is not required.'
      )
    );
  }

  switch (snapshot.permissionState) {
    case 'granted':
      return check(
        'microphone-permission',
        permissionTitle,
        'ready',
        tr(t, 'settings.diagnostics.permission_granted', 'Microphone access is already granted.')
      );
    case 'denied':
      return check(
        'microphone-permission',
        permissionTitle,
        'failed',
        tr(
          t,
          'settings.diagnostics.permission_denied',
          'Microphone access is denied, so the first live recording path cannot start.'
        ),
        requestMicrophonePermissionAction(t)
      );
    case 'unsupported':
      return check(
        'microphone-permission',
        permissionTitle,
        'failed',
        tr(
          t,
          'settings.diagnostics.permission_unsupported',
          'This environment does not expose browser microphone permission controls.'
        )
      );
    default:
      return check(
        'microphone-permission',
        permissionTitle,
        'warning',
        tr(
          t,
          'settings.diagnostics.permission_prompt',
          'Microphone access has not been granted yet.'
        ),
        requestMicrophonePermissionAction(t)
      );
  }
}

export function buildInputChecks(
  t: Translate,
  snapshot: DiagnosticsCoreFactsSnapshot
): BuiltChecks['input'] {
  const permissionCheck = buildPermissionCheck(t, snapshot);

  const microphoneId = snapshot.config.microphoneId.trim() || 'default';
  const microphoneCheck = !snapshot.microphoneProbe.available
    ? check(
        'microphone-device',
        tr(t, 'settings.diagnostics.microphone_title', 'Input Device'),
        'failed',
        snapshot.microphoneProbe.errorMessage
          ? runtimeMessage(t, snapshot.microphoneProbe.errorMessage)
          : tr(
              t,
              'settings.diagnostics.microphone_unavailable',
              'No microphone devices are currently available.'
            ),
        openInputDeviceAction(t)
      )
    : microphoneId === 'default' ||
        snapshot.microphoneProbe.options.some((option) => option.value === microphoneId)
      ? check(
          'microphone-device',
          tr(t, 'settings.diagnostics.microphone_title', 'Input Device'),
          'ready',
          tr(
            t,
            'settings.diagnostics.microphone_ready',
            'The current input-device selection is still available.'
          ),
          undefined,
          microphoneId === 'default' ? tr(t, 'settings.mic_auto', 'Auto') : microphoneId
        )
      : check(
          'microphone-device',
          tr(t, 'settings.diagnostics.microphone_title', 'Input Device'),
          'failed',
          tr(
            t,
            'settings.diagnostics.microphone_missing_selection',
            'The saved microphone selection is no longer available.'
          ),
          openInputDeviceAction(t),
          microphoneId
        );

  const systemAudioCheck = snapshot.systemAudioProbe.available
    ? check(
        'system-audio-capture',
        tr(t, 'settings.diagnostics.system_audio_title', 'System Audio Capture'),
        'ready',
        tr(
          t,
          'settings.diagnostics.system_audio_ready',
          'System audio capture devices are available.'
        )
      )
    : check(
        'system-audio-capture',
        tr(t, 'settings.diagnostics.system_audio_title', 'System Audio Capture'),
        'warning',
        snapshot.systemAudioProbe.errorMessage
          ? runtimeMessage(t, snapshot.systemAudioProbe.errorMessage)
          : tr(
              t,
              'settings.diagnostics.system_audio_warning',
              'Sona could not enumerate system audio capture devices right now.'
            ),
        openInputDeviceAction(t)
      );

  return {
    permissionCheck,
    microphoneCheck,
    systemAudioCheck,
  };
}
