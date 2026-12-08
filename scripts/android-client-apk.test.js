import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';

const projectVersion = JSON.parse(
  fs.readFileSync(new URL('../package.json', import.meta.url), 'utf8'),
).version;
const testVersion = '1.2.3';
const testNightlyVersion = `${testVersion}-123`;

async function loadAndroidClientVerifier() {
  try {
    return await import('./android-client-apk.js');
  } catch (error) {
    assert.fail(`Android client APK verifier module is unavailable: ${error.message}`);
  }
}

function createOutputMetadata({
  applicationId,
  variantName,
  versionCode,
  versionName,
  abis,
  fileSuffix,
}) {
  return {
    version: 3,
    artifactType: {
      type: 'APK',
      kind: 'Directory',
    },
    applicationId,
    variantName,
    elements: abis.map((abi) => ({
      type: 'SINGLE',
      filters: [
        {
          filterType: 'ABI',
          value: abi,
        },
      ],
      attributes: [],
      versionCode,
      versionName,
      outputFile: `app-${abi}-${fileSuffix}.apk`,
    })),
    elementType: 'File',
  };
}

function createStoredZip(entryNames) {
  const localEntries = [];
  const centralEntries = [];
  let localOffset = 0;

  for (const entryName of entryNames) {
    const name = Buffer.from(entryName, 'utf8');
    const local = Buffer.alloc(30 + name.length);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4);
    local.writeUInt16LE(name.length, 26);
    name.copy(local, 30);
    localEntries.push(local);

    const central = Buffer.alloc(46 + name.length);
    central.writeUInt32LE(0x02014b50, 0);
    central.writeUInt16LE(20, 4);
    central.writeUInt16LE(20, 6);
    central.writeUInt16LE(name.length, 28);
    central.writeUInt32LE(localOffset, 42);
    name.copy(central, 46);
    centralEntries.push(central);
    localOffset += local.length;
  }

  const centralDirectory = Buffer.concat(centralEntries);
  const eocd = Buffer.alloc(22);
  eocd.writeUInt32LE(0x06054b50, 0);
  eocd.writeUInt16LE(entryNames.length, 8);
  eocd.writeUInt16LE(entryNames.length, 10);
  eocd.writeUInt32LE(centralDirectory.length, 12);
  eocd.writeUInt32LE(localOffset, 16);
  return Buffer.concat([...localEntries, centralDirectory, eocd]);
}

test('APK verification rejects every required native library under a foreign ABI', async () => {
  const { verifyAndroidClientApk } = await loadAndroidClientVerifier();

  const fixtureRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'sona-client-apk-'));
  const apkPath = path.join(fixtureRoot, 'app-arm64-v8a-debug.apk');
  const requiredLibraries = [
    'libsona_uniffi_bind.so',
    'libsherpa-onnx-c-api.so',
    'libonnxruntime.so',
  ];
  const validEntries = requiredLibraries.map((library) => `lib/arm64-v8a/${library}`);

  try {
    fs.writeFileSync(apkPath, createStoredZip(validEntries));
    assert.doesNotThrow(() => verifyAndroidClientApk(apkPath, 'arm64-v8a'));

    for (const library of requiredLibraries) {
      fs.writeFileSync(
        apkPath,
        createStoredZip([...validEntries, `lib/x86_64/${library}`]),
      );
      assert.throws(
        () => verifyAndroidClientApk(apkPath, 'arm64-v8a'),
        new RegExp(`Unexpected lib/x86_64/${library.replaceAll('.', '\\.')}`, 'u'),
      );
    }

    fs.writeFileSync(
      apkPath,
      createStoredZip([...validEntries, 'lib/armeabi-v7a/libonnxruntime.so']),
    );
    assert.throws(
      () => verifyAndroidClientApk(apkPath, 'arm64-v8a'),
      /Unexpected lib\/armeabi-v7a\/libonnxruntime\.so/u,
    );
  } finally {
    fs.rmSync(fixtureRoot, { recursive: true, force: true });
  }
});

