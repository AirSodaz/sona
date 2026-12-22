import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { gunzipSync } from 'node:zlib';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const DOWNLOAD_ATTEMPTS = 3;
const DOWNLOAD_RETRY_DELAY_MS = 1_000;

export function resolveHostTarget(platform = process.platform, arch = process.arch) {
  if (platform === 'win32') {
    return arch === 'arm64' ? 'aarch64-pc-windows-msvc' : 'x86_64-pc-windows-msvc';
  }
  if (platform === 'darwin') {
    return arch === 'arm64' ? 'aarch64-apple-darwin' : 'x86_64-apple-darwin';
  }
  if (platform === 'linux') {
    return arch === 'arm64' ? 'aarch64-unknown-linux-gnu' : 'x86_64-unknown-linux-gnu';
  }
  throw new Error(`Unsupported host platform for desktop bundle preparation: ${platform}/${arch}`);
}

export function assertSupportedTarget(target) {
  if (!target) {
    throw new Error('A desktop bundle target is required.');
  }
}

export async function prepareDesktopBundle({
  repoRoot,
  target = resolveHostTarget(),
  configPath = path.join(repoRoot, 'platforms', 'desktop', 'tauri.conf.json'),
  ffmpegLockPath = path.join(repoRoot, 'platforms', 'desktop', 'packaging', 'ffmpeg-sources.json'),
  sherpaLibDir = process.env.SHERPA_ONNX_LIB_DIR,
  llamaLibDir = process.env.LLAMA_CPP_LIB_DIR,
  runCommand = runRequired,
  readMacDylibDependencies = listMacDylibDependencies,
  includeFfmpeg = false,
} = {}) {
  if (!repoRoot) {
    throw new Error('prepareDesktopBundle requires repoRoot.');
  }
  assertSupportedTarget(target);

  const stagingRoot = path.join(repoRoot, 'target', 'desktop-bundle', target);
  const sidecarsDir = path.join(stagingRoot, 'sidecars');
  const runtimeLibDir = path.join(stagingRoot, 'runtime-libs');
  const noticesPath = path.join(repoRoot, 'THIRD_PARTY_NOTICES.md');
  if (!fs.existsSync(noticesPath)) {
    throw new Error(`Missing third-party notices file: ${noticesPath}`);
  }
  fs.rmSync(stagingRoot, { recursive: true, force: true });
  fs.mkdirSync(sidecarsDir, { recursive: true });
  fs.mkdirSync(runtimeLibDir, { recursive: true });

  ensureCargoBuildDirectories(repoRoot, target);
  cleanupDanglingRuntimeSymlinks(repoRoot, target);

  stageRuntimeLibraries(sherpaLibDir, target, runtimeLibDir);
  const manifest = buildStandaloneCli(repoRoot, target, runtimeLibDir, runCommand);
  buildStandaloneMcp(repoRoot, target, runCommand);
  buildStandaloneBinShim(repoRoot, target, runCommand);
  stageLlamaCppRuntimeLibraries(repoRoot, target, runtimeLibDir, { llamaLibDir, manifest });
  cleanupDanglingRuntimeSymlinks(repoRoot, target);
  if (target.includes('apple')) {
    rebaseMacDylibs(runtimeLibDir, runCommand, readMacDylibDependencies);
  } else if (target.includes('linux')) {
    // The executable's RUNPATH does not cover dependencies of its libraries.
    for (const entry of runtimeEntries(runtimeLibDir)) {
      if (entry.isFile() && isPlatformDynamicLibrary(entry.name, target)) {
        runCommand('patchelf', ['--set-rpath', '$ORIGIN', path.join(runtimeLibDir, entry.name)]);
      }
    }
  }
  stageCliSidecar(repoRoot, target, sidecarsDir);
  stageMcpSidecar(repoRoot, target, sidecarsDir);
  stageBinShim(repoRoot, target, runtimeLibDir);
  if (includeFfmpeg) {
    await stageFfmpegSidecar(target, sidecarsDir, ffmpegLockPath, stagingRoot, runCommand);
  }

  const generatedConfigPath = path.join(stagingRoot, 'tauri.bundle.conf.json');
  writeBundleConfig(
    configPath,
    generatedConfigPath,
    sidecarsDir,
    runtimeLibDir,
    target,
    includeFfmpeg,
    noticesPath,
  );
  return {
    target,
    stagingRoot,
    sidecarsDir,
    runtimeLibDir,
    noticesPath,
    configPath: generatedConfigPath,
  };
}

