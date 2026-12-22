import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { repoRoot as sourceRepoRoot } from './test-support/repo-root.js';
import {
  node,
  writeTauriWrapperStubs,
} from './test-support/desktop-packaging-fixtures.js';

test('tauri wrapper passes generated config to build and bundle while dev preserves its base config', (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'sona-tauri-wrapper-'));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const repoRoot = root;
  const scriptsDir = path.join(repoRoot, 'platforms', 'desktop', 'scripts');
  fs.mkdirSync(scriptsDir, { recursive: true });
  fs.writeFileSync(path.join(repoRoot, 'package.json'), JSON.stringify({ type: 'module' }));
  for (const script of ['tauri.js', 'prepare-desktop-bundle.js']) {
    fs.copyFileSync(path.join(sourceRepoRoot, 'platforms', 'desktop', 'scripts', script), path.join(scriptsDir, script));
  }
  const target = 'test-wrapper-target';
  const customDevConfig = path.join(root, 'dev-tauri.conf.json');
  const { logPath, preparerPath, tauriBinary } = writeTauriWrapperStubs(root);
  fs.writeFileSync(customDevConfig, '{}');

  const run = (command, commandArgs = [], environment = {}) => {
    fs.rmSync(logPath, { force: true });
    const { MACOSX_DEPLOYMENT_TARGET: _ignored, CMAKE_PROJECT_ggml_INCLUDE: _ggml, ...baseEnvironment } = process.env;
    const result = spawnSync(
      node,
      [path.join(repoRoot, 'platforms', 'desktop', 'scripts', 'tauri.js'), command, ...commandArgs],
      {
        cwd: repoRoot,
        encoding: 'utf8',
        env: {
          ...baseEnvironment,
          SONA_TAURI_BINARY: tauriBinary,
          SONA_DESKTOP_BUNDLE_PREPARER: preparerPath,
          SONA_TAURI_ARGS_LOG: logPath,
          SHERPA_ONNX_LIB_DIR: path.join(root, 'source-runtime-libs'),
          ...environment,
        },
      },
    );
    assert.equal(result.status, 0, result.stderr || result.stdout);
    return JSON.parse(fs.readFileSync(logPath, 'utf8'));
  };

  const generatedConfig = path.join(
    repoRoot,
    'target',
    'desktop-bundle',
    target,
    'tauri.bundle.conf.json',
  );
  const macTarget = 'aarch64-apple-darwin';
  const linuxTarget = 'x86_64-unknown-linux-gnu';
  for (const command of ['build', 'bundle']) {
    const invocation = run(command, ['--target', target]);
    assert.deepEqual(invocation.args.slice(0, 3), [command, '--config', generatedConfig]);
  }
  const devInvocation = run('dev', ['--config', customDevConfig, '--help']);
  assert.deepEqual(devInvocation.args.slice(0, 3), ['dev', '--config', customDevConfig]);
  const windows = run('build', ['--target', 'x86_64-pc-windows-msvc']);
  const ggmlInclude = path.join('providers', 'asr', 'local', 'llama_cpp', 'ggml.cmake');
  assert.ok(fs.existsSync(path.join(sourceRepoRoot, ggmlInclude)));
  assert.equal(windows.preparedGgmlInclude, path.join(repoRoot, ggmlInclude));
  assert.equal(windows.ggmlInclude, windows.preparedGgmlInclude);
  const armWindows = run('build', ['--target', 'aarch64-pc-windows-msvc']);
  assert.equal(armWindows.preparedGgmlInclude, undefined);
  assert.equal(armWindows.ggmlInclude, undefined);
  const macInvocation = run('build', ['--target', macTarget]);
  assert.equal(
    macInvocation.sherpaLibDir,
    path.join(repoRoot, 'target', 'desktop-bundle', macTarget, 'runtime-libs'),
  );
  assert.equal(macInvocation.macosDeploymentTarget, '10.15');
  assert.equal(macInvocation.preparedMacosDeploymentTarget, '10.15');
  assert.equal(macInvocation.cmakeDisableFindPackageOpenSsl, 'TRUE');
  assert.equal(macInvocation.preparedCmakeDisableFindPackageOpenSsl, 'TRUE');
  const legacyMacInvocation = run(
    'build',
    ['--target', macTarget],
    { MACOSX_DEPLOYMENT_TARGET: '10.13' },
  );
  assert.equal(legacyMacInvocation.macosDeploymentTarget, '10.15');
  assert.equal(legacyMacInvocation.preparedMacosDeploymentTarget, '10.15');
  const customMacInvocation = run(
    'build',
    ['--target', macTarget],
    { MACOSX_DEPLOYMENT_TARGET: '12.0' },
  );
  assert.equal(customMacInvocation.macosDeploymentTarget, '12.0');
  assert.equal(customMacInvocation.preparedMacosDeploymentTarget, '12.0');
  const linuxInvocation = run(
    'build',
    ['--target', linuxTarget],
    { LD_LIBRARY_PATH: '/custom/system/lib' },
  );
  assert.equal(
    linuxInvocation.sherpaLibDir,
    path.join(repoRoot, 'target', 'desktop-bundle', linuxTarget, 'runtime-libs'),
  );
  assert.equal(
    linuxInvocation.ldLibraryPath,
    [
      path.join(repoRoot, 'target', 'desktop-bundle', linuxTarget, 'runtime-libs'),
      path.join(repoRoot, 'target', linuxTarget, 'release'),
      '/custom/system/lib',
    ].join(':'),
  );
  const tauriConfig = JSON.parse(
    fs.readFileSync(path.join(sourceRepoRoot, 'platforms', 'desktop', 'tauri.conf.json'), 'utf8'),
  );
  assert.equal(tauriConfig.bundle.macOS.minimumSystemVersion, '10.15');
});
