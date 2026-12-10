import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import {
  androidReleaseAssetName,
  stageAndroidReleaseAssets,
  verifyAndroidReleaseAssets,
} from './android-release-assets.js';

const testVersion = '1.2.3';
const testNightlyVersion = `${testVersion}-nightly.7`;

function createFixtureRoot(prefix) {
  return fs.mkdtempSync(path.join(os.tmpdir(), prefix));
}

function writeFile(filePath, contents) {
  fs.mkdirSync(path.dirname(filePath), { recursive: true });
  fs.writeFileSync(filePath, contents);
}

test('Android release asset names follow the desktop product_version_arch convention', () => {
  assert.equal(
    androidReleaseAssetName({
      channel: 'stable',
      versionName: testVersion,
      abi: 'arm64-v8a',
      variant: 'release',
    }),
    'Sona_1.2.3_arm64-v8a-release.apk',
  );
  assert.equal(
    androidReleaseAssetName({
      channel: 'nightly',
      versionName: testNightlyVersion,
      abi: 'x86_64',
      variant: 'release-unsigned',
    }),
    'Sona-Nightly_1.2.3-nightly.7_x86_64-release-unsigned.apk',
  );
  assert.equal(
    androidReleaseAssetName({
      channel: 'ci',
      versionName: '1.2.3+ci.7.abc1234',
      abi: 'arm64-v8a',
      variant: 'debug',
    }),
    'Sona_1.2.3+ci.7.abc1234_arm64-v8a-debug.apk',
  );

  assert.throws(
    () => androidReleaseAssetName({
      channel: 'preview',
      versionName: testVersion,
      abi: 'arm64-v8a',
      variant: 'release',
    }),
    /channel must be one of/u,
  );
  assert.throws(
    () => androidReleaseAssetName({
      channel: 'stable',
      versionName: '../1.2.3',
      abi: 'arm64-v8a',
      variant: 'release',
    }),
    /versionName must contain only/u,
  );
  assert.throws(
    () => androidReleaseAssetName({
      channel: 'stable',
      versionName: testVersion,
      abi: 'armeabi-v7a',
      variant: 'release',
    }),
    /Unsupported Android release asset ABI/u,
  );
  assert.throws(
    () => androidReleaseAssetName({
      channel: 'stable',
      versionName: testVersion,
      abi: 'arm64-v8a',
      variant: 'benchmark',
    }),
    /Unsupported Android release asset variant/u,
  );
});

test('staging renames every built APK and drops stale staged assets', () => {
  const fixtureRoot = createFixtureRoot('sona-android-release-assets-stage-');
  const outputsDir = path.join(fixtureRoot, 'outputs', 'apk');
  const outputDir = path.join(fixtureRoot, 'outputs', 'release-assets');
  try {
    writeFile(path.join(outputsDir, 'debug', 'app-arm64-v8a-debug.apk'), 'arm-debug');
    writeFile(path.join(outputsDir, 'debug', 'app-x86_64-debug.apk'), 'x64-debug');
    writeFile(path.join(outputsDir, 'debug', 'output-metadata.json'), '{}');
    writeFile(path.join(outputsDir, 'release', 'app-arm64-v8a-release-unsigned.apk'), 'arm-release');
    writeFile(path.join(outputsDir, 'release', 'app-x86_64-release-unsigned.apk'), 'x64-release');
    writeFile(path.join(outputDir, 'Sona_0.0.1_arm64-v8a-release.apk'), 'stale');

    const staged = stageAndroidReleaseAssets({
      channel: 'nightly',
      versionName: testNightlyVersion,
      outputsDir,
      outputDir,
    });

    assert.deepEqual(staged.sort(), [
      'Sona-Nightly_1.2.3-nightly.7_arm64-v8a-debug.apk',
      'Sona-Nightly_1.2.3-nightly.7_arm64-v8a-release-unsigned.apk',
      'Sona-Nightly_1.2.3-nightly.7_x86_64-debug.apk',
      'Sona-Nightly_1.2.3-nightly.7_x86_64-release-unsigned.apk',
    ]);
    assert.deepEqual(fs.readdirSync(outputDir).sort(), staged.sort());
    assert.equal(
      fs.readFileSync(path.join(outputDir, 'Sona-Nightly_1.2.3-nightly.7_arm64-v8a-release-unsigned.apk'), 'utf8'),
      'arm-release',
    );
    assert.equal(
      fs.readFileSync(path.join(outputsDir, 'release', 'app-arm64-v8a-release-unsigned.apk'), 'utf8'),
      'arm-release',
    );
  } finally {
    fs.rmSync(fixtureRoot, { recursive: true, force: true });
  }
});