function buildStandaloneCli(repoRoot, target, runtimeLibDir, runCommand) {
  const options = { cwd: repoRoot };
  if (target.includes('apple')) {
    options.env = { ...process.env, SHERPA_ONNX_LIB_DIR: runtimeLibDir };
  }
  const cargoArgs = ['build', '-p', 'sona-cli', '--release', '--target', target];
  // Keep the standalone CLI on the same llama.cpp build variant as the app
  // so both share one staged set of ggml runtime libraries.
  if (vulkanEnabled() && (target.includes('windows') || target.includes('linux'))) {
    cargoArgs.push('--features', 'sona-cli/llama-vulkan');
  } else if (metalEnabled() && target.includes('apple')) {
    cargoArgs.push('--features', 'sona-cli/llama-metal');
  }
  cargoArgs.push('--message-format=json-render-diagnostics');
  const output = runCommand('cargo', cargoArgs, {
    ...options, stdio: ['inherit', 'pipe', 'inherit'], encoding: 'utf8', maxBuffer: 64 * 1024 * 1024,
  });
  if (output == null || process.env.LLAMA_BUILD_SHARED_LIBS === '0') return;
  // Cargo replays build-script-executed even for fresh dependencies.
  for (const line of output.split(/\r?\n/u)) {
    if (!line) continue;
    const message = JSON.parse(line);
    if (message.reason !== 'build-script-executed' || !message.out_dir
      || !message.package_id?.includes('sona-llama-cpp')) continue;
    const manifest = path.join(message.out_dir, 'llama-runtime.txt');
    if (fs.existsSync(manifest)) return manifest;
  }
  throw new Error('Missing llama.cpp runtime manifest in CLI build output');
}

function stageCliSidecar(repoRoot, target, sidecarsDir) {
  const sourcePath = path.join(repoRoot, 'target', target, 'release', cliBinaryName(target));
  if (!fs.existsSync(sourcePath)) {
    throw new Error(`Missing release sona-cli binary for ${target}: ${sourcePath}`);
  }
  const destinationPath = path.join(sidecarsDir, sidecarFileName('sona-cli', target));
  fs.copyFileSync(sourcePath, destinationPath);
  makeExecutableIfNeeded(target, destinationPath);
}

function buildStandaloneMcp(repoRoot, target, runCommand) {
  const options = { cwd: repoRoot };
  const cargoArgs = ['build', '-p', 'sona-mcp', '--release', '--target', target];
  runCommand('cargo', cargoArgs, options);
}

function buildStandaloneBinShim(repoRoot, target, runCommand) {
  if (!target.includes('windows')) return;
  const options = { cwd: repoRoot };
  const cargoArgs = ['build', '-p', 'sona-bin-shim', '--release', '--target', target];
  runCommand('cargo', cargoArgs, options);
}

function stageMcpSidecar(repoRoot, target, sidecarsDir) {
  const sourcePath = path.join(repoRoot, 'target', target, 'release', mcpBinaryName(target));
  if (!fs.existsSync(sourcePath)) {
    throw new Error(`Missing release sona-mcp binary for ${target}: ${sourcePath}`);
  }
  const destinationPath = path.join(sidecarsDir, sidecarFileName('sona-mcp', target));
  fs.copyFileSync(sourcePath, destinationPath);
  makeExecutableIfNeeded(target, destinationPath);
}

function mcpBinaryName(target) {
  return target.includes('windows') ? 'sona-mcp.exe' : 'sona-mcp';
}

function stageBinShim(repoRoot, target, runtimeLibDir) {
  if (!target.includes('windows')) return;
  const sourceCandidates = [
    path.join(repoRoot, 'target', target, 'release', 'sona-bin-shim.exe'),
    path.join(repoRoot, 'target', 'release', 'sona-bin-shim.exe'),
  ];
  for (const candidate of sourceCandidates) {
    if (fs.existsSync(candidate)) {
      fs.copyFileSync(candidate, path.join(runtimeLibDir, 'sona-bin-shim.exe'));
      return;
    }
  }
  throw new Error(`Missing release sona-bin-shim binary for ${target}: ${sourceCandidates[0]}`);
}

async function stageFfmpegSidecar(target, sidecarsDir, ffmpegLockPath, stagingRoot, runCommand) {
  const sources = JSON.parse(fs.readFileSync(ffmpegLockPath, 'utf8')).sources;
  const source = sources?.find((entry) => entry.target === target);
  if (!source) {
    throw new Error(`No FFmpeg source lock entry exists for ${target}.`);
  }

  const archive = await readDownload(source.url);
  verifySha256(archive, source.sha256, source.url);
  const extractionRoot = path.join(stagingRoot, 'ffmpeg-extract');
  fs.mkdirSync(extractionRoot, { recursive: true });
  const sourcePath = extractFfmpegBinary(archive, source, extractionRoot, runCommand);
  const binary = fs.readFileSync(sourcePath);
  verifyNativeBinary(binary, target, sourcePath);

  const destinationPath = path.join(sidecarsDir, sidecarFileName('ffmpeg', target));
  fs.copyFileSync(sourcePath, destinationPath);
  makeExecutableIfNeeded(target, destinationPath);
  fs.rmSync(extractionRoot, { recursive: true, force: true });
}