test('Android build identity aligns channel and version defaults with desktop build info', async () => {
  const {
    resolveAndroidClientBuildIdentity,
    resolveAndroidClientBuildInfo,
  } = await loadAndroidClientVerifier();
  const escapedVersion = projectVersion.replaceAll('.', '\\.');

  const localDev = resolveAndroidClientBuildIdentity({});
  assert.equal(localDev.channel, 'dev');
  assert.equal(localDev.applicationId, 'com.sona.android');
  assert.equal(localDev.appName, 'Sona');
  assert.equal(localDev.versionCode, 1);
  assert.match(
    localDev.versionName,
    new RegExp(`^${escapedVersion}\\+dev\\.(?:[0-9a-f]+|unknown)(?:\\.dirty)?$`, 'u'),
  );

  const devBuildInfo = resolveAndroidClientBuildInfo({
    SONA_COMMIT_SHA: 'abc1234',
    SONA_IS_DIRTY: 'false',
  });
  assert.match(devBuildInfo.buildTimestamp, /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$/u);
  assert.deepEqual(devBuildInfo, {
    channel: 'dev',
    applicationId: 'com.sona.android',
    appName: 'Sona',
    versionCode: 1,
    versionName: `${projectVersion}+dev.abc1234`,
    semver: projectVersion,
    commitSha: 'abc1234',
    isDirty: false,
    buildNumber: null,
    buildTimestamp: devBuildInfo.buildTimestamp,
    displayVersion: `${projectVersion}+dev.abc1234`,
    isUpdateSupported: false,
  });

  assert.deepEqual(resolveAndroidClientBuildIdentity({
    CI: 'true',
    GITHUB_RUN_NUMBER: '42',
    SONA_COMMIT_SHA: 'abc1234',
  }), {
    channel: 'ci',
    applicationId: 'com.sona.android',
    appName: 'Sona',
    versionCode: 42,
    versionName: `${projectVersion}+ci.42.abc1234`,
  });

  assert.deepEqual(resolveAndroidClientBuildIdentity({
    GITHUB_REF: `refs/tags/v${projectVersion}`,
    CI: 'true',
    GITHUB_RUN_NUMBER: '77',
  }), {
    channel: 'stable',
    applicationId: 'com.sona.android',
    appName: 'Sona',
    versionCode: 77,
    versionName: projectVersion,
  });

  assert.deepEqual(resolveAndroidClientBuildIdentity({
    SONA_ANDROID_CHANNEL: ' nightly ',
    SONA_ANDROID_VERSION_CODE: '123',
    SONA_ANDROID_VERSION_NAME: ` ${testNightlyVersion} `,
  }), {
    channel: 'nightly',
    applicationId: 'com.sona.android.nightly',
    appName: 'Sona Nightly',
    versionCode: 123,
    versionName: testNightlyVersion,
  });
  assert.deepEqual(resolveAndroidClientBuildIdentity({
    SONA_ANDROID_CHANNEL: 'ci',
    SONA_ANDROID_VERSION_NAME: '0.9.8+ci.12.abcdef1',
  }), {
    channel: 'ci',
    applicationId: 'com.sona.android',
    appName: 'Sona',
    versionCode: 1,
    versionName: '0.9.8+ci.12.abcdef1',
  });

  assert.deepEqual(resolveAndroidClientBuildIdentity({
    SONA_ANDROID_CHANNEL: 'dev',
    SONA_ANDROID_VERSION_NAME: '0.9.8+dev.abcdef1.dirty',
  }), {
    channel: 'dev',
    applicationId: 'com.sona.android',
    appName: 'Sona',
    versionCode: 1,
    versionName: '0.9.8+dev.abcdef1.dirty',
  });
});

test('Android build identity rejects invalid channel and version values', async () => {
  const { resolveAndroidClientBuildIdentity } = await loadAndroidClientVerifier();

  assert.throws(
    () => resolveAndroidClientBuildIdentity({ SONA_ANDROID_CHANNEL: 'preview' }),
    /SONA_ANDROID_CHANNEL must be one of/u,
  );
  assert.throws(
    () => resolveAndroidClientBuildIdentity({
      SONA_ANDROID_CHANNEL: 'nightly',
      SONA_ANDROID_VERSION_CODE: '123',
    }),
    /SONA_ANDROID_VERSION_NAME is required for nightly builds/u,
  );
  assert.throws(
    () => resolveAndroidClientBuildIdentity({
      SONA_ANDROID_CHANNEL: 'nightly',
      SONA_ANDROID_VERSION_NAME: testNightlyVersion,
    }),
    /SONA_ANDROID_VERSION_CODE is required for nightly builds/u,
  );
  for (const versionCode of ['0', '1.5', '2100000001']) {
    assert.throws(
      () => resolveAndroidClientBuildIdentity({
        SONA_ANDROID_CHANNEL: 'nightly',
        SONA_ANDROID_VERSION_CODE: versionCode,
        SONA_ANDROID_VERSION_NAME: testNightlyVersion,
      }),
      /SONA_ANDROID_VERSION_CODE must be an integer from 1 to 2100000000/u,
    );
  }
});

