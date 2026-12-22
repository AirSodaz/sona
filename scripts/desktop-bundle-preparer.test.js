import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import test from 'node:test';
import { repoRoot } from './test-support/repo-root.js';
import {
  loadDesktopBundlePreparer,
  makeTempRepo,
  prepareBundleFixture,
  runtimeFileMap,
  runtimeLibraryNames,
  writeNativeFfmpegBinary,
  writeLlamaCppRuntimeLibraries,
  writeSherpaRuntimeLibraries,
  writeTestFfmpegLock,
} from './test-support/desktop-packaging-fixtures.js';

test('desktop bundle preparer derives supported host targets and maps runtime libraries', async () => {
  const { resolveHostTarget } = await loadDesktopBundlePreparer();

  assert.equal(resolveHostTarget('win32', 'x64'), 'x86_64-pc-windows-msvc');
  assert.equal(resolveHostTarget('win32', 'arm64'), 'aarch64-pc-windows-msvc');
  assert.equal(resolveHostTarget('darwin', 'arm64'), 'aarch64-apple-darwin');
  assert.equal(resolveHostTarget('linux', 'x64'), 'x86_64-unknown-linux-gnu');
});

test('desktop bundle downloader retries transient fetch failures', async () => {
  const { readDownload } = await loadDesktopBundlePreparer();
  let attempts = 0;
  const retryDelays = [];

  const archive = await readDownload('https://example.invalid/ffmpeg.zip', {
    fetchImpl: async () => {
      attempts += 1;
      if (attempts < 3) throw new TypeError('fetch failed');
      return {
        ok: true,
        arrayBuffer: async () => Buffer.from('ffmpeg'),
      };
    },
    waitForRetry: async (delayMs) => retryDelays.push(delayMs),
  });

  assert.equal(archive.toString(), 'ffmpeg');
  assert.equal(attempts, 3);
  assert.deepEqual(retryDelays, [1_000, 2_000]);
});

test('desktop bundle preparer rejects targets absent from its production source lock', async () => {
  const { prepareDesktopBundle } = await loadDesktopBundlePreparer();
  const target = 'x86_64-apple-darwin-unlisted';
  const root = makeTempRepo();
  const releaseDir = path.join(root, 'target', target, 'release');
  const runtimeLibDir = path.join(root, 'native-libs');
  const configPath = path.join(root, 'base-tauri.conf.json');
  const sourceLockPath = path.join(
    repoRoot,
    'platforms',
    'desktop',
    'packaging',
    'ffmpeg-sources.json',
  );

  fs.mkdirSync(releaseDir, { recursive: true });
  fs.writeFileSync(path.join(releaseDir, 'sona-cli'), 'cli');
  fs.writeFileSync(path.join(releaseDir, 'sona-mcp'), 'mcp');
  writeSherpaRuntimeLibraries(runtimeLibDir, target);
  writeLlamaCppRuntimeLibraries(releaseDir, target);
  fs.writeFileSync(configPath, JSON.stringify({ bundle: {} }));

  await assert.rejects(
    prepareDesktopBundle({
      repoRoot: root,
      target,
      configPath,
      ffmpegLockPath: sourceLockPath,
      sherpaLibDir: runtimeLibDir,
      includeFfmpeg: true,
      runCommand() {},
      readMacDylibDependencies() { return []; },
    }),
    /No FFmpeg source lock entry exists for x86_64-apple-darwin-unlisted\./u,
  );
});

test('desktop bundle preparer stages target inputs and generates a replacement Tauri config', async () => {
  const { prepareDesktopBundle } = await loadDesktopBundlePreparer();
  const root = makeTempRepo();
  const target = 'x86_64-pc-windows-msvc';
  const releaseDir = path.join(root, 'target', target, 'release');
  const runtimeLibDir = path.join(root, 'native-libs');
  const configPath = path.join(root, 'base-tauri.conf.json');
  fs.mkdirSync(releaseDir, { recursive: true });
  fs.mkdirSync(runtimeLibDir, { recursive: true });
  fs.writeFileSync(path.join(releaseDir, 'sona-cli.exe'), 'cli');
  fs.writeFileSync(path.join(releaseDir, 'sona-mcp.exe'), 'mcp');
  fs.writeFileSync(path.join(releaseDir, 'sona-bin-shim.exe'), 'shim');
  writeLlamaCppRuntimeLibraries(releaseDir, target);
  fs.writeFileSync(path.join(runtimeLibDir, 'sherpa-onnx-c-api.dll'), 'sherpa');
  fs.writeFileSync(path.join(runtimeLibDir, 'onnxruntime.dll'), 'onnxruntime');
  fs.writeFileSync(path.join(runtimeLibDir, 'optional-runtime.dll'), 'optional');
  fs.writeFileSync(
    configPath,
    JSON.stringify({
      bundle: {
        resources: ['resources/cli/*', 'resources/shared_libs/*'],
        externalBin: ['binaries/ffmpeg'],
      },
    }),
  );
  const cargoCalls = [];

  const prepared = await prepareDesktopBundle({
    repoRoot: root,
    target,
    configPath,
    ffmpegLockPath: writeTestFfmpegLock(root, target),
    sherpaLibDir: runtimeLibDir,
    includeFfmpeg: true,
    runCommand(executable, commandArgs) {
      cargoCalls.push([executable, commandArgs]);
    },
  });

  assert.deepEqual(cargoCalls, [
    ['cargo', ['build', '-p', 'sona-cli', '--release', '--target', target, '--message-format=json-render-diagnostics']],
    ['cargo', ['build', '-p', 'sona-mcp', '--release', '--target', target]],
    ['cargo', ['build', '-p', 'sona-bin-shim', '--release', '--target', target]],
  ]);
  assert.equal(fs.existsSync(path.join(prepared.sidecarsDir, `sona-cli-${target}.exe`)), true);
  assert.equal(fs.existsSync(path.join(prepared.sidecarsDir, `sona-mcp-${target}.exe`)), true);
  assert.equal(fs.existsSync(path.join(prepared.sidecarsDir, `ffmpeg-${target}.exe`)), true);
  assert.equal(fs.existsSync(path.join(prepared.runtimeLibDir, 'optional-runtime.dll')), true);
  assert.equal(fs.existsSync(path.join(prepared.runtimeLibDir, 'llama.dll')), true);
  assert.equal(fs.existsSync(path.join(prepared.runtimeLibDir, 'sona-bin-shim.exe')), true);

  const generatedConfig = JSON.parse(fs.readFileSync(prepared.configPath, 'utf8'));
  assert.deepEqual(generatedConfig.bundle.externalBin, [
    path.join(prepared.sidecarsDir, 'sona-cli'),
    path.join(prepared.sidecarsDir, 'sona-mcp'),
    path.join(prepared.sidecarsDir, 'ffmpeg'),
  ]);
  assert.deepEqual(generatedConfig.bundle.resources, {
    [path.join(prepared.runtimeLibDir, '*')]: '',
    [prepared.noticesPath]: '',
  });
});