export async function readDownload(
  url,
  {
    fetchImpl = globalThis.fetch,
    waitForRetry = (delayMs) => new Promise((resolve) => setTimeout(resolve, delayMs)),
  } = {},
) {
  if (url.startsWith('file:')) {
    return fs.readFileSync(fileURLToPath(url));
  }

  for (let attempt = 1; attempt <= DOWNLOAD_ATTEMPTS; attempt += 1) {
    let response;
    try {
      response = await fetchImpl(url);
      if (response.ok) {
        return Buffer.from(await response.arrayBuffer());
      }
    } catch (error) {
      if (attempt === DOWNLOAD_ATTEMPTS) {
        const message = error instanceof Error ? error.message : String(error);
        throw new Error(
          `Unable to download FFmpeg source ${url} after ${DOWNLOAD_ATTEMPTS} attempts: ${message}`,
          { cause: error },
        );
      }
      await waitForRetry(DOWNLOAD_RETRY_DELAY_MS * attempt);
      continue;
    }

    const httpError = new Error(
      `Unable to download FFmpeg source ${url}: ${response.status} ${response.statusText}`,
    );
    if (!isRetryableDownloadStatus(response.status) || attempt === DOWNLOAD_ATTEMPTS) {
      throw httpError;
    }
    await waitForRetry(DOWNLOAD_RETRY_DELAY_MS * attempt);
  }

  throw new Error(`Unable to download FFmpeg source ${url}.`);
}

function isRetryableDownloadStatus(status) {
  return [408, 425, 429].includes(status) || (status >= 500 && status <= 599);
}

export function verifySha256(content, expectedHash, sourceUrl) {
  const actualHash = createHash('sha256').update(content).digest('hex');
  if (!/^[a-f0-9]{64}$/iu.test(expectedHash ?? '') || actualHash !== expectedHash.toLowerCase()) {
    throw new Error(`FFmpeg SHA-256 mismatch for ${sourceUrl}: expected ${expectedHash}, received ${actualHash}`);
  }
}

function extractFfmpegBinary(archive, source, extractionRoot, runCommand) {
  if (source.archiveKind === 'gz') {
    const binaryPath = path.join(extractionRoot, path.basename(source.binaryPath));
    fs.writeFileSync(binaryPath, gunzipSync(archive));
    return binaryPath;
  }

  const extension = source.archiveKind === 'zip' ? 'zip' : 'tar.xz';
  const archivePath = path.join(extractionRoot, `ffmpeg.${extension}`);
  fs.writeFileSync(archivePath, archive);
  if (source.archiveKind === 'zip') {
    extractZip(archivePath, extractionRoot, runCommand);
  } else if (source.archiveKind === 'tar.xz') {
    runCommand('tar', ['-xJf', archivePath, '-C', extractionRoot]);
  } else {
    throw new Error(`Unsupported FFmpeg archive kind: ${source.archiveKind}`);
  }

  const binaryPath = path.resolve(extractionRoot, source.binaryPath);
  if (!binaryPath.startsWith(`${extractionRoot}${path.sep}`) || !fs.existsSync(binaryPath)) {
    throw new Error(`FFmpeg archive did not contain the locked binary path: ${source.binaryPath}`);
  }
  return binaryPath;
}

function extractZip(archivePath, extractionRoot, runCommand) {
  if (process.platform === 'win32') {
    const command = `Expand-Archive -LiteralPath '${archivePath.replaceAll("'", "''")}' -DestinationPath '${extractionRoot.replaceAll("'", "''")}' -Force`;
    runCommand('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', command]);
    return;
  }
  runCommand('unzip', ['-q', archivePath, '-d', extractionRoot]);
}

export function verifyNativeBinary(binary, target, sourcePath) {
  if (target.includes('windows')) {
    verifyPe(binary, target, sourcePath);
    return;
  }
  if (target.includes('apple')) {
    verifyMachO(binary, target, sourcePath);
    return;
  }
  if (target.includes('linux')) {
    verifyElf(binary, target, sourcePath);
    return;
  }
  throw new Error(`Unsupported desktop bundle target: ${target}`);
}

