#!/usr/bin/env node
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  findFirstVersionHeading,
  generateDraftMarkdown,
  prepareVersionSection,
  upsertVersionSection,
} from './changelog.js';

const scriptsDir = path.dirname(fileURLToPath(import.meta.url));
const defaultRepoRoot = path.resolve(scriptsDir, '..');

export function parseSemver(versionString) {
  const normalized = String(versionString ?? '').trim().replace(/^v/u, '');
  const match = /^(\d+)\.(\d+)\.(\d+)$/u.exec(normalized);
  if (!match) {
    throw new Error(
      `Invalid version "${versionString}". Expected semantic version in X.Y.Z format (e.g. 0.8.2)`,
    );
  }
  return {
    major: Number(match[1]),
    minor: Number(match[2]),
    patch: Number(match[3]),
    version: `${match[1]}.${match[2]}.${match[3]}`,
  };
}

export function computeNextVersion(currentVersion, bumpType) {
  const parsed = parseSemver(currentVersion);
  switch (bumpType) {
    case 'patch':
      return `${parsed.major}.${parsed.minor}.${parsed.patch + 1}`;
    case 'minor':
      return `${parsed.major}.${parsed.minor + 1}.0`;
    case 'major':
      return `${parsed.major + 1}.0.0`;
    default:
      return parseSemver(bumpType).version;
  }
}

export function updateJsonFile(filePath, updater) {
  const raw = fs.readFileSync(filePath, 'utf8');
  const json = JSON.parse(raw);
  updater(json);
  fs.writeFileSync(filePath, `${JSON.stringify(json, null, 2)}\n`, 'utf8');
}

export function replaceInFile(filePath, regex, replacement) {
  const content = fs.readFileSync(filePath, 'utf8');
  if (!regex.test(content)) {
    throw new Error(`Pattern ${regex} not found in ${filePath}`);
  }
  const updated = content.replace(regex, replacement);
  fs.writeFileSync(filePath, updated, 'utf8');
}

export function bumpVersionFiles(targetVersionInput, options = {}) {
  const root = options.repoRoot ?? defaultRepoRoot;
  const rootPackageJsonPath = path.join(root, 'package.json');
  const currentVersion = JSON.parse(fs.readFileSync(rootPackageJsonPath, 'utf8')).version;
  const targetVersion = computeNextVersion(currentVersion, targetVersionInput);

  // 1. Root package.json
  updateJsonFile(rootPackageJsonPath, (json) => {
    json.version = targetVersion;
  });

  // 2. Cargo.toml
  const cargoTomlPath = path.join(root, 'Cargo.toml');
  replaceInFile(
    cargoTomlPath,
    /(\[workspace\.package\][\s\S]*?\nversion\s*=\s*)"[^"]+"/u,
    `$1"${targetVersion}"`,
  );

  // 3. Desktop frontend package.json
  const frontendPackageJsonPath = path.join(root, 'platforms', 'desktop', 'frontend', 'package.json');
  updateJsonFile(frontendPackageJsonPath, (json) => {
    json.version = targetVersion;
  });

  // 4. Desktop tauri.conf.json
  const tauriConfPath = path.join(root, 'platforms', 'desktop', 'tauri.conf.json');
  replaceInFile(
    tauriConfPath,
    /(^\s*"version"\s*:\s*)"[^"]+"/mu,
    `$1"${targetVersion}"`,
  );

  // 5. Android app build.gradle.kts
  const androidAppGradlePath = path.join(root, 'platforms', 'android', 'client', 'app', 'build.gradle.kts');
  replaceInFile(
    androidAppGradlePath,
    /(val sonaFallbackSemver\s*=\s*")[^"]+(")/u,
    `$1${targetVersion}$2`,
  );

  // 6. Android sample-consumer gradle.properties
  const sampleConsumerGradlePropertiesPath = path.join(
    root,
    'platforms', 'android', 'sample-consumer', 'gradle.properties',
  );
  replaceInFile(
    sampleConsumerGradlePropertiesPath,
    /(^SONA_VERSION\s*=\s*)[^\r\n]+/mu,
    `$1${targetVersion}`,
  );

  return {
    previousVersion: currentVersion,
    targetVersion,
  };
}

function inspectReleaseTags(repoRoot, previousVersion) {
  const res = spawnSync('git', ['tag', '--list', 'v*'], {
    cwd: repoRoot,
    encoding: 'utf8',
  });
  if (res.status !== 0) {
    return { hasAnyTags: false, hasPreviousTag: false };
  }
  const tags = new Set(
    (res.stdout ?? '').split(/\r?\n/u).map((line) => line.trim()).filter(Boolean),
  );
  return {
    hasAnyTags: tags.size > 0,
    hasPreviousTag: tags.has(`v${previousVersion}`),
  };
}