test('desktop bundle preparer excludes FFmpeg when includeFfmpeg is false', async () => {
  const { prepareDesktopBundle } = await loadDesktopBundlePreparer();
  const root = makeTempRepo();
  const target = 'x86_64-pc-windows-msvc';
  const releaseDir = path.join(root, 'target', target, 'release');
  const runtimeLibDir = path.join(root, 'native-libs');
  const configPath = path.join(root, 'base-tauri.conf.json');
  fs.mkdirSync(releaseDir, { recursive: true });
  fs.mkdirSync(runtimeLibDir, { recursive: true });
  fs.writeFileSync(path.join(releaseDir, 'sona-cli.exe'), 'cli');
  fs.writeFileSync(path.join(releaseDir, 'sona-mcp.exe'), 'mcp');
  fs.writeFileSync(path.join(releaseDir, 'sona-bin-shim.exe'), 'shim');
  writeLlamaCppRuntimeLibraries(releaseDir, target);
  fs.writeFileSync(path.join(runtimeLibDir, 'sherpa-onnx-c-api.dll'), 'sherpa');
  fs.writeFileSync(path.join(runtimeLibDir, 'onnxruntime.dll'), 'onnxruntime');
  fs.writeFileSync(
    configPath,
    JSON.stringify({
      bundle: {},
    }),
  );

  const prepared = await prepareDesktopBundle({
    repoRoot: root,
    target,
    configPath,
    ffmpegLockPath: writeTestFfmpegLock(root, target),
    sherpaLibDir: runtimeLibDir,
    includeFfmpeg: false,
    runCommand() {},
  });

  assert.equal(fs.existsSync(path.join(prepared.sidecarsDir, `sona-cli-${target}.exe`)), true);
  assert.equal(fs.existsSync(path.join(prepared.sidecarsDir, `sona-mcp-${target}.exe`)), true);
  assert.equal(fs.existsSync(path.join(prepared.sidecarsDir, `ffmpeg-${target}.exe`)), false);

  const generatedConfig = JSON.parse(fs.readFileSync(prepared.configPath, 'utf8'));
  assert.deepEqual(generatedConfig.bundle.externalBin, [
    path.join(prepared.sidecarsDir, 'sona-cli'),
    path.join(prepared.sidecarsDir, 'sona-mcp'),
  ]);
});

test('desktop bundle preparer maps macOS and Linux runtime libraries through native bundle files', async () => {
  const macos = await prepareBundleFixture('aarch64-apple-darwin');
  const macosConfig = JSON.parse(fs.readFileSync(macos.configPath, 'utf8'));
  assert.equal(macosConfig.bundle.resources, undefined);
  assert.deepEqual(
    macosConfig.bundle.macOS.files,
    {
      ...runtimeFileMap(macos.runtimeLibDir, macos.target, 'Frameworks'),
      'Resources/THIRD_PARTY_NOTICES.md': macos.noticesPath,
    },
  );

  const linux = await prepareBundleFixture('x86_64-unknown-linux-gnu');
  const linuxConfig = JSON.parse(fs.readFileSync(linux.configPath, 'utf8'));
  assert.equal(linuxConfig.bundle.resources, undefined);
  for (const format of ['deb', 'rpm', 'appimage']) {
    assert.deepEqual(
      linuxConfig.bundle.linux[format].files,
      {
        ...runtimeFileMap(linux.runtimeLibDir, linux.target, './usr/lib/sona'),
        './usr/lib/sona/THIRD_PARTY_NOTICES.md': linux.noticesPath,
      },
    );
    assert.equal(linuxConfig.bundle[format], undefined);
  }
});

test('desktop bundle file maps use Tauri destination-to-source semantics', async () => {
  const macos = await prepareBundleFixture('aarch64-apple-darwin');
  const macosConfig = JSON.parse(fs.readFileSync(macos.configPath, 'utf8'));
  const macosLibrary = runtimeLibraryNames(macos.target)[0];
  assert.equal(
    macosConfig.bundle.macOS.files[`Frameworks/${macosLibrary}`],
    path.join(macos.runtimeLibDir, macosLibrary),
  );

  const linux = await prepareBundleFixture('x86_64-unknown-linux-gnu');
  const linuxConfig = JSON.parse(fs.readFileSync(linux.configPath, 'utf8'));
  const linuxLibrary = runtimeLibraryNames(linux.target)[0];
  for (const format of ['deb', 'rpm', 'appimage']) {
    assert.equal(
      linuxConfig.bundle.linux[format].files[`./usr/lib/sona/${linuxLibrary}`],
      path.join(linux.runtimeLibDir, linuxLibrary),
    );
  }
});