function verifyPe(binary, target, sourcePath) {
  const peOffset = binary.length >= 0x40 ? binary.readUInt32LE(0x3c) : 0;
  const expectedMachine = target.includes('aarch64') ? 0xaa64 : 0x8664;
  const optionalHeaderStart = peOffset + 24;
  const optionalHeaderSize = peOffset + 22 <= binary.length ? binary.readUInt16LE(peOffset + 20) : 0;
  if (
    binary.subarray(0, 2).toString('ascii') !== 'MZ'
    || peOffset + 24 > binary.length
    || binary.subarray(peOffset, peOffset + 4).toString('ascii') !== 'PE\0\0'
    || binary.readUInt16LE(peOffset + 4) !== expectedMachine
    || optionalHeaderSize < 2
    || optionalHeaderStart + optionalHeaderSize > binary.length
    || binary.readUInt16LE(optionalHeaderStart) !== 0x20b
  ) {
    throw new Error(`FFmpeg binary is not a ${target} PE executable: ${sourcePath}`);
  }
}

function verifyMachO(binary, target, sourcePath) {
  if (binary.length < 32 || binary.readUInt32LE(0) !== 0xfeedfacf || binary.readUInt32LE(12) !== 2) {
    throw new Error(`FFmpeg binary is not a 64-bit Mach-O executable: ${sourcePath}`);
  }
  const expectedCpuType = target.includes('aarch64') ? 0x0100000c : 0x01000007;
  if (binary.readUInt32LE(4) !== expectedCpuType) {
    throw new Error(`FFmpeg binary architecture does not match ${target}: ${sourcePath}`);
  }
}

function verifyElf(binary, target, sourcePath) {
  const expectedMachine = target.includes('aarch64') ? 0xb7 : 0x3e;
  if (
    binary.length < 64
    || binary.subarray(0, 4).toString('latin1') !== '\x7fELF'
    || binary.readUInt8(4) !== 2
    || binary.readUInt8(5) !== 1
    || ![2, 3].includes(binary.readUInt16LE(16))
    || binary.readUInt16LE(18) !== expectedMachine
  ) {
    throw new Error(`FFmpeg binary is not a ${target} ELF executable: ${sourcePath}`);
  }
}

function stageRuntimeLibraries(sherpaLibDir, target, runtimeLibDir) {
  if (!sherpaLibDir) {
    throw new Error('SHERPA_ONNX_LIB_DIR is required for release desktop bundle preparation.');
  }
  if (!fs.existsSync(sherpaLibDir)) {
    throw new Error(`SHERPA_ONNX_LIB_DIR does not exist: ${sherpaLibDir}`);
  }

  const runtimeLibraries = fs.readdirSync(sherpaLibDir, { withFileTypes: true })
    .filter((entry) => entry.isFile() && isPlatformDynamicLibrary(entry.name, target)
      && !/^(?:lib)?(?:ggml|llama|mtmd)[.-]/iu.test(entry.name));
  for (const library of runtimeLibraries) {
    fs.copyFileSync(path.join(sherpaLibDir, library.name), path.join(runtimeLibDir, library.name));
  }

  const stagedNames = new Set(runtimeLibraries.map((entry) => entry.name));
  const missingAnchors = requiredRuntimeLibraryAnchors(target)
    .filter((anchor) => ![...stagedNames].some((name) => typeof anchor === 'string' ? name === anchor : anchor.test(name)));
  if (missingAnchors.length > 0) {
    throw new Error(
      `SHERPA_ONNX_LIB_DIR is missing runtime library anchors for ${target}: ${missingAnchors.map(String).join(', ')}`,
    );
  }
}

