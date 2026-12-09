import { describe, expect, it } from 'vitest';
import {
  decodeSyncPairingToken,
  generatePairingQrDataUrl,
  isEncryptedPairingToken,
  isS3PairingPayload,
  isWebDavPairingPayload,
} from '../syncPairing';

function makeLegacyToken(payload: unknown, version: 'v1' | 'v2'): string {
  const bytes = new TextEncoder().encode(JSON.stringify(payload));
  let binary = '';
  for (let i = 0; i < bytes.byteLength; i++) {
    binary += String.fromCharCode(bytes[i]);
  }
  return `sonasync://${version}?data=${encodeURIComponent(btoa(binary))}`;
}

describe('syncPairing', () => {
  const sampleProvider = {
    serverUrl: 'https://dav.jianguoyun.com/dav/',
    remoteRoot: 'Sona',
    username: 'user@example.com',
    password: 'app-password-123',
  };
  const sampleVaultId = 'vault-uuid-456';

  const sampleS3Provider = {
    endpoint: 'https://r2.cloudflarestorage.com',
    region: 'auto',
    bucket: 'my-bucket',
    remoteRoot: 'sona',
    accessKeyId: 'ak-123',
    secretAccessKey: 'sk-456',
    forcePathStyle: false,
  };

  it('decodes legacy WebDAV pairing tokens successfully', () => {
    const token = makeLegacyToken(
      {
        v: 1,
        providerId: 'webdav',
        ...sampleProvider,
        providerPassword: sampleProvider.password,
        vaultId: sampleVaultId,
      },
      'v1'
    );

    const decoded = decodeSyncPairingToken(token);
    expect(decoded).not.toBeNull();
    if (decoded && isWebDavPairingPayload(decoded)) {
      expect(decoded.providerId).toBe('webdav');
      expect(decoded.serverUrl).toBe('https://dav.jianguoyun.com/dav/');
      expect(decoded.remoteRoot).toBe('Sona');
      expect(decoded.username).toBe('user@example.com');
      expect(decoded.vaultId).toBe('vault-uuid-456');
      expect(decoded.providerPassword).toBe('app-password-123');
    } else {
      expect.unreachable('expected WebDAV payload');
    }
  });

  it('decodes legacy WebDAV token without provider password', () => {
    const token = makeLegacyToken(
      {
        v: 1,
        providerId: 'webdav',
        ...sampleProvider,
        providerPassword: '',
        vaultId: sampleVaultId,
      },
      'v1'
    );
    const decoded = decodeSyncPairingToken(token);
    expect(decoded).not.toBeNull();
    if (decoded && isWebDavPairingPayload(decoded)) {
      expect(decoded.providerPassword).toBe('');
      expect(decoded.vaultId).toBe('vault-uuid-456');
    }
  });

  it('decodes legacy S3 pairing tokens successfully', () => {
    const token = makeLegacyToken(
      { v: 2, providerId: 's3', ...sampleS3Provider, vaultId: sampleVaultId },
      'v2'
    );

    const decoded = decodeSyncPairingToken(token);
    expect(decoded).not.toBeNull();
    if (decoded && isS3PairingPayload(decoded)) {
      expect(decoded.providerId).toBe('s3');
      expect(decoded.endpoint).toBe('https://r2.cloudflarestorage.com');
      expect(decoded.region).toBe('auto');
      expect(decoded.bucket).toBe('my-bucket');
      expect(decoded.remoteRoot).toBe('sona');
      expect(decoded.accessKeyId).toBe('ak-123');
      expect(decoded.secretAccessKey).toBe('sk-456');
      expect(decoded.vaultId).toBe('vault-uuid-456');
      expect(decoded.forcePathStyle).toBe(false);
    } else {
      expect.unreachable('expected S3 payload');
    }
  });

  it('decodes legacy S3 pairing token without secret key', () => {
    const token = makeLegacyToken(
      { v: 2, providerId: 's3', ...sampleS3Provider, secretAccessKey: '', vaultId: sampleVaultId },
      'v2'
    );
    const decoded = decodeSyncPairingToken(token);
    expect(decoded).not.toBeNull();
    if (decoded && isS3PairingPayload(decoded)) {
      expect(decoded.secretAccessKey).toBe('');
      expect(decoded.vaultId).toBe('vault-uuid-456');
    }
  });

  it('returns null on invalid token strings', () => {
    expect(decodeSyncPairingToken('')).toBeNull();
    expect(decodeSyncPairingToken('invalid-token')).toBeNull();
    expect(decodeSyncPairingToken('sonasync://v1?data=invalid_base64_???')).toBeNull();
    expect(decodeSyncPairingToken(`sonasync://v1?data=${btoa('{"invalid": true}')}`)).toBeNull();
  });

  it('detects encrypted v3 pairing tokens and generates QR data URLs', async () => {
    expect(isEncryptedPairingToken('sonasync://v3?data=abc123')).toBe(true);
    expect(isEncryptedPairingToken('sonasync://v1?data=abc123')).toBe(false);
    const qrUrl = await generatePairingQrDataUrl('sonasync://v3?data=abc123');
    expect(qrUrl).toMatch(/^data:image\/png;base64,/);
  });

  it('generates crisp integer-scaled QR PNGs >= 400px for realistic ~900-char v3 tokens', async () => {
    const realisticToken = `sonasync://v3?data=${'A'.repeat(880)}`;
    const qrUrl = await generatePairingQrDataUrl(realisticToken);
    const base64 = qrUrl.replace(/^data:image\/png;base64,/, '');
    const binary = atob(base64);
    const bytes = Uint8Array.from(binary, (ch) => ch.charCodeAt(0));
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    // PNG IHDR chunk starts at byte 16 (width uint32BE, height uint32BE)
    const width = view.getUint32(16, false);
    const height = view.getUint32(20, false);
    expect(width).toBe(height);
    expect(width).toBeGreaterThanOrEqual(400);
  });
});