test('desktop bundle preparer rebases staged macOS dylibs before linking the CLI', async () => {
  const { prepareDesktopBundle } = await loadDesktopBundlePreparer();
  const target = 'aarch64-apple-darwin';
  const root = makeTempRepo();
  const releaseDir = path.join(root, 'target', target, 'release');
  const sourceRuntimeLibDir = path.join(root, 'native-libs');
  const configPath = path.join(root, 'base-tauri.conf.json');
  const commandCalls = [];
  fs.mkdirSync(releaseDir, { recursive: true });
  fs.writeFileSync(path.join(releaseDir, 'sona-cli'), 'cli');
  fs.writeFileSync(path.join(releaseDir, 'sona-mcp'), 'mcp');
  writeSherpaRuntimeLibraries(sourceRuntimeLibDir, target);
  writeLlamaCppRuntimeLibraries(releaseDir, target);
  fs.writeFileSync(configPath, JSON.stringify({ bundle: {} }));

  const prepared = await prepareDesktopBundle({
    repoRoot: root,
    target,
    configPath,
    ffmpegLockPath: writeTestFfmpegLock(root, target),
    sherpaLibDir: sourceRuntimeLibDir,
    runCommand(executable, commandArgs, options = {}) {
      commandCalls.push({ executable, commandArgs, options });
    },
    readMacDylibDependencies(libraryPath) {
      return path.basename(libraryPath) === 'libsherpa-onnx-c-api.dylib'
        ? [path.join(sourceRuntimeLibDir, 'libonnxruntime.dylib')]
        : [];
    },
  });

  const stagedSherpa = path.join(prepared.runtimeLibDir, 'libsherpa-onnx-c-api.dylib');
  const stagedOnnxRuntime = path.join(prepared.runtimeLibDir, 'libonnxruntime.dylib');
  const stagedLlamaCppLibraries = [
    'libggml.dylib',
    'libggml-base.dylib',
    'libllama-common.dylib',
    'libllama.dylib',
    'libmtmd.dylib',
  ];
  assert.deepEqual(
    commandCalls.filter((call) => call.executable === 'install_name_tool')
      .map(({ commandArgs }) => commandArgs)
      .sort((left, right) => left.join('\0').localeCompare(right.join('\0'))),
    [
      ['-id', '@rpath/libsherpa-onnx-c-api.dylib', stagedSherpa],
      ['-change', path.join(sourceRuntimeLibDir, 'libonnxruntime.dylib'), '@loader_path/libonnxruntime.dylib', stagedSherpa],
      ['-id', '@rpath/libonnxruntime.dylib', stagedOnnxRuntime],
      ...stagedLlamaCppLibraries.map((libraryName) => [
        '-id',
        `@rpath/${libraryName}`,
        path.join(prepared.runtimeLibDir, libraryName),
      ]),
    ].sort((left, right) => left.join('\0').localeCompare(right.join('\0'))),
  );
  const cargoCall = commandCalls.find((call) => call.executable === 'cargo');
  assert.deepEqual(cargoCall.commandArgs, ['build', '-p', 'sona-cli', '--release', '--target', target, '--message-format=json-render-diagnostics']);
  assert.equal(cargoCall.options.env.SHERPA_ONNX_LIB_DIR, prepared.runtimeLibDir);
});

test('desktop bundle preparer rejects FFmpeg checksum and native header mismatches', async () => {
  const { verifySha256, verifyNativeBinary } = await loadDesktopBundlePreparer();
  assert.throws(
    () => verifySha256(Buffer.from('ffmpeg'), '0'.repeat(64), 'https://example.invalid/ffmpeg'),
    /SHA-256 mismatch/u,
  );

  const pe = writeNativeFfmpegBinary('x86_64-pc-windows-msvc');
  assert.doesNotThrow(() => verifyNativeBinary(pe, 'x86_64-pc-windows-msvc', 'ffmpeg.exe'));
  const malformedPe = Buffer.from(pe);
  malformedPe.writeUInt16LE(0, 0x98);
  assert.throws(
    () => verifyNativeBinary(malformedPe, 'x86_64-pc-windows-msvc', 'ffmpeg.exe'),
    /PE executable/u,
  );
  assert.throws(
    () => verifyNativeBinary(pe, 'aarch64-pc-windows-msvc', 'ffmpeg.exe'),
    /aarch64-pc-windows-msvc PE executable/u,
  );

  const machO = writeNativeFfmpegBinary('aarch64-apple-darwin');
  assert.doesNotThrow(() => verifyNativeBinary(machO, 'aarch64-apple-darwin', 'ffmpeg'));
  assert.throws(
    () => verifyNativeBinary(Buffer.alloc(8), 'aarch64-apple-darwin', 'ffmpeg'),
    /not a 64-bit Mach-O executable/u,
  );
  const malformedMachO = Buffer.from(machO);
  malformedMachO.writeUInt32LE(0, 12);
  assert.throws(
    () => verifyNativeBinary(malformedMachO, 'aarch64-apple-darwin', 'ffmpeg'),
    /Mach-O executable/u,
  );
  assert.throws(
    () => verifyNativeBinary(machO, 'x86_64-apple-darwin', 'ffmpeg'),
    /architecture does not match/u,
  );

  const elf = writeNativeFfmpegBinary('x86_64-unknown-linux-gnu');
  assert.doesNotThrow(() => verifyNativeBinary(elf, 'x86_64-unknown-linux-gnu', 'ffmpeg'));
  assert.throws(
    () => verifyNativeBinary(Buffer.alloc(20), 'x86_64-unknown-linux-gnu', 'ffmpeg'),
    /not a x86_64-unknown-linux-gnu ELF executable/u,
  );
  const malformedElf = Buffer.from(elf);
  malformedElf.writeUInt16LE(0, 16);
  assert.throws(
    () => verifyNativeBinary(malformedElf, 'x86_64-unknown-linux-gnu', 'ffmpeg'),
    /ELF executable/u,
  );
  assert.throws(
    () => verifyNativeBinary(elf, 'aarch64-unknown-linux-gnu', 'ffmpeg'),
    /aarch64-unknown-linux-gnu ELF executable/u,
  );
});

test('desktop bundle preparer fails release preparation without SHERPA runtime anchors', async () => {
  const { prepareDesktopBundle } = await loadDesktopBundlePreparer();
  const root = makeTempRepo();
  const target = 'x86_64-pc-windows-msvc';

  await assert.rejects(
    prepareDesktopBundle({
      repoRoot: root,
      target,
      configPath: path.join(root, 'platforms', 'desktop', 'tauri.conf.json'),
      ffmpegLockPath: writeTestFfmpegLock(root, target),
      sherpaLibDir: null,
    }),
    /SHERPA_ONNX_LIB_DIR/u,
  );
});

test('desktop bundle preparer fails when a llama.cpp shared library is missing', async () => {
  const { prepareDesktopBundle } = await loadDesktopBundlePreparer();
  const root = makeTempRepo();
  const target = 'x86_64-pc-windows-msvc';
  const releaseDir = path.join(root, 'target', target, 'release');
  const sherpaLibDir = path.join(root, 'native-libs');
  const configPath = path.join(root, 'base-tauri.conf.json');
  fs.mkdirSync(releaseDir, { recursive: true });
  fs.writeFileSync(path.join(releaseDir, 'sona-cli.exe'), 'cli');
  fs.writeFileSync(path.join(releaseDir, 'sona-mcp.exe'), 'mcp');
  fs.writeFileSync(path.join(releaseDir, 'sona-bin-shim.exe'), 'shim');
  writeSherpaRuntimeLibraries(sherpaLibDir, target);
  writeLlamaCppRuntimeLibraries(releaseDir, target);
  fs.rmSync(path.join(releaseDir, 'llama.dll'));
  fs.writeFileSync(configPath, JSON.stringify({ bundle: {} }));

  await assert.rejects(
    prepareDesktopBundle({
      repoRoot: root,
      target,
      configPath,
      ffmpegLockPath: writeTestFfmpegLock(root, target),
      sherpaLibDir,
      runCommand() {},
    }),
    /llama\.cpp dynamic build is missing runtime library anchors.*llama/u,
  );
});