export function stageLlamaCppRuntimeLibraries(
  repoRoot,
  target,
  runtimeLibDir,
  {
    manifest,
    buildSharedLibs = process.env.LLAMA_BUILD_SHARED_LIBS,
    llamaLibDir = process.env.LLAMA_CPP_LIB_DIR,
  } = {},
) {
  if (buildSharedLibs === '0') return;

  const releaseDir = path.join(repoRoot, 'target', target, 'release');
  const buildDir = path.join(releaseDir, 'build');
  const buildOutputs = !manifest && fs.existsSync(buildDir)
    ? fs.readdirSync(buildDir, { withFileTypes: true })
      .filter((entry) => entry.isDirectory() && entry.name.startsWith('llama-cpp-sys'))
      .flatMap((entry) => {
        const directOut = path.join(buildDir, entry.name, 'out');
        if (fs.existsSync(directOut)) return [directOut];
        const nestedDir = path.join(buildDir, entry.name);
        return fs.readdirSync(nestedDir, { withFileTypes: true })
          .filter((subEntry) => subEntry.isDirectory())
          .map((subEntry) => path.join(nestedDir, subEntry.name, 'out'))
          .filter((directoryPath) => fs.existsSync(directoryPath));
      })
    : [];
  const mac = target.includes('apple');
  const dynamic = mac ? metalEnabled() : vulkanEnabled();
  const build = manifest ? null : selectPreferredLlamaBuildDir(buildOutputs, target);
  const candidates = manifest
    ? fs.readFileSync(manifest, 'utf8').split(/\r?\n/u).filter(Boolean)
    : build ? [...walkFiles(build.dirPath), ...(build.backendsDir ? walkFiles(build.backendsDir) : [])]
      : dynamic ? [] : llamaLibDir ? walkFiles(llamaLibDir)
        : fs.existsSync(releaseDir) ? fs.readdirSync(releaseDir).map((name) => path.join(releaseDir, name)) : [];
  const sourceFiles = candidates.filter((file) => isLlamaCppDynamicLibrary(path.basename(file), target));
  if (dynamic) {
    const isBackend = mac ? isMetalBackendLibrary : isVulkanBackendLibrary;
    const backend = sourceFiles.find((file) => isBackend(path.basename(file), target));
    if (!backend || path.basename(path.dirname(backend)) !== 'backends') {
      throw new Error('llama.cpp dynamic build is missing runtime library anchors for dynamic ggml-' + (mac ? 'metal' : 'vulkan'));
    }
    const modules = path.dirname(backend);
    if (sourceFiles.some((file) => {
      const isModule = /^(?:lib)?ggml-(?:cpu-|vulkan|metal)/iu.test(path.basename(file));
      return isModule ? path.dirname(file) !== modules : path.dirname(path.dirname(file)) !== path.dirname(modules);
    })) throw new Error('Mixed llama.cpp runtime directories');
  }

  if ((dynamic || mac) && target.startsWith('x86_64') && !sourceFiles.some((file) =>
    /^(?:lib)?ggml-cpu-x64\.(?:dll|so(?:\.\d+)*)$/iu.test(path.basename(file)))) {
    throw new Error('Missing baseline ggml-cpu-x64 backend');
  }
  if (mac && target.startsWith('aarch64') && !sourceFiles.some((file) =>
    path.basename(file) === 'libggml-cpu-apple_m1.so')) {
    throw new Error('Missing baseline ggml-cpu-apple_m1 backend');
  }
  const stagedFileNames = new Set(sourceFiles.map((filePath) => path.basename(filePath)));
  if (stagedFileNames.size !== sourceFiles.length) throw new Error('Ambiguous llama.cpp library sources');
  for (const sourcePath of sourceFiles) {
    const fileName = path.basename(sourcePath);
    copyRuntimeLibraryEntry(sourcePath, path.join(runtimeLibDir, fileName), target, stagedFileNames);
  }

  const stagedNames = fs.readdirSync(runtimeLibDir);
  const missingAnchors = requiredLlamaCppRuntimeLibraryAnchors(target)
    .filter((anchor) => !stagedNames.some((name) => anchor.test(name)));
  if (missingAnchors.length > 0) {
    throw new Error(
      `llama.cpp dynamic build is missing runtime library anchors for ${target}: ${missingAnchors.map(String).join(', ')}`,
    );
  }
}

export function ensureCargoBuildDirectories(repoRoot, target) {
  const dirs = [
    path.join(repoRoot, 'target', target, 'release', 'build', 'deps'),
    path.join(repoRoot, 'target', target, 'release', 'deps'),
    path.join(repoRoot, 'target', target, 'debug', 'build', 'deps'),
    path.join(repoRoot, 'target', target, 'debug', 'deps'),
    path.join(repoRoot, 'target', 'release', 'build', 'deps'),
    path.join(repoRoot, 'target', 'release', 'deps'),
    path.join(repoRoot, 'target', 'debug', 'build', 'deps'),
    path.join(repoRoot, 'target', 'debug', 'deps'),
  ];
  for (const dir of dirs) {
    fs.mkdirSync(dir, { recursive: true });
  }
}

export function cleanupDanglingRuntimeSymlinks(repoRoot, target) {
  if (!target.includes('linux')) return;

  const releaseDir = path.join(repoRoot, 'target', target, 'release');
  const checkDirs = [
    releaseDir,
    path.join(releaseDir, 'deps'),
    path.join(releaseDir, 'examples'),
    path.join(releaseDir, 'build'),
    path.join(releaseDir, 'build', 'deps'),
  ];

  for (const dir of checkDirs) {
    if (!fs.existsSync(dir)) continue;
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      if (!entry.isSymbolicLink()) continue;
      const fullPath = path.join(dir, entry.name);
      try {
        fs.statSync(fullPath);
      } catch (error) {
        if (error.code === 'ENOENT') {
          fs.unlinkSync(fullPath);
        }
      }
    }
  }
}