test('Android output metadata verification checks channel identity and every APK', async () => {
  const { verifyAndroidClientOutputMetadata } = await loadAndroidClientVerifier();
  const fixtureRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'sona-client-metadata-'));
  const metadataPath = path.join(fixtureRoot, 'output-metadata.json');
  const stableMetadata = createOutputMetadata({
    applicationId: 'com.sona.android',
    variantName: 'debug',
    versionCode: 1,
    versionName: testVersion,
    abis: ['arm64-v8a', 'x86_64'],
    fileSuffix: 'debug',
  });

  try {
    fs.writeFileSync(metadataPath, JSON.stringify(stableMetadata));
    assert.doesNotThrow(() => verifyAndroidClientOutputMetadata(metadataPath, {
      applicationId: 'com.sona.android',
      variantName: 'debug',
      versionCode: 1,
      versionName: testVersion,
      abis: ['arm64-v8a', 'x86_64'],
      fileSuffix: 'debug',
    }));

    const nightlyMetadata = createOutputMetadata({
      applicationId: 'com.sona.android.nightly',
      variantName: 'release',
      versionCode: 123,
      versionName: testNightlyVersion,
      abis: ['arm64-v8a'],
      fileSuffix: 'release-unsigned',
    });
    fs.writeFileSync(metadataPath, JSON.stringify(nightlyMetadata));
    assert.doesNotThrow(() => verifyAndroidClientOutputMetadata(metadataPath, {
      applicationId: 'com.sona.android.nightly',
      variantName: 'release',
      versionCode: 123,
      versionName: testNightlyVersion,
      abis: ['arm64-v8a'],
      fileSuffix: 'release-unsigned',
    }));

    assert.throws(
      () => verifyAndroidClientOutputMetadata(metadataPath, {
        applicationId: 'com.sona.android',
        variantName: 'release',
        versionCode: 123,
        versionName: testNightlyVersion,
        abis: ['arm64-v8a'],
        fileSuffix: 'release-unsigned',
      }),
      /Expected Android applicationId com\.sona\.android, found com\.sona\.android\.nightly/u,
    );

    const missingAbiMetadata = {
      ...nightlyMetadata,
      elements: [],
    };
    fs.writeFileSync(metadataPath, JSON.stringify(missingAbiMetadata));
    assert.throws(
      () => verifyAndroidClientOutputMetadata(metadataPath, {
        applicationId: 'com.sona.android.nightly',
        variantName: 'release',
        versionCode: 123,
        versionName: testNightlyVersion,
        abis: ['arm64-v8a'],
        fileSuffix: 'release-unsigned',
      }),
      /Expected output metadata for 1 Android ABI, found 0/u,
    );
  } finally {
    fs.rmSync(fixtureRoot, { recursive: true, force: true });
  }
});

test('Android CI signing configuration covers release and debug keystores safely', () => {
  const repoRoot = path.resolve(path.dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/u, '$1')), '..');
  const workflow = fs.readFileSync(path.join(repoRoot, '.github', 'workflows', 'android-client.yml'), 'utf8');
  const appGradle = fs.readFileSync(path.join(repoRoot, 'platforms', 'android', 'client', 'app', 'build.gradle.kts'), 'utf8');
  const verifier = fs.readFileSync(path.join(repoRoot, 'scripts', 'verify-android-client.js'), 'utf8');
  const gitignore = fs.readFileSync(path.join(repoRoot, '.gitignore'), 'utf8');

  for (const secretName of [
    'ANDROID_KEYSTORE_BASE64',
    'ANDROID_KEYSTORE_PASSWORD',
    'ANDROID_KEY_ALIAS',
    'ANDROID_KEY_PASSWORD',
    'ANDROID_DEBUG_KEYSTORE_BASE64',
    'ANDROID_DEBUG_KEYSTORE_PASSWORD',
    'ANDROID_DEBUG_KEY_ALIAS',
    'ANDROID_DEBUG_KEY_PASSWORD',
  ]) {
    assert.equal(workflow.includes(secretName), true, `missing workflow secret: ${secretName}`);
  }
  assert.match(workflow, /tr -d '\[:space:\]' \| base64 --decode/u);
  assert.match(workflow, /keytool -list/u);
  assert.match(workflow, /Incomplete Android \$\{kind\} signing secrets/u);

  for (const envName of [
    'SONA_ANDROID_KEYSTORE_PATH',
    'SONA_ANDROID_KEYSTORE_PASSWORD',
    'SONA_ANDROID_KEY_ALIAS',
    'SONA_ANDROID_KEY_PASSWORD',
    'SONA_ANDROID_DEBUG_KEYSTORE_PATH',
    'SONA_ANDROID_DEBUG_KEYSTORE_PASSWORD',
    'SONA_ANDROID_DEBUG_KEY_ALIAS',
    'SONA_ANDROID_DEBUG_KEY_PASSWORD',
  ]) {
    assert.equal(appGradle.includes(envName), true, `missing Gradle signing env: ${envName}`);
    assert.equal(verifier.includes(envName), true, `missing verifier signing env: ${envName}`);
  }
  assert.match(appGradle, /Incomplete Android \$kind signing configuration/u);
  assert.match(appGradle, /getByName\("debug"\)/u);
  assert.match(verifier, /Incomplete Android \$\{kind\} signing configuration/u);

  const gitignoreLines = gitignore.split(/\r?\n/u).map((line) => line.trim());
  for (const pattern of ['*.jks', '*.keystore', '*.p12']) {
    assert.equal(gitignoreLines.includes(pattern), true, `missing .gitignore pattern: ${pattern}`);
  }
});