function writeDynamicRuntime(core, target, payload = 'vulkan') {
  writeLlamaCppRuntimeLibraries(core, target);
  const modules = path.join(core, '..', 'backends');
  fs.mkdirSync(modules, { recursive: true });
  const lib = (name) => target.includes('windows') ? name + '.dll' : 'lib' + name + '.so';
  fs.rmSync(path.join(core, lib('ggml-cpu')));
  fs.writeFileSync(path.join(modules, lib('ggml-cpu-x64')), 'baseline');
  fs.writeFileSync(path.join(modules, lib('ggml-vulkan')), payload);
}

test('desktop bundle preparer uses the exact CLI manifest despite competing Vulkan builds', async () => {
  const { prepareDesktopBundle } = await loadDesktopBundlePreparer();
  const root = makeTempRepo();
  const target = 'x86_64-pc-windows-msvc';
  const releaseDir = path.join(root, 'target', target, 'release');
  const sherpaLibDir = path.join(root, 'native-libs');
  const configPath = path.join(root, 'base-tauri.conf.json');
  fs.mkdirSync(releaseDir, { recursive: true });
  fs.writeFileSync(path.join(releaseDir, 'sona-cli.exe'), 'cli');
  fs.writeFileSync(path.join(releaseDir, 'sona-mcp.exe'), 'mcp');
  fs.writeFileSync(path.join(releaseDir, 'sona-bin-shim.exe'), 'shim');
  writeSherpaRuntimeLibraries(sherpaLibDir, target);
  writeLlamaCppRuntimeLibraries(releaseDir, target);
  const out = path.join(releaseDir, 'build', 'llama-cpp-sys-2-current', 'out');
  writeDynamicRuntime(path.join(out, 'bin'), target, 'current');
  writeDynamicRuntime(path.join(releaseDir, 'build', 'llama-cpp-sys-2-stale', 'out', 'bin'), target, 'stale');
  const outDir = path.join(releaseDir, 'build', 'sona-llama-cpp', 'out');
  fs.mkdirSync(outDir, { recursive: true });
  const manifest = path.join(outDir, 'llama-runtime.txt');
  const paths = ['bin', 'backends'].flatMap((dir) => fs.readdirSync(path.join(out, dir)).map((name) => path.join(out, dir, name)));
  fs.writeFileSync(manifest, paths.join('\n'));
  fs.writeFileSync(configPath, JSON.stringify({ bundle: {} }));

  process.env.LLAMA_ENABLE_VULKAN = '1';
  try {
    const prepared = await prepareDesktopBundle({
      repoRoot: root,
      target,
      configPath,
      ffmpegLockPath: writeTestFfmpegLock(root, target),
      sherpaLibDir,
      runCommand(command, args) {
        if (!args.includes('sona-cli')) return;
        assert.ok(args.includes('--message-format=json-render-diagnostics'));
        return JSON.stringify({ reason: 'build-script-executed', package_id: 'path+file:///repo#sona-llama-cpp@0.1.0', out_dir: outDir });
      },
    });
    assert.equal(fs.readFileSync(path.join(prepared.runtimeLibDir, 'ggml-vulkan.dll'), 'utf8'), 'current');
    const { stageLlamaCppRuntimeLibraries } = await loadDesktopBundlePreparer();
    fs.writeFileSync(manifest, paths.filter((file) => !file.endsWith('ggml-cpu-x64.dll')).join('\n'));
    assert.throws(() => stageLlamaCppRuntimeLibraries(root, target, prepared.runtimeLibDir, { manifest }), /baseline/u);
  } finally {
    delete process.env.LLAMA_ENABLE_VULKAN;
  }
});

test('desktop bundle preparer fails when the Vulkan build is enabled but ggml-vulkan is missing', async () => {
  const { prepareDesktopBundle } = await loadDesktopBundlePreparer();
  const root = makeTempRepo();
  const target = 'x86_64-pc-windows-msvc';
  const releaseDir = path.join(root, 'target', target, 'release');
  const sherpaLibDir = path.join(root, 'native-libs');
  const configPath = path.join(root, 'base-tauri.conf.json');
  fs.mkdirSync(releaseDir, { recursive: true });
  fs.writeFileSync(path.join(releaseDir, 'sona-cli.exe'), 'cli');
  fs.writeFileSync(path.join(releaseDir, 'sona-mcp.exe'), 'mcp');
  fs.writeFileSync(path.join(releaseDir, 'sona-bin-shim.exe'), 'shim');
  writeSherpaRuntimeLibraries(sherpaLibDir, target);
  writeLlamaCppRuntimeLibraries(releaseDir, target);
  fs.writeFileSync(configPath, JSON.stringify({ bundle: {} }));

  process.env.LLAMA_ENABLE_VULKAN = '1';
  try {
    await assert.rejects(
      prepareDesktopBundle({
        repoRoot: root,
        target,
        configPath,
        ffmpegLockPath: writeTestFfmpegLock(root, target),
        sherpaLibDir,
        runCommand() {},
      }),
      /llama\.cpp dynamic build is missing runtime library anchors.*ggml-vulkan/u,
    );
  } finally {
    delete process.env.LLAMA_ENABLE_VULKAN;
  }
});