function selectPreferredLlamaBuildDir(buildOutputs, target) {
  const anchorRegex = llamaAnchorLibraryRegex(target);
  const wantVulkan = vulkanEnabled() && (target.includes('windows') || target.includes('linux'));
  const wantMetal = metalEnabled() && target.includes('apple');
  let best = null;

  for (const outDir of buildOutputs) {
    const backendsCandidate = path.join(outDir, 'backends');
    const backendsDir = fs.existsSync(backendsCandidate) ? backendsCandidate : null;
    const backendsEntries = backendsDir
      ? fs.readdirSync(backendsDir, { withFileTypes: true })
      : [];
    const candidateDirs = target.includes('windows')
      ? [path.join(outDir, 'bin'), path.join(outDir, 'lib'), outDir]
      : [path.join(outDir, 'lib'), path.join(outDir, 'lib64'), outDir];
    for (const dirPath of candidateDirs) {
      if (!fs.existsSync(dirPath)) continue;
      const entries = fs.readdirSync(dirPath, { withFileTypes: true });
      if (!entries.some((entry) => anchorRegex.test(entry.name))) continue;
      if (entries.some((entry) => isVulkanBackendLibrary(entry.name, target))) continue;
      if (backendsEntries.some((entry) => isVulkanBackendLibrary(entry.name, target)) !== wantVulkan) continue;
      if (wantMetal && !backendsEntries.some((entry) => isMetalBackendLibrary(entry.name, target))) continue;
      if (best) throw new Error('Ambiguous llama.cpp builds, provide the Cargo runtime manifest');
      best = { dirPath, backendsDir };
      break;
    }
  }

  return best;
}

function llamaAnchorLibraryRegex(target) {
  if (target.includes('windows')) return /^(?:lib)?llama\.dll$/iu;
  if (target.includes('apple')) return /^libllama(?:\.\d+)*\.dylib$/u;
  return /^libllama\.so(?:\.\d+)*$/u;
}

function isVulkanBackendLibrary(name, target) {
  if (target.includes('windows')) return /^(?:lib)?ggml-vulkan\.dll$/iu.test(name);
  if (target.includes('apple')) return /^libggml-vulkan(?:\.\d+)*\.dylib$/u.test(name);
  return /^libggml-vulkan\.so(?:\.\d+)*$/u.test(name);
}

function isMetalBackendLibrary(name, target) {
  return target.includes('apple') && name === 'libggml-metal.so';
}

function copyRuntimeLibraryEntry(sourcePath, destPath, target, stagedFileNames) {
  if (path.resolve(sourcePath) === path.resolve(destPath)) return;
  fs.rmSync(destPath, { force: true });
  if (!target.includes('windows')) {
    try {
      if (fs.lstatSync(sourcePath).isSymbolicLink()) {
        const linkTarget = fs.readlinkSync(sourcePath);
        if (
          path.basename(linkTarget) === linkTarget
          && linkTarget !== path.basename(destPath)
          && stagedFileNames.has(linkTarget)
        ) {
          fs.symlinkSync(linkTarget, destPath);
          return;
        }
      }
    } catch {}
  }
  fs.copyFileSync(sourcePath, destPath);
}

function walkFiles(directoryPath) {
  if (!fs.existsSync(directoryPath)) return [];
  return fs.readdirSync(directoryPath, { withFileTypes: true }).flatMap((entry) => {
    const resolvedPath = path.join(directoryPath, entry.name);
    return entry.isDirectory() ? walkFiles(resolvedPath) : [resolvedPath];
  });
}

function isLlamaCppDynamicLibrary(name, target) {
  return requiredLlamaCppRuntimeLibraryAnchors(target).some((anchor) => anchor.test(name));
}

function requiredLlamaCppRuntimeLibraryAnchors(target) {
  const dynamicVulkan = vulkanEnabled() && (target.includes('windows') || target.includes('linux'));
  const names = ['ggml', 'ggml-base', 'llama', 'llama-common', 'mtmd'];
  if (dynamicVulkan) {
    names.push('ggml-vulkan');
  }
  if (target.includes('windows')) {
    const cpuAnchor = dynamicVulkan
      ? /^ggml-cpu-[a-z0-9._-]+\.dll$/iu
      : /^ggml-cpu\.dll$/iu;
    return [cpuAnchor, ...names.map((name) => new RegExp(`^${name}\\.dll$`, 'iu'))];
  }
  if (target.includes('apple')) {
    const modules = [/^libggml-cpu-[a-z0-9._-]+\.so$/u];
    if (metalEnabled()) modules.push(/^libggml-metal\.so$/u);
    return [...modules, ...names.map((name) => new RegExp(`^lib${name}(?:\\.\\d+)*\\.dylib$`, 'u'))];
  }
  if (target.includes('linux')) {
    const cpuAnchor = dynamicVulkan
      ? /^libggml-cpu-[a-z0-9._-]+\.so(?:\.\d+)*$/u
      : /^libggml-cpu\.so(?:\.\d+)*$/u;
    return [cpuAnchor, ...names.map((name) => new RegExp(`^lib${name}\\.so(?:\\.\\d+)*$`, 'u'))];
  }
  throw new Error(`Unsupported desktop bundle target: ${target}`);
}