test('staging fails when the build produced no APKs', () => {
  const fixtureRoot = createFixtureRoot('sona-android-release-assets-empty-');
  const outputsDir = path.join(fixtureRoot, 'outputs', 'apk');
  try {
    writeFile(path.join(outputsDir, 'debug', 'output-metadata.json'), '{}');
    assert.throws(
      () => stageAndroidReleaseAssets({
        channel: 'stable',
        versionName: testVersion,
        outputsDir,
        outputDir: path.join(fixtureRoot, 'outputs', 'release-assets'),
      }),
      /No Android client APKs found/u,
    );
  } finally {
    fs.rmSync(fixtureRoot, { recursive: true, force: true });
  }
});

test('release asset verification resolves signing kind from the published file set', () => {
  const fixtureRoot = createFixtureRoot('sona-android-release-assets-verify-');
  const artifactsDir = path.join(fixtureRoot, 'all-artifacts');
  const assetPath = (abi, variant) => path.join(
    artifactsDir,
    androidReleaseAssetName({
      channel: 'stable',
      versionName: testVersion,
      abi,
      variant,
    }),
  );
  try {
    writeFile(assetPath('arm64-v8a', 'debug'), 'arm-debug');
    writeFile(assetPath('x86_64', 'debug'), 'x64-debug');
    writeFile(assetPath('arm64-v8a', 'release'), 'arm-release');
    writeFile(assetPath('x86_64', 'release'), 'x64-release');
    assert.equal(
      verifyAndroidReleaseAssets({ artifactsDir, channel: 'stable', versionName: testVersion }),
      'release',
    );

    fs.rmSync(assetPath('arm64-v8a', 'release'));
    fs.rmSync(assetPath('x86_64', 'release'));
    writeFile(assetPath('arm64-v8a', 'release-unsigned'), 'arm-unsigned');
    writeFile(assetPath('x86_64', 'release-unsigned'), 'x64-unsigned');
    assert.equal(
      verifyAndroidReleaseAssets({ artifactsDir, channel: 'stable', versionName: testVersion }),
      'debug',
    );

    fs.rmSync(assetPath('x86_64', 'release-unsigned'));
    assert.throws(
      () => verifyAndroidReleaseAssets({ artifactsDir, channel: 'stable', versionName: testVersion }),
      /Expected exactly one Sona_1\.2\.3_x86_64-release-unsigned\.apk, found 0/u,
    );

    writeFile(assetPath('x86_64', 'release-unsigned'), 'x64-unsigned');
    writeFile(path.join(artifactsDir, 'nested', 'Sona_1.2.3_x86_64-release-unsigned.apk'), 'duplicate');
    assert.throws(
      () => verifyAndroidReleaseAssets({ artifactsDir, channel: 'stable', versionName: testVersion }),
      /Expected exactly one Sona_1\.2\.3_x86_64-release-unsigned\.apk, found 2/u,
    );

    assert.throws(
      () => verifyAndroidReleaseAssets({ artifactsDir, channel: 'stable', versionName: '9.9.9' }),
      /Expected exactly one Sona_9\.9\.9_arm64-v8a-debug\.apk, found 0/u,
    );
  } finally {
    fs.rmSync(fixtureRoot, { recursive: true, force: true });
  }
});