test('desktop bundle preparer stages and requires ggml-vulkan on Linux when the Vulkan build is enabled', async () => {
  const { prepareDesktopBundle } = await loadDesktopBundlePreparer();
  const root = makeTempRepo();
  const target = 'x86_64-unknown-linux-gnu';
  const releaseDir = path.join(root, 'target', target, 'release');
  const sherpaLibDir = path.join(root, 'native-libs');
  const configPath = path.join(root, 'base-tauri.conf.json');
  fs.mkdirSync(releaseDir, { recursive: true });
  fs.writeFileSync(path.join(releaseDir, 'sona-cli'), 'cli');
  fs.writeFileSync(path.join(releaseDir, 'sona-mcp'), 'mcp');
  writeSherpaRuntimeLibraries(sherpaLibDir, target);
  writeLlamaCppRuntimeLibraries(releaseDir, target);
  writeDynamicRuntime(path.join(releaseDir, 'build', 'llama-cpp-sys-2-hash', 'out', target.includes('linux') ? 'lib' : 'bin'), target);
  fs.writeFileSync(configPath, JSON.stringify({ bundle: {} }));

  process.env.LLAMA_ENABLE_VULKAN = '1';
  try {
    const prepared = await prepareDesktopBundle({
      repoRoot: root,
      target,
      configPath,
      ffmpegLockPath: writeTestFfmpegLock(root, target),
      sherpaLibDir,
      runCommand() {},
    });
    assert.equal(fs.existsSync(path.join(prepared.runtimeLibDir, 'libggml-vulkan.so')), true);
  } finally {
    delete process.env.LLAMA_ENABLE_VULKAN;
  }
});

for (const target of ['aarch64-apple-darwin', 'x86_64-apple-darwin']) {
  test('desktop bundle preparer stages lazy CPU and Metal modules on ' + target, async () => {
    const { prepareDesktopBundle, stageLlamaCppRuntimeLibraries } = await loadDesktopBundlePreparer();
    const root = makeTempRepo();
    const releaseDir = path.join(root, 'target', target, 'release');
    const sherpaLibDir = path.join(root, 'native-libs');
    const configPath = path.join(root, 'base-tauri.conf.json');
    fs.mkdirSync(releaseDir, { recursive: true });
    fs.writeFileSync(path.join(releaseDir, 'sona-cli'), 'cli');
    fs.writeFileSync(path.join(releaseDir, 'sona-mcp'), 'mcp');
    writeSherpaRuntimeLibraries(sherpaLibDir, target);
    const out = path.join(releaseDir, 'build', 'llama-cpp-sys-2-test', 'out');
    const core = path.join(out, 'lib');
    const modules = path.join(out, 'backends');
    const cpu = target.startsWith('aarch64') ? 'libggml-cpu-apple_m1.so' : 'libggml-cpu-x64.so';
    writeLlamaCppRuntimeLibraries(core, target);
    fs.mkdirSync(modules, { recursive: true });
    fs.renameSync(path.join(core, cpu), path.join(modules, cpu));
    fs.writeFileSync(path.join(modules, 'libggml-metal.so'), 'metal');
    const edits = [];
    fs.writeFileSync(configPath, JSON.stringify({ bundle: {} }));

    process.env.LLAMA_ENABLE_METAL = '1';
    try {
      const prepared = await prepareDesktopBundle({
        repoRoot: root,
        target,
        configPath,
        ffmpegLockPath: writeTestFfmpegLock(root, target),
        sherpaLibDir,
        runCommand(tool, args) {
          if (tool === 'install_name_tool' && args.at(-1).endsWith('.so')) edits.push(args);
        },
        readMacDylibDependencies: (file) => file.endsWith('.so') ? ['@rpath/libggml-base.dylib'] : [],
      });
      assert.equal(fs.existsSync(path.join(prepared.runtimeLibDir, 'libggml-metal.so')), true);
      assert.equal(edits.length, 2);
      for (const args of edits) {
        assert.deepEqual(args.slice(0, 3), ['-change', '@rpath/libggml-base.dylib', '@loader_path/libggml-base.dylib']);
      }
      fs.unlinkSync(path.join(modules, cpu));
      assert.throws(() => stageLlamaCppRuntimeLibraries(root, target, prepared.runtimeLibDir), /Missing baseline/u);
    } finally {
      delete process.env.LLAMA_ENABLE_METAL;
    }
  });
}

test('desktop bundle preparer fails when the Metal build is enabled but ggml-metal is missing', async () => {
  const { prepareDesktopBundle } = await loadDesktopBundlePreparer();
  const root = makeTempRepo();
  const target = 'aarch64-apple-darwin';
  const releaseDir = path.join(root, 'target', target, 'release');
  const sherpaLibDir = path.join(root, 'native-libs');
  const configPath = path.join(root, 'base-tauri.conf.json');
  fs.mkdirSync(releaseDir, { recursive: true });
  fs.writeFileSync(path.join(releaseDir, 'sona-cli'), 'cli');
  fs.writeFileSync(path.join(releaseDir, 'sona-mcp'), 'mcp');
  writeSherpaRuntimeLibraries(sherpaLibDir, target);
  writeLlamaCppRuntimeLibraries(releaseDir, target);
  fs.writeFileSync(configPath, JSON.stringify({ bundle: {} }));

  process.env.LLAMA_ENABLE_METAL = '1';
  try {
    await assert.rejects(
      prepareDesktopBundle({
        repoRoot: root,
        target,
        configPath,
        ffmpegLockPath: writeTestFfmpegLock(root, target),
        sherpaLibDir,
        runCommand() {},
        readMacDylibDependencies: () => [],
      }),
      /llama\.cpp dynamic build is missing runtime library anchors.*ggml-metal/u,
    );
  } finally {
    delete process.env.LLAMA_ENABLE_METAL;
  }
});

test('desktop bundle preparer collects llama.cpp libraries from Cargo build output', async () => {
  const { stageLlamaCppRuntimeLibraries } = await loadDesktopBundlePreparer();
  const root = makeTempRepo();
  const target = 'x86_64-pc-windows-msvc';
  const runtimeLibDir = path.join(root, 'runtime-libs');
  const buildOutputDir = path.join(
    root,
    'target',
    target,
    'release',
    'build',
    'llama-cpp-sys-2-test',
    'out',
    'bin',
  );
  writeLlamaCppRuntimeLibraries(buildOutputDir, target);
  fs.mkdirSync(runtimeLibDir, { recursive: true });

  stageLlamaCppRuntimeLibraries(root, target, runtimeLibDir);

  assert.deepEqual(
    fs.readdirSync(runtimeLibDir).sort(),
    ['ggml-base.dll', 'ggml-cpu.dll', 'ggml.dll', 'llama-common.dll', 'llama.dll', 'mtmd.dll'],
  );
});

