#!/usr/bin/env node
import { spawnSync } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  resolveAndroidClientBuildIdentity,
  verifyAndroidClientApk,
  verifyAndroidClientOutputMetadata,
} from './android-client-apk.js';

const __filename = fileURLToPath(import.meta.url);
const repoRoot = path.resolve(path.dirname(__filename), '..');
const clientProjectDir = path.join(repoRoot, 'platforms', 'android', 'client');
const managedGradleRunner = path.join(repoRoot, 'scripts', 'run-managed-gradle.js');
const defaultAndroidAbis = ['arm64-v8a', 'x86_64'];
const supportedAndroidAbis = new Set(defaultAndroidAbis);
const buildRelease = process.env.SONA_ANDROID_BUILD_RELEASE === 'true';
const releaseSigningEnvNames = [
  'SONA_ANDROID_KEYSTORE_PATH',
  'SONA_ANDROID_KEYSTORE_PASSWORD',
  'SONA_ANDROID_KEY_ALIAS',
  'SONA_ANDROID_KEY_PASSWORD',
];
const debugSigningEnvNames = [
  'SONA_ANDROID_DEBUG_KEYSTORE_PATH',
  'SONA_ANDROID_DEBUG_KEYSTORE_PASSWORD',
  'SONA_ANDROID_DEBUG_KEY_ALIAS',
  'SONA_ANDROID_DEBUG_KEY_PASSWORD',
];

function resolveSigningConfigured(kind, envNames) {
  const presentCount = envNames.filter((name) => Boolean(process.env[name]?.trim())).length;
  if (presentCount === 0) {
    return false;
  }
  if (presentCount !== envNames.length) {
    throw new Error(
      `Incomplete Android ${kind} signing configuration; set all of: ${envNames.join(', ')}`,
    );
  }
  return true;
}

const hasReleaseSigning = resolveSigningConfigured('release', releaseSigningEnvNames);
resolveSigningConfigured('debug', debugSigningEnvNames);
const apkVariants = [
  { outputDir: 'debug', fileSuffix: 'debug' },
];
if (buildRelease) {
  apkVariants.push({
    outputDir: 'release',
    fileSuffix: hasReleaseSigning ? 'release' : 'release-unsigned',
  });
}

function run(command, args, options = {}) {
  const result = spawnSync(command, args, {
    cwd: options.cwd ?? repoRoot,
    env: options.env ?? process.env,
    stdio: 'inherit',
  });
  if (result.error) {
    throw result.error;
  }
  if (result.status !== 0) {
    throw new Error(`${command} ${args.join(' ')} failed with exit code ${result.status}`);
  }
}

function splitList(value) {
  return value
    .split(',')
    .map((item) => item.trim())
    .filter(Boolean);
}

function selectedAndroidAbis(value) {
  const abis = [...new Set(splitList(value))];
  if (abis.length === 0) {
    throw new Error('SONA_ANDROID_ABIS must select at least one Android ABI');
  }
  for (const abi of abis) {
    if (!supportedAndroidAbis.has(abi)) {
      throw new Error(`Android client does not deliver an APK for ABI ${abi}`);
    }
  }
  return abis;
}

const defaultAndroidAbiList = defaultAndroidAbis.join(',');
const gradleEnv = {
  ...process.env,
  SONA_ANDROID_ABIS: process.env.SONA_ANDROID_ABIS ?? 'arm64-v8a,x86_64',
};
const androidAbis = selectedAndroidAbis(gradleEnv.SONA_ANDROID_ABIS ?? defaultAndroidAbiList);
const buildIdentity = resolveAndroidClientBuildIdentity(gradleEnv);

const gradleArgs = [
  '--no-daemon',
  ':application:test',
  ':adapters:android:testDebugUnitTest',
  ':adapters:uniffi:testDebugUnitTest',
  ':adapters:android:assembleDebugAndroidTest',
  ':adapters:android:lintDebug',
  ':app:testDebugUnitTest',
  ':app:assembleDebug',
  ':app:lintDebug',
];
if (buildRelease) {
  gradleArgs.push(':app:assembleRelease');
}

run(process.execPath, [
  managedGradleRunner,
  '--project-dir',
  clientProjectDir,
  '--',
  ...gradleArgs,
  '--quiet',
], { env: gradleEnv });

for (const variant of apkVariants) {
  const apkOutputDir = path.join(
    clientProjectDir,
    'app',
    'build',
    'outputs',
    'apk',
    variant.outputDir,
  );
  verifyAndroidClientOutputMetadata(
    path.join(apkOutputDir, 'output-metadata.json'),
    {
      applicationId: buildIdentity.applicationId,
      variantName: variant.outputDir,
      versionCode: buildIdentity.versionCode,
      versionName: buildIdentity.versionName,
      abis: androidAbis,
      fileSuffix: variant.fileSuffix,
    },
  );
  for (const abi of androidAbis) {
    const apkPath = path.join(apkOutputDir, `app-${abi}-${variant.fileSuffix}.apk`);
    verifyAndroidClientApk(apkPath, abi);
    console.log(`Verified Sona Android ${abi} ${variant.outputDir} client at ${apkPath}`);
  }
}