function parseRenameFromOption(argv) {
  const idx = argv.indexOf('--rename-from');
  if (idx === -1) {
    return { renameFrom: null, valueIndex: -1 };
  }
  const value = argv[idx + 1];
  if (!value || value.startsWith('--')) {
    throw new Error('--rename-from requires a version value');
  }
  return { renameFrom: parseSemver(value).version, valueIndex: idx + 1 };
}

export function runCli(argv = process.argv.slice(2), options = {}) {
  const { renameFrom: explicitRenameFrom, valueIndex: renameValueIndex } = parseRenameFromOption(argv);
  const args = argv.filter((arg, idx) => !arg.startsWith('--') && idx !== renameValueIndex);
  const noCargoCheck = argv.includes('--no-cargo-check');
  const noVerify = argv.includes('--no-verify');
  const noChangelog = argv.includes('--no-changelog');
  const shouldDraft = argv.includes('--draft');
  const root = options.repoRoot ?? defaultRepoRoot;

  if (args.length === 0) {
    console.error(
      'Usage: node scripts/bump-version.js <new-version | patch | minor | major> [--no-cargo-check] [--no-verify] [--no-changelog] [--draft] [--rename-from <X.Y.Z>]',
    );
    process.exit(1);
  }

  const targetInput = args[0];
  const { previousVersion, targetVersion } = bumpVersionFiles(targetInput, { repoRoot: root });

  console.log(`Updated metadata from ${previousVersion} to ${targetVersion} in 6 configuration files.`);

  const changelogPath = path.join(root, 'CHANGELOG.md');
  if (!noChangelog && fs.existsSync(changelogPath)) {
    const existing = fs.readFileSync(changelogPath, 'utf8');
    if (shouldDraft) {
      console.log(`Drafting CHANGELOG.md section for ${targetVersion}...`);
      try {
        const { fromRef, markdown } = generateDraftMarkdown(root, { version: targetVersion });
        const result = upsertVersionSection(existing, targetVersion, markdown);
        if (result.updated) {
          fs.writeFileSync(changelogPath, result.content, 'utf8');
          console.log(`Updated CHANGELOG.md for v${targetVersion} (since ${fromRef}).`);
        } else {
          console.log(
            `Skipped CHANGELOG.md: section v${targetVersion} already exists (omit --write via changelog:draft to review).`,
          );
        }
      } catch {
        console.warn('Warning: Could not draft CHANGELOG.md automatically (git history may be unavailable).');
      }
    } else {
      let renameFrom = explicitRenameFrom;
      if (!renameFrom) {
        const firstHeading = findFirstVersionHeading(existing);
        if (firstHeading && firstHeading.version === previousVersion) {
          const { hasAnyTags, hasPreviousTag } = inspectReleaseTags(root, previousVersion);
          if (hasAnyTags && !hasPreviousTag) {
            renameFrom = previousVersion;
          }
        }
      }
      const result = prepareVersionSection(existing, targetVersion, { renameFrom });
      if (result.updated) {
        fs.writeFileSync(changelogPath, result.content, 'utf8');
        if (result.reason === 'renamed') {
          console.log(`Renamed CHANGELOG.md section [${result.renamedFrom}] -> [${targetVersion}].`);
        } else {
          console.log(`Added empty CHANGELOG.md section [${targetVersion}].`);
        }
      } else {
        console.log(`Kept existing CHANGELOG.md section [${targetVersion}].`);
      }
    }
  }

  if (!noCargoCheck) {
    console.log('Synchronizing Cargo.lock via `cargo check --workspace --tests`...');
    const cargoResult = spawnSync('cargo', ['check', '--workspace', '--tests'], {
      cwd: root,
      stdio: 'inherit',
    });
    if (cargoResult.status !== 0) {
      console.error('Failed to synchronize Cargo.lock');
      process.exit(cargoResult.status ?? 1);
    }
  }

  if (!noVerify) {
    console.log('Verifying version consistency...');
    const testResult = spawnSync(
      process.execPath,
      ['--test', 'scripts/version-consistency.test.js'],
      {
        cwd: root,
        stdio: 'inherit',
      },
    );
    if (testResult.status !== 0) {
      console.error('Version consistency verification failed');
      process.exit(testResult.status ?? 1);
    }
  }

  console.log(`\n✔ Successfully bumped Sona from ${previousVersion} to ${targetVersion}`);
  console.log('Suggested next commands:');
  console.log(`  git commit -am "chore: bump version to ${targetVersion}"`);
  console.log(`  # When ready to release v${targetVersion}:`);
  console.log(`  #   pnpm run changelog:draft -- --version ${targetVersion}`);
  console.log(`  #   git tag v${targetVersion}\n`);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) {
  runCli();
}