test('desktop bundle preparer skips llama.cpp libraries for static builds', async () => {
  const { stageLlamaCppRuntimeLibraries } = await loadDesktopBundlePreparer();
  const root = makeTempRepo();
  const target = 'x86_64-unknown-linux-gnu';
  const runtimeLibDir = path.join(root, 'runtime-libs');
  fs.mkdirSync(path.join(root, 'target', target, 'release'), { recursive: true });
  fs.mkdirSync(runtimeLibDir, { recursive: true });

  stageLlamaCppRuntimeLibraries(root, target, runtimeLibDir, { buildSharedLibs: '0' });

  assert.deepEqual(fs.readdirSync(runtimeLibDir), []);
});

test('desktop bundle preparer skips broken release symlinks in favor of CMake output', async () => {
  const { stageLlamaCppRuntimeLibraries } = await loadDesktopBundlePreparer();
  const root = makeTempRepo();
  const target = 'x86_64-unknown-linux-gnu';
  const releaseDir = path.join(root, 'target', target, 'release');
  const runtimeLibDir = path.join(root, 'runtime-libs');
  const buildOutputDir = path.join(
    releaseDir,
    'build',
    'llama-cpp-sys-2-test',
    'out',
    'lib',
  );
  writeLlamaCppRuntimeLibraries(buildOutputDir, target);
  fs.mkdirSync(releaseDir, { recursive: true });
  fs.mkdirSync(runtimeLibDir, { recursive: true });
  fs.symlinkSync('libggml-base.so.0', path.join(releaseDir, 'libggml-base.so'), 'file');

  stageLlamaCppRuntimeLibraries(root, target, runtimeLibDir);

  assert.deepEqual(
    fs.readdirSync(runtimeLibDir).sort(),
    ['libggml-base.so', 'libggml-cpu.so', 'libggml.so', 'libllama-common.so', 'libllama.so', 'libmtmd.so'],
  );
});

test('desktop bundle preparer collects llama.cpp libraries from nested Cargo build output', async () => {
  const { stageLlamaCppRuntimeLibraries } = await loadDesktopBundlePreparer();
  const root = makeTempRepo();
  const target = 'x86_64-pc-windows-msvc';
  const runtimeLibDir = path.join(root, 'runtime-libs');
  const buildOutputDir = path.join(
    root,
    'target',
    target,
    'release',
    'build',
    'llama-cpp-sys-2',
    'c947df35c6f6cbf0',
    'out',
    'bin',
  );
  writeLlamaCppRuntimeLibraries(buildOutputDir, target);
  fs.mkdirSync(runtimeLibDir, { recursive: true });

  stageLlamaCppRuntimeLibraries(root, target, runtimeLibDir);

  assert.deepEqual(
    fs.readdirSync(runtimeLibDir).sort(),
    ['ggml-base.dll', 'ggml-cpu.dll', 'ggml.dll', 'llama-common.dll', 'llama.dll', 'mtmd.dll'],
  );
});

test('desktop bundle preparer stages llama.cpp libraries from LLAMA_CPP_LIB_DIR', async () => {
  const { stageLlamaCppRuntimeLibraries } = await loadDesktopBundlePreparer();
  const root = makeTempRepo();
  const target = 'x86_64-unknown-linux-gnu';
  const prebuiltDir = path.join(root, 'prebuilt-llama');
  const runtimeLibDir = path.join(root, 'runtime-libs');
  writeLlamaCppRuntimeLibraries(prebuiltDir, target);
  fs.rmSync(path.join(prebuiltDir, 'libmtmd.so'));
  fs.writeFileSync(path.join(prebuiltDir, 'libmtmd.so.0'), 'libmtmd.so.0');
  fs.mkdirSync(path.join(root, 'target', target, 'release'), { recursive: true });
  fs.mkdirSync(runtimeLibDir, { recursive: true });

  stageLlamaCppRuntimeLibraries(root, target, runtimeLibDir, { llamaLibDir: prebuiltDir });

  assert.deepEqual(
    fs.readdirSync(runtimeLibDir).sort(),
    ['libggml-base.so', 'libggml-cpu.so', 'libggml.so', 'libllama-common.so', 'libllama.so', 'libmtmd.so.0'],
  );
});

test('desktop bundle preparer prefers self-compiled llama.cpp libraries over LLAMA_CPP_LIB_DIR', async () => {
  const { stageLlamaCppRuntimeLibraries } = await loadDesktopBundlePreparer();
  const root = makeTempRepo();
  const target = 'x86_64-pc-windows-msvc';
  const runtimeLibDir = path.join(root, 'runtime-libs');
  const buildOutputDir = path.join(
    root,
    'target',
    target,
    'release',
    'build',
    'llama-cpp-sys-2',
    'c947df35c6f6cbf0',
    'out',
    'bin',
  );
  const prebuiltDir = path.join(root, 'prebuilt-llama');
  writeLlamaCppRuntimeLibraries(buildOutputDir, target);
  writeDynamicRuntime(buildOutputDir, target, 'compiled-vulkan');
  fs.writeFileSync(path.join(buildOutputDir, 'ggml.dll'), 'compiled-ggml');

  writeLlamaCppRuntimeLibraries(prebuiltDir, target);
  fs.writeFileSync(path.join(prebuiltDir, 'ggml.dll'), 'prebuilt-ggml');
  fs.mkdirSync(runtimeLibDir, { recursive: true });

  const previousVulkan = process.env.LLAMA_ENABLE_VULKAN;
  process.env.LLAMA_ENABLE_VULKAN = '1';
  try {
    stageLlamaCppRuntimeLibraries(root, target, runtimeLibDir, { llamaLibDir: prebuiltDir });
  } finally {
    if (previousVulkan === undefined) {
      delete process.env.LLAMA_ENABLE_VULKAN;
    } else {
      process.env.LLAMA_ENABLE_VULKAN = previousVulkan;
    }
  }

  assert.equal(fs.readFileSync(path.join(runtimeLibDir, 'ggml.dll'), 'utf8'), 'compiled-ggml');
  assert.equal(fs.readFileSync(path.join(runtimeLibDir, 'ggml-vulkan.dll'), 'utf8'), 'compiled-vulkan');
});