function vulkanEnabled() {
  return process.env.LLAMA_ENABLE_VULKAN === '1';
}
function metalEnabled() {
  return process.env.LLAMA_ENABLE_METAL === '1';
}


function isPlatformDynamicLibrary(name, target) {
  const lowerName = name.toLowerCase();
  if (target.includes('windows')) return lowerName.endsWith('.dll');
  if (target.includes('apple')) return lowerName.includes('.dylib');
  if (target.includes('linux')) return lowerName.includes('.so');
  return false;
}

function requiredRuntimeLibraryAnchors(target) {
  if (target.includes('windows')) return ['sherpa-onnx-c-api.dll', 'onnxruntime.dll'];
  if (target.includes('apple')) return ['libsherpa-onnx-c-api.dylib', 'libonnxruntime.dylib'];
  if (target.includes('linux')) return [/^libsherpa-onnx-c-api\.so/u, /^libonnxruntime\.so/u];
  throw new Error(`Unsupported desktop bundle target: ${target}`);
}

function rebaseMacDylibs(runtimeLibDir, runCommand, readMacDylibDependencies) {
  const entries = runtimeEntries(runtimeLibDir).filter((entry) => entry.name.endsWith('.dylib') || entry.name.endsWith('.so'));
  const libraryNames = entries.filter((entry) => entry.isFile()).map((entry) => entry.name);
  const bundledLibraries = new Set(entries.map((entry) => entry.name));

  for (const libraryName of libraryNames) {
    const libraryPath = path.join(runtimeLibDir, libraryName);
    if (libraryName.endsWith('.dylib')) {
      runCommand('install_name_tool', ['-id', `@rpath/${libraryName}`, libraryPath]);
    }

    // Framework-local dependencies must not retain paths from Sherpa's archive.
    for (const dependency of readMacDylibDependencies(libraryPath)) {
      const dependencyName = path.basename(dependency);
      if (dependencyName === libraryName || !bundledLibraries.has(dependencyName)) continue;
      runCommand('install_name_tool', [
        '-change',
        dependency,
        `@loader_path/${dependencyName}`,
        libraryPath,
      ]);
    }
  }
}

