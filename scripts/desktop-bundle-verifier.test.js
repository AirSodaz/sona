import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import test from 'node:test';
import { repoRoot } from './test-support/repo-root.js';
import {
  makeTempRepo,
  node,
  runtimeLibraryNames,
  writeCanonicalAppBundle,
  writeGeneratedBundleConfig,
  writeRuntimeLibraries,
} from './test-support/desktop-packaging-fixtures.js';

test('tauri bundle verification inspects canonical native app locations', () => {
  for (const target of [
    'x86_64-pc-windows-msvc',
    'aarch64-apple-darwin',
    'x86_64-unknown-linux-gnu',
  ]) {
    const root = makeTempRepo();
    const stagingRoot = path.join(root, 'target', 'desktop-bundle', target);
    const sidecarsDir = path.join(stagingRoot, 'sidecars');
    const runtimeLibDir = path.join(stagingRoot, 'runtime-libs');
    const configPath = path.join(stagingRoot, 'tauri.bundle.conf.json');
    fs.mkdirSync(sidecarsDir, { recursive: true });
    fs.mkdirSync(runtimeLibDir, { recursive: true });
    fs.writeFileSync(path.join(sidecarsDir, `ffmpeg-${target}${target.includes('windows') ? '.exe' : ''}`), 'ffmpeg');
    fs.writeFileSync(path.join(sidecarsDir, `sona-cli-${target}${target.includes('windows') ? '.exe' : ''}`), 'cli');
    fs.writeFileSync(path.join(sidecarsDir, `sona-mcp-${target}${target.includes('windows') ? '.exe' : ''}`), 'mcp');
    writeRuntimeLibraries(runtimeLibDir, target);
    writeGeneratedBundleConfig(configPath, target, sidecarsDir, runtimeLibDir);
    writeCanonicalAppBundle(root, target);

    const result = spawnSync(
      node,
      [
        path.join(repoRoot, 'platforms', 'desktop', 'scripts', 'verify-tauri-bundle.js'),
        '--repo-root',
        root,
        '--target',
        target,
        '--config',
        configPath,
      ],
      { cwd: repoRoot, encoding: 'utf8' },
    );

    assert.equal(result.status, 0, result.stderr || result.stdout);
    assert.match(result.stdout, /Verified canonical app bundle/u);
  }
});

test('tauri bundle verification accepts an explicit native Windows bundle root', () => {
  const target = 'x86_64-pc-windows-msvc';
  const root = makeTempRepo();
  const releaseDir = path.join(root, 'target', 'release');
  const stagingRoot = path.join(root, 'target', 'desktop-bundle', target);
  const sidecarsDir = path.join(stagingRoot, 'sidecars');
  const runtimeLibDir = path.join(stagingRoot, 'runtime-libs');
  const configPath = path.join(stagingRoot, 'tauri.bundle.conf.json');
  fs.mkdirSync(sidecarsDir, { recursive: true });
  fs.mkdirSync(runtimeLibDir, { recursive: true });
  fs.writeFileSync(path.join(sidecarsDir, `ffmpeg-${target}.exe`), 'ffmpeg');
  fs.writeFileSync(path.join(sidecarsDir, `sona-cli-${target}.exe`), 'cli');
  fs.writeFileSync(path.join(sidecarsDir, `sona-mcp-${target}.exe`), 'mcp');
  writeRuntimeLibraries(runtimeLibDir, target);
  writeGeneratedBundleConfig(configPath, target, sidecarsDir, runtimeLibDir);
  writeCanonicalAppBundle(root, target, releaseDir);

  const result = spawnSync(
    node,
    [
      path.join(repoRoot, 'platforms', 'desktop', 'scripts', 'verify-tauri-bundle.js'),
      '--repo-root',
      root,
      '--target',
      target,
      '--config',
      configPath,
      '--bundle-root',
      path.join(releaseDir, 'bundle'),
    ],
    { cwd: repoRoot, encoding: 'utf8' },
  );

  assert.equal(result.status, 0, result.stderr || result.stdout);
  assert.match(result.stdout, /Verified canonical app bundle/u);
});