test('desktop bundle preparer rejects newer legacy Vulkan output when multiple build hashes exist', async () => {
  const { stageLlamaCppRuntimeLibraries } = await loadDesktopBundlePreparer();
  const root = makeTempRepo();
  const target = 'x86_64-pc-windows-msvc';
  const runtimeLibDir = path.join(root, 'runtime-libs');
  const vulkanDir = path.join(
    root,
    'target',
    target,
    'release',
    'build',
    'llama-cpp-sys-2',
    '0000000000000001',
    'out',
    'bin',
  );
  const cpuDir = path.join(
    root,
    'target',
    target,
    'release',
    'build',
    'llama-cpp-sys-2',
    'ffffffffffffffff',
    'out',
    'bin',
  );
  writeLlamaCppRuntimeLibraries(vulkanDir, target);
  writeDynamicRuntime(vulkanDir, target, 'vulkan-backend');
  fs.writeFileSync(path.join(vulkanDir, 'ggml.dll'), 'vulkan-ggml');

  writeLlamaCppRuntimeLibraries(cpuDir, target);
  fs.writeFileSync(path.join(cpuDir, 'ggml.dll'), 'cpu-ggml');
  fs.writeFileSync(path.join(cpuDir, 'ggml-vulkan.dll'), 'legacy');
  fs.writeFileSync(path.join(cpuDir, 'ggml-cpu-stale.dll'), 'stale');
  fs.mkdirSync(runtimeLibDir, { recursive: true });

  const previousVulkan = process.env.LLAMA_ENABLE_VULKAN;
  process.env.LLAMA_ENABLE_VULKAN = '1';
  try {
    stageLlamaCppRuntimeLibraries(root, target, runtimeLibDir);
  } finally {
    if (previousVulkan === undefined) {
      delete process.env.LLAMA_ENABLE_VULKAN;
    } else {
      process.env.LLAMA_ENABLE_VULKAN = previousVulkan;
    }
  }

  assert.equal(fs.existsSync(path.join(runtimeLibDir, 'ggml-cpu-stale.dll')), false);
  assert.equal(fs.readFileSync(path.join(runtimeLibDir, 'ggml.dll'), 'utf8'), 'vulkan-ggml');
  assert.equal(fs.readFileSync(path.join(runtimeLibDir, 'ggml-vulkan.dll'), 'utf8'), 'vulkan-backend');
});

test('desktop bundle preparer cleans up dangling runtime symlinks in target release and deps directories', async () => {
  const { cleanupDanglingRuntimeSymlinks } = await loadDesktopBundlePreparer();
  const root = makeTempRepo();
  const target = 'x86_64-unknown-linux-gnu';
  const releaseDir = path.join(root, 'target', target, 'release');
  const depsDir = path.join(releaseDir, 'deps');
  const buildDir = path.join(releaseDir, 'build');
  const buildDepsDir = path.join(buildDir, 'deps');
  fs.mkdirSync(depsDir, { recursive: true });
  fs.mkdirSync(buildDepsDir, { recursive: true });

  const validFile = path.join(releaseDir, 'real.txt');
  fs.writeFileSync(validFile, 'content');
  const validSymlink = path.join(releaseDir, 'valid.so');
  fs.symlinkSync(validFile, validSymlink, 'file');
  const brokenReleaseSymlink = path.join(releaseDir, 'libllama.so');
  fs.symlinkSync('libllama.so.0', brokenReleaseSymlink, 'file');
  const brokenDepsSymlink = path.join(depsDir, 'libllama.so');
  fs.symlinkSync('libllama.so.0', brokenDepsSymlink, 'file');
  const brokenBuildSymlink = path.join(buildDir, 'libllama.so');
  fs.symlinkSync('libllama.so.0', brokenBuildSymlink, 'file');
  const brokenBuildDepsSymlink = path.join(buildDepsDir, 'libllama.so');
  fs.symlinkSync('libllama.so.0', brokenBuildDepsSymlink, 'file');

  cleanupDanglingRuntimeSymlinks(root, target);

  assert.equal(fs.existsSync(validSymlink), true);
  assert.equal(fs.existsSync(validFile), true);
  assert.equal(fs.readdirSync(depsDir).includes('libllama.so'), false);
  assert.equal(fs.readdirSync(releaseDir).includes('libllama.so'), false);
  assert.equal(fs.readdirSync(buildDir).includes('libllama.so'), false);
  assert.equal(fs.readdirSync(buildDepsDir).includes('libllama.so'), false);
});

test('desktop bundle preparer ensures cargo build and deps directories exist', async () => {
  const { ensureCargoBuildDirectories } = await loadDesktopBundlePreparer();
  const root = makeTempRepo();
  const target = 'x86_64-pc-windows-msvc';

  ensureCargoBuildDirectories(root, target);

  assert.equal(fs.existsSync(path.join(root, 'target', target, 'release', 'build', 'deps')), true);
  assert.equal(fs.existsSync(path.join(root, 'target', target, 'release', 'deps')), true);
  assert.equal(fs.existsSync(path.join(root, 'target', 'release', 'build', 'deps')), true);
  assert.equal(fs.existsSync(path.join(root, 'target', 'debug', 'build', 'deps')), true);
});

test('desktop bundle preparer stages dynamic backends from out/backends (ggml-cpu-* and ggml-vulkan) on Windows and Linux', async () => {
  const { stageLlamaCppRuntimeLibraries } = await loadDesktopBundlePreparer();

  for (const target of ['x86_64-pc-windows-msvc', 'x86_64-unknown-linux-gnu']) {
    const root = makeTempRepo();
    const runtimeLibDir = path.join(root, 'runtime-libs');
    const outDir = path.join(
      root,
      'target',
      target,
      'release',
      'build',
      'llama-cpp-sys-2-deadbeef',
      'out',
    );
    const coreDir = path.join(outDir, target.includes('windows') ? 'bin' : 'lib');
    const backendsDir = path.join(outDir, 'backends');
    fs.mkdirSync(coreDir, { recursive: true });
    fs.mkdirSync(backendsDir, { recursive: true });
    fs.mkdirSync(runtimeLibDir, { recursive: true });

    const coreNames = target.includes('windows')
      ? ['ggml.dll', 'ggml-base.dll', 'llama.dll', 'llama-common.dll', 'mtmd.dll']
      : ['libggml.so', 'libggml-base.so', 'libllama.so', 'libllama-common.so', 'libmtmd.so'];
    const backendNames = target.includes('windows')
      ? ['ggml-cpu-x64.dll', 'ggml-cpu-haswell.dll', 'ggml-vulkan.dll']
      : ['libggml-cpu-x64.so', 'libggml-cpu-haswell.so', 'libggml-vulkan.so'];
    for (const name of coreNames) {
      fs.writeFileSync(path.join(coreDir, name), name);
    }
    for (const name of backendNames) {
      fs.writeFileSync(path.join(backendsDir, name), name);
    }

    const previousVulkan = process.env.LLAMA_ENABLE_VULKAN;
    process.env.LLAMA_ENABLE_VULKAN = '1';
    try {
      stageLlamaCppRuntimeLibraries(root, target, runtimeLibDir);
    } finally {
      if (previousVulkan === undefined) {
        delete process.env.LLAMA_ENABLE_VULKAN;
      } else {
        process.env.LLAMA_ENABLE_VULKAN = previousVulkan;
      }
    }

    for (const name of [...coreNames, ...backendNames]) {
      assert.equal(fs.existsSync(path.join(runtimeLibDir, name)), true, `missing ${name} for ${target}`);
    }
  }
});