function listMacDylibDependencies(libraryPath) {
  const result = spawnSync('otool', ['-L', libraryPath], { encoding: 'utf8' });
  if (result.error) throw result.error;
  if (result.status !== 0) {
    throw new Error(`otool failed for ${libraryPath} with code ${result.status ?? 1}`);
  }
  return result.stdout
    .split(/\r?\n/u)
    .slice(1)
    .map((line) => line.trim().match(/^(.*?) \(compatibility version /u)?.[1])
    .filter(Boolean);
}

function writeBundleConfig(
  baseConfigPath,
  generatedConfigPath,
  sidecarsDir,
  runtimeLibDir,
  target,
  includeFfmpeg = true,
  noticesPath,
) {
  if (!noticesPath || !fs.existsSync(noticesPath)) {
    throw new Error('A bundled THIRD_PARTY_NOTICES.md file is required.');
  }
  const config = JSON.parse(fs.readFileSync(baseConfigPath, 'utf8'));
  config.bundle ??= {};
  clearGeneratedRuntimeMappings(config.bundle);
  if (target.includes('windows')) {
    config.bundle.resources = {
      [path.join(runtimeLibDir, '*')]: '',
      [noticesPath]: '',
    };
  } else if (target.includes('apple')) {
    config.bundle.macOS ??= {};
    config.bundle.macOS.files = runtimeLibraryFileMap(runtimeLibDir, 'Frameworks');
    config.bundle.macOS.files['Resources/THIRD_PARTY_NOTICES.md'] = noticesPath;
  } else if (target.includes('linux')) {
    const files = runtimeLibraryFileMap(runtimeLibDir, './usr/lib/sona');
    files['./usr/lib/sona/THIRD_PARTY_NOTICES.md'] = noticesPath;
    config.bundle.linux ??= {};
    for (const format of ['deb', 'rpm', 'appimage']) {
      config.bundle.linux[format] ??= {};
      config.bundle.linux[format].files = files;
    }
  } else {
    throw new Error(`Unsupported desktop bundle target: ${target}`);
  }
  const externalBin = [
    path.join(sidecarsDir, 'sona-cli'),
    path.join(sidecarsDir, 'sona-mcp'),
  ];
  if (includeFfmpeg) {
    externalBin.push(path.join(sidecarsDir, 'ffmpeg'));
  }
  config.bundle.externalBin = externalBin;
  fs.writeFileSync(generatedConfigPath, `${JSON.stringify(config, null, 2)}\n`);
}

function clearGeneratedRuntimeMappings(bundle) {
  delete bundle.resources;
  if (bundle.macOS) delete bundle.macOS.files;
  if (bundle.linux) {
    for (const format of ['deb', 'rpm', 'appimage']) {
      if (bundle.linux[format]) delete bundle.linux[format].files;
    }
  }
  for (const format of ['deb', 'rpm', 'appimage']) {
    if (bundle[format]) delete bundle[format].files;
  }
}

function runtimeEntries(dir) {
  return fs.readdirSync(dir, { withFileTypes: true }).filter((entry) => {
    if (!entry.isSymbolicLink()) return entry.isFile();
    const file = path.join(dir, entry.name);
    if (path.dirname(fs.realpathSync(file)) !== fs.realpathSync(dir) || !fs.statSync(file).isFile()) {
      throw new Error('Invalid runtime alias ' + file);
    }
    return true;
  });
}

function runtimeLibraryFileMap(runtimeLibDir, destinationDir) {
  return Object.fromEntries(
    runtimeEntries(runtimeLibDir)
      .map((entry) => [
        `${destinationDir}/${entry.name}`,
        fs.realpathSync(path.join(runtimeLibDir, entry.name)),
      ]),
  );
}

function cliBinaryName(target) {
  return target.includes('windows') ? 'sona-cli.exe' : 'sona-cli';
}

function sidecarFileName(binaryName, target) {
  return `${binaryName}-${target}${target.includes('windows') ? '.exe' : ''}`;
}

function makeExecutableIfNeeded(target, filePath) {
  if (!target.includes('windows')) {
    fs.chmodSync(filePath, 0o755);
  }
}

function runRequired(executable, commandArgs, options = {}) {
  const result = spawnSync(executable, commandArgs, {
    stdio: 'inherit',
    shell: process.platform === 'win32' && executable !== process.execPath,
    ...options,
  });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(`${executable} exited with code ${result.status ?? 1}`);
  return result.stdout;
}

function readFlagValue(commandArgs, flagName) {
  for (let index = 0; index < commandArgs.length; index += 1) {
    const value = commandArgs[index];
    if (value === flagName) return commandArgs[index + 1] ?? null;
    if (value.startsWith(`${flagName}=`)) return value.slice(flagName.length + 1);
  }
  return null;
}

async function main() {
  const commandArgs = process.argv.slice(2);
  const repoRoot = path.resolve(readFlagValue(commandArgs, '--repo-root') ?? path.resolve(__dirname, '../../..'));
  const target = readFlagValue(commandArgs, '--target') ?? resolveHostTarget();
  const configPath = path.resolve(repoRoot, readFlagValue(commandArgs, '--config') ?? 'platforms/desktop/tauri.conf.json');
  const ffmpegLockPath = path.resolve(
    repoRoot,
    readFlagValue(commandArgs, '--ffmpeg-lock') ?? 'platforms/desktop/packaging/ffmpeg-sources.json',
  );
  const sherpaLibDir = readFlagValue(commandArgs, '--sherpa-lib') ?? process.env.SHERPA_ONNX_LIB_DIR;
  const llamaLibDir = readFlagValue(commandArgs, '--llama-lib') ?? process.env.LLAMA_CPP_LIB_DIR;
  const includeFfmpeg =
    commandArgs.includes('--with-ffmpeg') ||
    process.env.SONA_BUNDLE_FFMPEG === '1';
  const prepared = await prepareDesktopBundle({
    repoRoot,
    target,
    configPath,
    ffmpegLockPath,
    sherpaLibDir,
    llamaLibDir,
    includeFfmpeg,
  });
  console.log(`[bundle] Prepared ${prepared.target} (ffmpeg: ${includeFfmpeg ? 'bundled' : 'excluded'}): ${prepared.configPath}`);
}

if (process.argv[1] && path.resolve(process.argv[1]) === __filename) {
  main().catch((error) => {
    console.error(`[bundle] ${error.message}`);
    process.exit(1);
  });
}