test('tauri bundle verification omits llama.cpp libraries for static Linux builds', () => {
  const target = 'x86_64-unknown-linux-gnu';
  const root = makeTempRepo();
  const stagingRoot = path.join(root, 'target', 'desktop-bundle', target);
  const sidecarsDir = path.join(stagingRoot, 'sidecars');
  const runtimeLibDir = path.join(stagingRoot, 'runtime-libs');
  const configPath = path.join(stagingRoot, 'tauri.bundle.conf.json');
  fs.mkdirSync(sidecarsDir, { recursive: true });
  fs.mkdirSync(runtimeLibDir, { recursive: true });
  fs.writeFileSync(path.join(sidecarsDir, `ffmpeg-${target}`), 'ffmpeg');
  fs.writeFileSync(path.join(sidecarsDir, `sona-cli-${target}`), 'cli');
  fs.writeFileSync(path.join(sidecarsDir, `sona-mcp-${target}`), 'mcp');
  writeRuntimeLibraries(runtimeLibDir, target);
  for (const name of runtimeLibraryNames(target).filter((value) => /^(?:lib)?(?:ggml|llama|mtmd)/u.test(value))) {
    fs.rmSync(path.join(runtimeLibDir, name));
  }
  writeGeneratedBundleConfig(configPath, target, sidecarsDir, runtimeLibDir);
  writeCanonicalAppBundle(root, target);
  const canonicalRuntimeDir = path.join(
    root,
    'target',
    target,
    'release',
    'bundle',
    'appimage',
    'Sona.AppDir',
    'usr',
    'lib',
    'sona',
  );
  for (const name of runtimeLibraryNames(target).filter((value) => /^(?:lib)?(?:ggml|llama|mtmd)/u.test(value))) {
    fs.rmSync(path.join(canonicalRuntimeDir, name));
  }

  const result = spawnSync(
    node,
    [
      path.join(repoRoot, 'platforms', 'desktop', 'scripts', 'verify-tauri-bundle.js'),
      '--repo-root',
      root,
      '--target',
      target,
      '--config',
      configPath,
    ],
    {
      cwd: repoRoot,
      encoding: 'utf8',
      env: { ...process.env, LLAMA_BUILD_SHARED_LIBS: '0' },
    },
  );

  assert.equal(result.status, 0, result.stderr || result.stdout);
  assert.match(result.stdout, /Verified packaged artifacts/u);
});

test('tauri bundle verification does not mix native and target-qualified Windows outputs', () => {
  const target = 'aarch64-pc-windows-msvc';
  const root = makeTempRepo();
  const stagingRoot = path.join(root, 'target', 'desktop-bundle', target);
  const sidecarsDir = path.join(stagingRoot, 'sidecars');
  const runtimeLibDir = path.join(stagingRoot, 'runtime-libs');
  const configPath = path.join(stagingRoot, 'tauri.bundle.conf.json');
  const targetReleaseDir = path.join(root, 'target', target, 'release');
  fs.mkdirSync(sidecarsDir, { recursive: true });
  fs.mkdirSync(runtimeLibDir, { recursive: true });
  fs.writeFileSync(path.join(sidecarsDir, `ffmpeg-${target}.exe`), 'ffmpeg');
  fs.writeFileSync(path.join(sidecarsDir, `sona-cli-${target}.exe`), 'cli');
  fs.writeFileSync(path.join(sidecarsDir, `sona-mcp-${target}.exe`), 'mcp');
  writeRuntimeLibraries(runtimeLibDir, target);
  writeGeneratedBundleConfig(configPath, target, sidecarsDir, runtimeLibDir);
  writeCanonicalAppBundle(root, target, path.join(root, 'target', 'release'));
  writeCanonicalAppBundle(root, target, targetReleaseDir);
  fs.rmSync(path.join(targetReleaseDir, 'bundle', 'nsis'), { recursive: true });

  const result = spawnSync(
    node,
    [
      path.join(repoRoot, 'platforms', 'desktop', 'scripts', 'verify-tauri-bundle.js'),
      '--repo-root',
      root,
      '--target',
      target,
      '--config',
      configPath,
    ],
    { cwd: repoRoot, encoding: 'utf8' },
  );

  assert.notEqual(result.status, 0, result.stdout);
  assert.match(result.stderr, /No installer artifact was found/u);
});

