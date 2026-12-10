#!/usr/bin/env node
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { resolveAndroidClientBuildInfo } from './android-client-apk.js';

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const apkOutputsDir = path.join(
  repoRoot,
  'platforms',
  'android',
  'client',
  'app',
  'build',
  'outputs',
  'apk',
);
const stagingDir = path.join(
  repoRoot,
  'platforms',
  'android',
  'client',
  'app',
  'build',
  'outputs',
  'release-assets',
);
const supportedAbis = ['arm64-v8a', 'x86_64'];
const supportedChannels = new Set(['stable', 'nightly', 'ci', 'dev']);
const supportedVariants = new Set(['debug', 'release', 'release-unsigned']);
const versionNamePattern = /^[0-9A-Za-z.+_-]+$/u;
const builtApkPattern = /^app-(.+)-(debug|release|release-unsigned)\.apk$/u;

function androidReleaseAssetName({ channel, versionName, abi, variant }) {
  const normalizedChannel = String(channel ?? '').trim().toLowerCase();
  if (!supportedChannels.has(normalizedChannel)) {
    throw new Error('Android release asset channel must be one of: stable, nightly, ci, dev');
  }
  const normalizedVersionName = String(versionName ?? '').trim();
  if (!versionNamePattern.test(normalizedVersionName)) {
    throw new Error(
      'Android release asset versionName must contain only letters, digits, ".", "+", "-", and "_"',
    );
  }
  if (!supportedAbis.includes(abi)) {
    throw new Error(`Unsupported Android release asset ABI: ${abi}`);
  }
  if (!supportedVariants.has(variant)) {
    throw new Error(`Unsupported Android release asset variant: ${variant}`);
  }
  const productName = normalizedChannel === 'nightly' ? 'Sona-Nightly' : 'Sona';
  return `${productName}_${normalizedVersionName}_${abi}-${variant}.apk`;
}

function stageAndroidReleaseAssets({
  channel,
  versionName,
  outputsDir = apkOutputsDir,
  outputDir = stagingDir,
}) {
  if (!fs.existsSync(outputsDir)) {
    throw new Error(`Android APK outputs directory does not exist: ${outputsDir}`);
  }

  fs.rmSync(outputDir, { recursive: true, force: true });
  fs.mkdirSync(outputDir, { recursive: true });

  const staged = [];
  for (const entry of fs.readdirSync(outputsDir, { withFileTypes: true })) {
    if (!entry.isDirectory()) {
      continue;
    }
    const variantDir = path.join(outputsDir, entry.name);
    for (const fileName of fs.readdirSync(variantDir)) {
      const match = builtApkPattern.exec(fileName);
      if (!match) {
        continue;
      }
      const [, abi, variant] = match;
      const assetName = androidReleaseAssetName({ channel, versionName, abi, variant });
      fs.copyFileSync(path.join(variantDir, fileName), path.join(outputDir, assetName));
      staged.push(assetName);
    }
  }
  if (staged.length === 0) {
    throw new Error(`No Android client APKs found under ${outputsDir}`);
  }
  return staged;
}

function countArtifactFileNames(artifactsDir) {
  const counts = new Map();
  const queue = [artifactsDir];
  while (queue.length > 0) {
    const currentDir = queue.shift();
    for (const entry of fs.readdirSync(currentDir, { withFileTypes: true })) {
      const fullPath = path.join(currentDir, entry.name);
      if (entry.isDirectory()) {
        queue.push(fullPath);
      } else if (entry.isFile()) {
        counts.set(entry.name, (counts.get(entry.name) ?? 0) + 1);
      }
    }
  }
  return counts;
}

function verifyAndroidReleaseAssets({ artifactsDir, channel, versionName }) {
  const resolvedDir = path.resolve(artifactsDir);
  if (!fs.existsSync(resolvedDir)) {
    throw new Error(`Android artifacts directory does not exist: ${resolvedDir}`);
  }

  const counts = countArtifactFileNames(resolvedDir);
  const assetName = (abi, variant) => androidReleaseAssetName({ channel, versionName, abi, variant });
  const requireSingle = (name) => {
    const count = counts.get(name) ?? 0;
    if (count !== 1) {
      throw new Error(`Expected exactly one ${name}, found ${count}`);
    }
  };

  for (const abi of supportedAbis) {
    requireSingle(assetName(abi, 'debug'));
  }
  if (supportedAbis.every((abi) => counts.get(assetName(abi, 'release')) === 1)) {
    return 'release';
  }
  for (const abi of supportedAbis) {
    requireSingle(assetName(abi, 'release-unsigned'));
  }
  return 'debug';
}

function optionValue(args, name) {
  const index = args.indexOf(name);
  if (index === -1 || !args[index + 1] || args[index + 1].startsWith('--')) {
    throw new Error(`${name} requires a value`);
  }
  return args[index + 1];
}

function runCli(args = process.argv.slice(2)) {
  const [command, ...commandArgs] = args;
  if (command === 'stage') {
    const buildInfo = resolveAndroidClientBuildInfo();
    for (const assetName of stageAndroidReleaseAssets({
      channel: buildInfo.channel,
      versionName: buildInfo.versionName,
    })) {
      process.stdout.write(`${assetName}\n`);
    }
    return;
  }
  if (command === 'verify') {
    const signing = verifyAndroidReleaseAssets({
      artifactsDir: optionValue(commandArgs, '--artifacts-dir'),
      channel: optionValue(commandArgs, '--channel'),
      versionName: optionValue(commandArgs, '--version-name'),
    });
    process.stdout.write(`${signing}\n`);
    return;
  }
  throw new Error('Expected stage or verify command');
}

const isDirectExecution = process.argv[1]
  && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isDirectExecution) {
  try {
    runCli();
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}

export {
  androidReleaseAssetName,
  stageAndroidReleaseAssets,
  verifyAndroidReleaseAssets,
};