test('desktop bundle preparer preserves same-directory symlinks for Linux dynamic backends', async () => {
  const { stageLlamaCppRuntimeLibraries } = await loadDesktopBundlePreparer();
  const target = 'x86_64-unknown-linux-gnu';
  const root = makeTempRepo();
  const runtimeLibDir = path.join(root, 'runtime-libs');
  const outDir = path.join(
    root,
    'target',
    target,
    'release',
    'build',
    'llama-cpp-sys-2-deadbeef',
    'out',
  );
  const coreDir = path.join(outDir, 'lib');
  const backendsDir = path.join(outDir, 'backends');
  fs.mkdirSync(coreDir, { recursive: true });
  fs.mkdirSync(backendsDir, { recursive: true });
  fs.mkdirSync(runtimeLibDir, { recursive: true });

  for (const name of ['libggml.so', 'libggml-base.so', 'libllama.so', 'libllama-common.so', 'libmtmd.so']) {
    fs.writeFileSync(path.join(coreDir, name), name);
  }
  fs.writeFileSync(path.join(backendsDir, 'libggml-cpu-x64.so'), 'baseline');
  fs.writeFileSync(path.join(backendsDir, 'libggml-cpu-haswell.so.0.9.4'), 'haswell-real');
  fs.symlinkSync('libggml-cpu-haswell.so.0.9.4', path.join(backendsDir, 'libggml-cpu-haswell.so.0'), 'file');
  fs.symlinkSync('libggml-cpu-haswell.so.0', path.join(backendsDir, 'libggml-cpu-haswell.so'), 'file');
  fs.writeFileSync(path.join(backendsDir, 'libggml-vulkan.so.0.9.4'), 'vulkan-real');
  fs.symlinkSync('libggml-vulkan.so.0.9.4', path.join(backendsDir, 'libggml-vulkan.so.0'), 'file');
  fs.symlinkSync('libggml-vulkan.so.0', path.join(backendsDir, 'libggml-vulkan.so'), 'file');

  const previousVulkan = process.env.LLAMA_ENABLE_VULKAN;
  process.env.LLAMA_ENABLE_VULKAN = '1';
  try {
    stageLlamaCppRuntimeLibraries(root, target, runtimeLibDir);
  } finally {
    if (previousVulkan === undefined) {
      delete process.env.LLAMA_ENABLE_VULKAN;
    } else {
      process.env.LLAMA_ENABLE_VULKAN = previousVulkan;
    }
  }

  assert.equal(fs.lstatSync(path.join(runtimeLibDir, 'libggml-cpu-haswell.so.0.9.4')).isFile(), true);
  assert.equal(fs.lstatSync(path.join(runtimeLibDir, 'libggml-cpu-haswell.so.0')).isSymbolicLink(), true);
  assert.equal(fs.readlinkSync(path.join(runtimeLibDir, 'libggml-cpu-haswell.so.0')), 'libggml-cpu-haswell.so.0.9.4');
  assert.equal(fs.lstatSync(path.join(runtimeLibDir, 'libggml-cpu-haswell.so')).isSymbolicLink(), true);
  assert.equal(fs.readlinkSync(path.join(runtimeLibDir, 'libggml-cpu-haswell.so')), 'libggml-cpu-haswell.so.0');
  assert.equal(fs.lstatSync(path.join(runtimeLibDir, 'libggml-vulkan.so')).isSymbolicLink(), true);
});

test('Unix bundles preserve each runtime alias and patch each real file once', async () => {
  const { prepareDesktopBundle } = await loadDesktopBundlePreparer();
  for (const target of ['x86_64-unknown-linux-gnu', 'aarch64-apple-darwin']) {
    const root = makeTempRepo();
    const mac = target.includes('apple');
    const release = path.join(root, 'target', target, 'release');
    const configPath = path.join(root, 'tauri.conf.json');
    const sherpaLibDir = path.join(root, 'native');
    writeSherpaRuntimeLibraries(sherpaLibDir, target);
    writeLlamaCppRuntimeLibraries(release, target);
    fs.writeFileSync(configPath, '{"bundle":{}}');
    for (const file of ['sona-cli', 'sona-mcp']) fs.writeFileSync(path.join(release, file), file);
    const base = mac ? 'libllama.dylib' : 'libllama.so';
    const alias = mac ? 'libllama.0.dylib' : 'libllama.so.0';
    const real = mac ? 'libllama.0.1.dylib' : 'libllama.so.0.1';
    fs.renameSync(path.join(release, base), path.join(release, real));
    fs.symlinkSync(real, path.join(release, alias), 'file');
    fs.symlinkSync(alias, path.join(release, base), 'file');
    const patched = [];
    const bundle = await prepareDesktopBundle({
      repoRoot: root, target, configPath, sherpaLibDir, readMacDylibDependencies: () => [],
      runCommand(command, args) {
        if (command === 'patchelf' || command === 'install_name_tool') patched.push(path.basename(args.at(-1)));
      },
    });
    const config = JSON.parse(fs.readFileSync(bundle.configPath, 'utf8')).bundle;
    const maps = mac ? [config.macOS.files] : ['deb', 'rpm', 'appimage'].map((key) => config.linux[key].files);
    for (const files of maps) {
      for (const name of [base, alias, real]) {
        assert.equal(files[(mac ? 'Frameworks/' : './usr/lib/sona/') + name], fs.realpathSync(path.join(bundle.runtimeLibDir, real)));
      }
    }
    assert.deepEqual(patched.filter((name) => name.startsWith('libllama.')), [real]);
  }
});