test('tauri bundle verification requires ggml-vulkan only for Vulkan-enabled Windows builds', () => {
  const target = 'x86_64-pc-windows-msvc';
  const root = makeTempRepo();
  const stagingRoot = path.join(root, 'target', 'desktop-bundle', target);
  const sidecarsDir = path.join(stagingRoot, 'sidecars');
  const runtimeLibDir = path.join(stagingRoot, 'runtime-libs');
  const configPath = path.join(stagingRoot, 'tauri.bundle.conf.json');
  fs.mkdirSync(sidecarsDir, { recursive: true });
  fs.mkdirSync(runtimeLibDir, { recursive: true });
  fs.writeFileSync(path.join(sidecarsDir, `ffmpeg-${target}.exe`), 'ffmpeg');
  fs.writeFileSync(path.join(sidecarsDir, `sona-cli-${target}.exe`), 'cli');
  fs.writeFileSync(path.join(sidecarsDir, `sona-mcp-${target}.exe`), 'mcp');
  writeRuntimeLibraries(runtimeLibDir, target);
  writeGeneratedBundleConfig(configPath, target, sidecarsDir, runtimeLibDir);
  writeCanonicalAppBundle(root, target);

  const runVerifier = (environment) => spawnSync(
    node,
    [
      path.join(repoRoot, 'platforms', 'desktop', 'scripts', 'verify-tauri-bundle.js'),
      '--repo-root',
      root,
      '--target',
      target,
      '--config',
      configPath,
    ],
    { cwd: repoRoot, encoding: 'utf8', env: environment },
  );

  // Default CPU-only build: ggml-vulkan.dll must not be required.
  const cpuResult = runVerifier({ ...process.env });
  assert.equal(cpuResult.status, 0, cpuResult.stderr || cpuResult.stdout);

  // A legacy Vulkan library without a baseline dynamic CPU backend must fail.
  const canonicalRuntimeDir = path.join(root, 'target', target, 'release');
  fs.writeFileSync(path.join(canonicalRuntimeDir, 'ggml-vulkan.dll'), 'vulkan');
  fs.writeFileSync(path.join(runtimeLibDir, 'ggml-vulkan.dll'), 'vulkan');
  assert.notEqual(runVerifier({ ...process.env, LLAMA_ENABLE_VULKAN: '1' }).status, 0);
  for (const dir of [canonicalRuntimeDir, runtimeLibDir]) {
    fs.writeFileSync(path.join(dir, 'ggml-cpu-x64.dll'), 'baseline');
  }
  const vulkanResult = runVerifier({ ...process.env, LLAMA_ENABLE_VULKAN: '1' });
  assert.equal(vulkanResult.status, 0, vulkanResult.stderr || vulkanResult.stdout);
});

test('tauri bundle verification requires ggml-vulkan for Vulkan-enabled Linux builds', () => {
  const target = 'x86_64-unknown-linux-gnu';
  const root = makeTempRepo();
  const stagingRoot = path.join(root, 'target', 'desktop-bundle', target);
  const sidecarsDir = path.join(stagingRoot, 'sidecars');
  const runtimeLibDir = path.join(stagingRoot, 'runtime-libs');
  const configPath = path.join(stagingRoot, 'tauri.bundle.conf.json');
  fs.mkdirSync(sidecarsDir, { recursive: true });
  fs.mkdirSync(runtimeLibDir, { recursive: true });
  fs.writeFileSync(path.join(sidecarsDir, `ffmpeg-${target}`), 'ffmpeg');
  fs.writeFileSync(path.join(sidecarsDir, `sona-cli-${target}`), 'cli');
  fs.writeFileSync(path.join(sidecarsDir, `sona-mcp-${target}`), 'mcp');
  writeRuntimeLibraries(runtimeLibDir, target);
  writeGeneratedBundleConfig(configPath, target, sidecarsDir, runtimeLibDir);
  writeCanonicalAppBundle(root, target);

  const runVerifier = (environment) => spawnSync(
    node,
    [
      path.join(repoRoot, 'platforms', 'desktop', 'scripts', 'verify-tauri-bundle.js'),
      '--repo-root',
      root,
      '--target',
      target,
      '--config',
      configPath,
    ],
    { cwd: repoRoot, encoding: 'utf8', env: environment },
  );

  // CPU-only build: libggml-vulkan.so is not required
  const cpuResult = runVerifier({ ...process.env });
  assert.equal(cpuResult.status, 0, cpuResult.stderr || cpuResult.stdout);

  // Vulkan-enabled build without libggml-vulkan.so must fail verification
  const missingVulkanResult = runVerifier({ ...process.env, LLAMA_ENABLE_VULKAN: '1' });
  assert.notEqual(missingVulkanResult.status, 0);

  // Vulkan-enabled build with libggml-vulkan.so staged
  const canonicalAppDir = path.join(
    root,
    'target',
    target,
    'release',
    'bundle',
    'appimage',
    'Sona.AppDir',
    'usr',
    'lib',
    'sona',
  );
  for (const dir of [canonicalAppDir, runtimeLibDir]) {
    fs.writeFileSync(path.join(dir, 'libggml-cpu-x64.so'), 'baseline');
  }
  fs.writeFileSync(path.join(canonicalAppDir, 'libggml-vulkan.so'), 'vulkan');
  fs.writeFileSync(path.join(runtimeLibDir, 'libggml-vulkan.so'), 'vulkan');
  writeGeneratedBundleConfig(configPath, target, sidecarsDir, runtimeLibDir);
  const linuxConfig = JSON.parse(fs.readFileSync(configPath, 'utf8'));
  for (const format of ['deb', 'rpm', 'appimage']) {
    linuxConfig.bundle.linux[format].files['./usr/lib/sona/libggml-cpu-x64.so'] = path.join(runtimeLibDir, 'libggml-cpu-x64.so');
    linuxConfig.bundle.linux[format].files['./usr/lib/sona/libggml-vulkan.so'] = path.join(
      runtimeLibDir,
      'libggml-vulkan.so',
    );
  }
  fs.writeFileSync(configPath, JSON.stringify(linuxConfig));
  const vulkanResult = runVerifier({ ...process.env, LLAMA_ENABLE_VULKAN: '1' });
  assert.equal(vulkanResult.status, 0, vulkanResult.stderr || vulkanResult.stdout);

  const alias = 'libggml.so.0';
  fs.writeFileSync(path.join(runtimeLibDir, alias), 'alias');
  for (const format of ['deb', 'appimage']) {
    linuxConfig.bundle.linux[format].files['./usr/lib/sona/' + alias] = path.join(runtimeLibDir, alias);
  }
  fs.writeFileSync(configPath, JSON.stringify(linuxConfig));
  const env = { ...process.env, LLAMA_ENABLE_VULKAN: '1' };
  assert.match(runVerifier(env).stderr, /mismatched runtime mapping/u);
  linuxConfig.bundle.linux.rpm.files['./usr/lib/sona/' + alias] = path.join(runtimeLibDir, alias);
  fs.writeFileSync(configPath, JSON.stringify(linuxConfig));
  assert.match(runVerifier(env).stderr, /Missing packaged library/u);
  fs.writeFileSync(path.join(canonicalAppDir, alias), 'alias');
  assert.equal(runVerifier(env).status, 0);
});

test('tauri bundle verification requires ggml-metal for Metal-enabled macOS builds', () => {
  const target = 'aarch64-apple-darwin';
  const root = makeTempRepo();
  const stagingRoot = path.join(root, 'target', 'desktop-bundle', target);
  const sidecarsDir = path.join(stagingRoot, 'sidecars');
  const runtimeLibDir = path.join(stagingRoot, 'runtime-libs');
  const configPath = path.join(stagingRoot, 'tauri.bundle.conf.json');
  fs.mkdirSync(sidecarsDir, { recursive: true });
  fs.mkdirSync(runtimeLibDir, { recursive: true });
  fs.writeFileSync(path.join(sidecarsDir, `ffmpeg-${target}`), 'ffmpeg');
  fs.writeFileSync(path.join(sidecarsDir, `sona-cli-${target}`), 'cli');
  fs.writeFileSync(path.join(sidecarsDir, `sona-mcp-${target}`), 'mcp');
  writeRuntimeLibraries(runtimeLibDir, target);
  writeGeneratedBundleConfig(configPath, target, sidecarsDir, runtimeLibDir);
  writeCanonicalAppBundle(root, target);

  const runVerifier = (environment) => spawnSync(
    node,
    [
      path.join(repoRoot, 'platforms', 'desktop', 'scripts', 'verify-tauri-bundle.js'),
      '--repo-root',
      root,
      '--target',
      target,
      '--config',
      configPath,
    ],
    { cwd: repoRoot, encoding: 'utf8', env: environment },
  );

  // CPU-only build
  const cpuResult = runVerifier({ ...process.env });
  assert.equal(cpuResult.status, 0, cpuResult.stderr || cpuResult.stdout);

  // Metal-enabled build without libggml-metal.so must fail verification
  const missingMetalResult = runVerifier({ ...process.env, LLAMA_ENABLE_METAL: '1' });
  assert.notEqual(missingMetalResult.status, 0);

  // Metal-enabled build with libggml-metal.so staged
  const frameworksDir = path.join(
    root,
    'target',
    target,
    'release',
    'bundle',
    'macos',
    'Sona.app',
    'Contents',
    'Frameworks',
  );
  fs.writeFileSync(path.join(frameworksDir, 'libggml-metal.so'), 'metal');
  fs.writeFileSync(path.join(runtimeLibDir, 'libggml-metal.so'), 'metal');
  writeGeneratedBundleConfig(configPath, target, sidecarsDir, runtimeLibDir);
  const macConfig = JSON.parse(fs.readFileSync(configPath, 'utf8'));
  macConfig.bundle.macOS.files['Frameworks/libggml-metal.so'] = path.join(
    runtimeLibDir,
    'libggml-metal.so',
  );
  fs.writeFileSync(configPath, JSON.stringify(macConfig));
  const metalResult = runVerifier({ ...process.env, LLAMA_ENABLE_METAL: '1' });
  assert.equal(metalResult.status, 0, metalResult.stderr || metalResult.stdout);
});

test('tauri bundle verification accepts dynamic ggml-cpu-* variants for Vulkan-enabled Windows builds', () => {
  const target = 'x86_64-pc-windows-msvc';
  const root = makeTempRepo();
  const stagingRoot = path.join(root, 'target', 'desktop-bundle', target);
  const sidecarsDir = path.join(stagingRoot, 'sidecars');
  const runtimeLibDir = path.join(stagingRoot, 'runtime-libs');
  const configPath = path.join(stagingRoot, 'tauri.bundle.conf.json');
  fs.mkdirSync(sidecarsDir, { recursive: true });
  fs.mkdirSync(runtimeLibDir, { recursive: true });
  fs.writeFileSync(path.join(sidecarsDir, `ffmpeg-${target}.exe`), 'ffmpeg');
  fs.writeFileSync(path.join(sidecarsDir, `sona-cli-${target}.exe`), 'cli');
  fs.writeFileSync(path.join(sidecarsDir, `sona-mcp-${target}.exe`), 'mcp');
  writeRuntimeLibraries(runtimeLibDir, target);
  fs.rmSync(path.join(runtimeLibDir, 'ggml-cpu.dll'));
  fs.writeFileSync(path.join(runtimeLibDir, 'ggml-cpu-x64.dll'), 'cpu-x64');
  fs.writeFileSync(path.join(runtimeLibDir, 'ggml-cpu-haswell.dll'), 'cpu-haswell');
  fs.writeFileSync(path.join(runtimeLibDir, 'ggml-vulkan.dll'), 'vulkan');
  writeGeneratedBundleConfig(configPath, target, sidecarsDir, runtimeLibDir);
  writeCanonicalAppBundle(root, target);

  const canonicalRuntimeDir = path.join(root, 'target', target, 'release');
  fs.rmSync(path.join(canonicalRuntimeDir, 'ggml-cpu.dll'));
  fs.writeFileSync(path.join(canonicalRuntimeDir, 'ggml-cpu-x64.dll'), 'cpu-x64');
  fs.writeFileSync(path.join(canonicalRuntimeDir, 'ggml-cpu-haswell.dll'), 'cpu-haswell');
  fs.writeFileSync(path.join(canonicalRuntimeDir, 'ggml-vulkan.dll'), 'vulkan');

  const result = spawnSync(
    node,
    [
      path.join(repoRoot, 'platforms', 'desktop', 'scripts', 'verify-tauri-bundle.js'),
      '--repo-root',
      root,
      '--target',
      target,
      '--config',
      configPath,
    ],
    { cwd: repoRoot, encoding: 'utf8', env: { ...process.env, LLAMA_ENABLE_VULKAN: '1' } },
  );
  assert.equal(result.status, 0, result.stderr || result.stdout);
});
