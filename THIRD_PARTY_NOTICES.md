# Third-Party Notices

This English-only file is the versioned third-party software inventory for Sona release 0.10.10. It covers software shipped in or loaded by the Desktop, CLI, MCP, and Android release products, plus optional external software supported by the application. It records package versions, SPDX license expressions, and upstream source or license links. It does not reproduce complete license texts.

## Bundled desktop binaries and native runtimes

| Package or component | Version or build | License | Upstream source or license |
| --- | --- | --- | --- |
| sherpa-onnx | 2.0.4 | Apache-2.0 | [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) |
| sherpa-onnx-sys | 2.0.4 | Apache-2.0 | [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) |
| ONNX Runtime / ort native provider | 2.0.0-rc.13 provider integration | MIT OR Apache-2.0 | [ONNX Runtime](https://github.com/microsoft/onnxruntime), [ort](https://github.com/pykeio/ort) |
| llama-cpp-2 / llama-cpp-sys-2 | 0.1.161 | MIT OR Apache-2.0 | [llama-cpp-rs](https://github.com/utilityai/llama-cpp-rs) |
| llama.cpp | Vendored in llama-cpp-sys-2 0.1.161 | MIT | [llama.cpp](https://github.com/ggml-org/llama.cpp) |
| ggml | Vendored in llama-cpp-sys-2 0.1.161 | MIT | [ggml](https://github.com/ggml-org/ggml) |
| llama.cpp vendor/cpp-httplib, hash, miniaudio, nlohmann, sheredom, stb | Vendored in llama-cpp-sys-2 0.1.161 | See each upstream license file | [llama.cpp vendor sources](https://github.com/ggml-org/llama.cpp/tree/master/vendor) |
| libsqlite3-sys bundled SQLite | 0.40.0 | Public domain SQLite amalgamation with MIT Rust wrapper | [SQLite copyright](https://www.sqlite.org/copyright.html), [rusqlite](https://github.com/rusqlite/rusqlite) |
| Lucide icons | lucide-react 1.89.0 | ISC | [lucide-react](https://github.com/lucide-icons/lucide) |

## Optional external software

| Package or component | Version or build | License | Upstream source or license |
| --- | --- | --- | --- |
| FFmpeg | User-selected installation. Sona does not pin or bundle a release. | GPL-3.0-or-later OR LGPL-2.1-or-later, depending on the build | [FFmpeg downloads](https://ffmpeg.org/download.html), [FFmpeg license information](https://ffmpeg.org/legal.html) |

## Desktop frontend production dependencies

| Package | Version | License | Upstream source or license |
| --- | --- | --- | --- |
| @dnd-kit/core | 6.3.1 | MIT | [npm](https://www.npmjs.com/package/@dnd-kit/core) |
| @dnd-kit/modifiers | 9.0.0 | MIT | [npm](https://www.npmjs.com/package/@dnd-kit/modifiers) |
| @dnd-kit/sortable | 10.0.0 | MIT | [npm](https://www.npmjs.com/package/@dnd-kit/sortable) |
| @dnd-kit/utilities | 3.2.2 | MIT | [npm](https://www.npmjs.com/package/@dnd-kit/utilities) |
| @lexical/html | 0.54.0 | MIT | [npm](https://www.npmjs.com/package/@lexical/html) |
| @lexical/react | 0.54.0 | MIT | [npm](https://www.npmjs.com/package/@lexical/react) |
| @lexical/rich-text | 0.54.0 | MIT | [npm](https://www.npmjs.com/package/@lexical/rich-text) |
| @tauri-apps/api | 2.13.0 | Apache-2.0 OR MIT | [npm](https://www.npmjs.com/package/@tauri-apps/api) |
| @tauri-apps/plugin-dialog | 2.9.0 | MIT OR Apache-2.0 | [npm](https://www.npmjs.com/package/@tauri-apps/plugin-dialog) |
| @tauri-apps/plugin-fs | 2.8.0 | MIT OR Apache-2.0 | [npm](https://www.npmjs.com/package/@tauri-apps/plugin-fs) |
| @tauri-apps/plugin-global-shortcut | 2.4.1 | MIT OR Apache-2.0 | [npm](https://www.npmjs.com/package/@tauri-apps/plugin-global-shortcut) |
| @tauri-apps/plugin-log | 2.10.2 | MIT OR Apache-2.0 | [npm](https://www.npmjs.com/package/@tauri-apps/plugin-log) |
| @tauri-apps/plugin-opener | 2.7.3 | MIT OR Apache-2.0 | [npm](https://www.npmjs.com/package/@tauri-apps/plugin-opener) |
| @tauri-apps/plugin-process | 2.4.0 | MIT OR Apache-2.0 | [npm](https://www.npmjs.com/package/@tauri-apps/plugin-process) |
| @tauri-apps/plugin-updater | 2.14.1 | MIT OR Apache-2.0 | [npm](https://www.npmjs.com/package/@tauri-apps/plugin-updater) |
| i18next | 27.2.11 | MIT | [npm](https://www.npmjs.com/package/i18next) |
| i18next-browser-languagedetector | 8.3.1 | MIT | [npm](https://www.npmjs.com/package/i18next-browser-languagedetector) |
| jsqr | 1.4.0 | Apache-2.0 | [npm](https://www.npmjs.com/package/jsqr) |
| lexical | 0.54.0 | MIT | [npm](https://www.npmjs.com/package/lexical) |
| lucide-react | 1.89.0 | ISC | [npm](https://www.npmjs.com/package/lucide-react) |
| qrcode | 1.5.4 | MIT | [npm](https://www.npmjs.com/package/qrcode) |
| react | 19.3.1 | MIT | [npm](https://www.npmjs.com/package/react) |
| react-dom | 19.3.1 | MIT | [npm](https://www.npmjs.com/package/react-dom) |
| react-i18next | 18.0.3 | MIT | [npm](https://www.npmjs.com/package/react-i18next) |
| react-virtuoso | 4.18.24 | MIT | [npm](https://www.npmjs.com/package/react-virtuoso) |
| recharts | 3.11.3 | MIT | [npm](https://www.npmjs.com/package/recharts) |
| uuid | 14.0.3 | MIT | [npm](https://www.npmjs.com/package/uuid) |
| zustand | 5.1.0 | MIT | [npm](https://www.npmjs.com/package/zustand) |

## Rust release runtime dependency inventory

The following are the pinned registry packages in the non-test, non-build dependency closure of the Desktop, CLI, and MCP release products. Internal Sona workspace crates are covered by the root MIT LICENSE.

| Package | Version | License | Upstream source or license |
| --- | --- | --- | --- |
| aimux-provider | 0.8.1 | MIT | [crates.io](https://crates.io/crates/aimux-provider) |
| aimux-provider-utils | 0.8.1 | MIT | [crates.io](https://crates.io/crates/aimux-provider-utils) |
| aimux-providers | 0.8.1 | MIT | [crates.io](https://crates.io/crates/aimux-providers) |
| argon2 | 0.6.0 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/argon2) |
| async-trait | 0.1.92 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/async-trait) |
| axum | 0.8.9 | MIT | [crates.io](https://crates.io/crates/axum) |
| base64 | 0.23.1 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/base64) |
| bitflags | 2.13.2 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/bitflags) |
| bytes | 1.12.2 | MIT | [crates.io](https://crates.io/crates/bytes) |
| bzip2 | 0.6.1 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/bzip2) |
| chacha20poly1305 | 0.11.0 | Apache-2.0 OR MIT | [crates.io](https://crates.io/crates/chacha20poly1305) |
| chrono | 0.4.45 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/chrono) |
| clap | 4.6.10 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/clap) |
| clap_complete | 4.6.12 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/clap_complete) |
| cpal | 0.18.2 | Apache-2.0 | [crates.io](https://crates.io/crates/cpal) |
| crossterm | 0.29.0 | MIT | [crates.io](https://crates.io/crates/crossterm) |
| encoding_rs | 0.8.44 | (Apache-2.0 OR MIT) AND BSD-3-Clause | [crates.io](https://crates.io/crates/encoding_rs) |
| enigo | 0.6.1 | MIT | [crates.io](https://crates.io/crates/enigo) |
| flate2 | 1.1.11 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/flate2) |
| fs3 | 0.5.0 | MIT/Apache-2.0 | [crates.io](https://crates.io/crates/fs3) |
| futures-util | 0.3.34 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/futures-util) |
| glob | 0.3.4 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/glob) |
| hex | 0.4.3 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/hex) |
| hkdf | 0.13.0 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/hkdf) |
| hmac | 0.13.0 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/hmac) |
| hound | 3.5.1 | Apache-2.0 | [crates.io](https://crates.io/crates/hound) |
| indexmap | 2.14.2 | Apache-2.0 OR MIT | [crates.io](https://crates.io/crates/indexmap) |
| infer | 0.22.0 | MIT | [crates.io](https://crates.io/crates/infer) |
| ipnet | 2.12.3 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/ipnet) |
| jsonschema | 0.65.0 | MIT | [crates.io](https://crates.io/crates/jsonschema) |
| keyring | 4.2.0 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/keyring) |
| llama-cpp-2 | 0.1.161 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/llama-cpp-2) |
| log | 0.4.35 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/log) |
| minisign-verify | 0.3.1 | MIT | [crates.io](https://crates.io/crates/minisign-verify) |
| ndarray | 0.17.2 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/ndarray) |
| notify | 9.0.0 | CC0-1.0 | [crates.io](https://crates.io/crates/notify) |
| ort | 2.0.0-rc.13 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/ort) |
| ort-sys | 2.0.0-rc.13 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/ort-sys) |
| parking_lot | 0.13.0 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/parking_lot) |
| rand | 0.10.5 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/rand) |
| regex | 1.13.2 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/regex) |
| reqwest | 0.13.5 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/reqwest) |
| rfd | 0.18.0 | MIT | [crates.io](https://crates.io/crates/rfd) |
| ringbuf | 0.6.0 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/ringbuf) |
| roxmltree | 0.21.2 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/roxmltree) |
| rubato | 5.1.0 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/rubato) |
| rusqlite | 0.43.0 | MIT | [crates.io](https://crates.io/crates/rusqlite) |
| rustls | 0.23.48 | Apache-2.0 OR ISC OR MIT | [crates.io](https://crates.io/crates/rustls) |
| rustls-pki-types | 1.16.0 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/rustls-pki-types) |
| rustls-platform-verifier | 0.7.1 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/rustls-platform-verifier) |
| schemars | 1.2.2 | MIT | [crates.io](https://crates.io/crates/schemars) |
| semver | 1.0.28 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/semver) |
| serde | 1.0.230 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/serde) |
| serde_json | 1.0.157 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/serde_json) |
| serde_with | 3.25.0 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/serde_with) |
| sha2 | 0.11.3 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/sha2) |
| sherpa-onnx | 2.0.4 | Apache-2.0 | [crates.io](https://crates.io/crates/sherpa-onnx) |
| sherpa-onnx-sys | 2.0.4 | Apache-2.0 | [crates.io](https://crates.io/crates/sherpa-onnx-sys) |
| shlex | 2.0.1 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/shlex) |
| specta | 2.0.0-rc.29 | MIT | [crates.io](https://crates.io/crates/specta) |
| specta-serde | 0.0.16 | MIT | [crates.io](https://crates.io/crates/specta-serde) |
| specta-typescript | 0.0.16 | MIT | [crates.io](https://crates.io/crates/specta-typescript) |
| strum | 0.28.0 | MIT | [crates.io](https://crates.io/crates/strum) |
| symphonia | 0.6.1 | MPL-2.0 | [crates.io](https://crates.io/crates/symphonia) |
| tar | 0.4.46 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/tar) |
| tauri | 2.13.0 | Apache-2.0 OR MIT | [crates.io](https://crates.io/crates/tauri) |
| tauri-plugin-autostart | 2.7.0 | Apache-2.0 OR MIT | [crates.io](https://crates.io/crates/tauri-plugin-autostart) |
| tauri-plugin-deep-link | 2.6.3 | Apache-2.0 OR MIT | [crates.io](https://crates.io/crates/tauri-plugin-deep-link) |
| tauri-plugin-dialog | 2.9.0 | Apache-2.0 OR MIT | [crates.io](https://crates.io/crates/tauri-plugin-dialog) |
| tauri-plugin-fs | 2.8.0 | Apache-2.0 OR MIT | [crates.io](https://crates.io/crates/tauri-plugin-fs) |
| tauri-plugin-global-shortcut | 2.4.1 | Apache-2.0 OR MIT | [crates.io](https://crates.io/crates/tauri-plugin-global-shortcut) |
| tauri-plugin-http | 2.10.0 | Apache-2.0 OR MIT | [crates.io](https://crates.io/crates/tauri-plugin-http) |
| tauri-plugin-log | 2.10.2 | Apache-2.0 OR MIT | [crates.io](https://crates.io/crates/tauri-plugin-log) |
| tauri-plugin-opener | 2.7.3 | Apache-2.0 OR MIT | [crates.io](https://crates.io/crates/tauri-plugin-opener) |
| tauri-plugin-prevent-default | 6.0.2 | MIT | [crates.io](https://crates.io/crates/tauri-plugin-prevent-default) |
| tauri-plugin-process | 2.4.0 | Apache-2.0 OR MIT | [crates.io](https://crates.io/crates/tauri-plugin-process) |
| tauri-plugin-shell | 2.6.0 | Apache-2.0 OR MIT | [crates.io](https://crates.io/crates/tauri-plugin-shell) |
| tauri-plugin-single-instance | 2.5.5 | Apache-2.0 OR MIT | [crates.io](https://crates.io/crates/tauri-plugin-single-instance) |
| tauri-plugin-updater | 2.14.1 | Apache-2.0 OR MIT | [crates.io](https://crates.io/crates/tauri-plugin-updater) |
| tauri-plugin-window-state | 2.5.1 | Apache-2.0 OR MIT | [crates.io](https://crates.io/crates/tauri-plugin-window-state) |
| tempfile | 3.27.0 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/tempfile) |
| thiserror | 2.0.21 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/thiserror) |
| tokio | 1.54.1 | MIT | [crates.io](https://crates.io/crates/tokio) |
| tokio-rustls | 0.26.6 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/tokio-rustls) |
| tokio-tungstenite | 0.30.0 | MIT | [crates.io](https://crates.io/crates/tokio-tungstenite) |
| toml | 1.2.3+spec-1.1.0 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/toml) |
| toml_edit | 0.25.21+spec-1.1.0 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/toml_edit) |
| tower-http | 0.7.1 | MIT | [crates.io](https://crates.io/crates/tower-http) |
| unicode-normalization | 0.1.26 | (MIT OR Apache-2.0) AND Unicode-3.0 | [crates.io](https://crates.io/crates/unicode-normalization) |
| unicode-width | 0.2.3 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/unicode-width) |
| url | 2.5.9 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/url) |
| urlencoding | 2.1.3 | MIT | [crates.io](https://crates.io/crates/urlencoding) |
| uuid | 1.29.3 | Apache-2.0 OR MIT | [crates.io](https://crates.io/crates/uuid) |
| walkdir | 3.1.0 | Unlicense OR MIT | [crates.io](https://crates.io/crates/walkdir) |
| windows | 0.62.2 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/windows) |
| windows-sys | 0.101.0 | MIT OR Apache-2.0 | [crates.io](https://crates.io/crates/windows-sys) |
| winreg | 0.56.0 | MIT | [crates.io](https://crates.io/crates/winreg) |
| zeroize | 1.9.2 | Apache-2.0 OR MIT | [crates.io](https://crates.io/crates/zeroize) |

## Android release dependencies

| Package | Version | License | Upstream source or license |
| --- | --- | --- | --- |
| com.android.tools:desugar_jdk_libs | 2.1.5 | Apache-2.0 | [Maven Central](https://central.sonatype.com/search?q=com.android.tools%3Adesugar_jdk_libs) |
| androidx.compose:compose-bom | 2026.12.00 | Apache-2.0 | [Maven Central](https://central.sonatype.com/search?q=androidx.compose%3Acompose-bom) |
| androidx.activity:activity-compose | 1.13.0 | Apache-2.0 | [Maven Central](https://central.sonatype.com/search?q=androidx.activity%3Aactivity-compose) |
| androidx.appcompat:appcompat | 1.8.0 | Apache-2.0 | [Maven Central](https://central.sonatype.com/search?q=androidx.appcompat%3Aappcompat) |
| androidx.core:core-ktx | 1.19.1 | Apache-2.0 | [Maven Central](https://central.sonatype.com/search?q=androidx.core%3Acore-ktx) |
| androidx.compose.material:material-icons-extended | Compose BOM 2026.12.00 | Apache-2.0 | [Maven Central](https://central.sonatype.com/search?q=androidx.compose.material%3Amaterial-icons-extended) |
| androidx.compose.material3:material3 | Compose BOM 2026.12.00 | Apache-2.0 | [Maven Central](https://central.sonatype.com/search?q=androidx.compose.material3%3Amaterial3) |
| androidx.compose.material3.adaptive:adaptive-navigation | Compose BOM 2026.12.00 | Apache-2.0 | [Maven Central](https://central.sonatype.com/search?q=androidx.compose.material3.adaptive%3Aadaptive-navigation) |
| androidx.compose.ui:ui | Compose BOM 2026.12.00 | Apache-2.0 | [Maven Central](https://central.sonatype.com/search?q=androidx.compose.ui%3Aui) |
| androidx.compose.ui:ui-tooling-preview | Compose BOM 2026.12.00 | Apache-2.0 | [Maven Central](https://central.sonatype.com/search?q=androidx.compose.ui%3Aui-tooling-preview) |
| androidx.lifecycle:lifecycle-runtime-compose | 2.11.1 | Apache-2.0 | [Maven Central](https://central.sonatype.com/search?q=androidx.lifecycle%3Alifecycle-runtime-compose) |
| androidx.lifecycle:lifecycle-process | 2.11.1 | Apache-2.0 | [Maven Central](https://central.sonatype.com/search?q=androidx.lifecycle%3Alifecycle-process) |
| androidx.lifecycle:lifecycle-viewmodel-compose | 2.11.1 | Apache-2.0 | [Maven Central](https://central.sonatype.com/search?q=androidx.lifecycle%3Alifecycle-viewmodel-compose) |
| androidx.lifecycle:lifecycle-viewmodel-ktx | 2.11.1 | Apache-2.0 | [Maven Central](https://central.sonatype.com/search?q=androidx.lifecycle%3Alifecycle-viewmodel-ktx) |
| androidx.navigation:navigation-compose | 2.10.2 | Apache-2.0 | [Maven Central](https://central.sonatype.com/search?q=androidx.navigation%3Anavigation-compose) |
| androidx.profileinstaller:profileinstaller | 1.4.1 | Apache-2.0 | [Maven Central](https://central.sonatype.com/search?q=androidx.profileinstaller%3Aprofileinstaller) |
| androidx.work:work-runtime-ktx | 2.12.0 | Apache-2.0 | [Maven Central](https://central.sonatype.com/search?q=androidx.work%3Awork-runtime-ktx) |
| androidx.camera:camera-core | 1.7.0 | Apache-2.0 | [Maven Central](https://central.sonatype.com/search?q=androidx.camera%3Acamera-core) |
| androidx.camera:camera-camera2 | 1.7.0 | Apache-2.0 | [Maven Central](https://central.sonatype.com/search?q=androidx.camera%3Acamera-camera2) |
| androidx.camera:camera-lifecycle | 1.7.0 | Apache-2.0 | [Maven Central](https://central.sonatype.com/search?q=androidx.camera%3Acamera-lifecycle) |
| androidx.camera:camera-view | 1.7.0 | Apache-2.0 | [Maven Central](https://central.sonatype.com/search?q=androidx.camera%3Acamera-view) |
| androidx.datastore:datastore-preferences | 1.3.0 | Apache-2.0 | [Maven Central](https://central.sonatype.com/search?q=androidx.datastore%3Adatastore-preferences) |
| androidx.media3:media3-common | 1.11.1 | Apache-2.0 | [Maven Central](https://central.sonatype.com/search?q=androidx.media3%3Amedia3-common) |
| androidx.media3:media3-exoplayer | 1.11.1 | Apache-2.0 | [Maven Central](https://central.sonatype.com/search?q=androidx.media3%3Amedia3-exoplayer) |
| org.jetbrains.kotlinx:kotlinx-coroutines-core | 1.11.0 | Apache-2.0 | [Maven Central](https://central.sonatype.com/search?q=org.jetbrains.kotlinx%3Akotlinx-coroutines-core) |
| org.jetbrains.kotlinx:kotlinx-serialization-json | 1.13.0 | Apache-2.0 | [Maven Central](https://central.sonatype.com/search?q=org.jetbrains.kotlinx%3Akotlinx-serialization-json) |
| com.google.zxing:core | 3.5.4 | Apache-2.0 | [Maven Central](https://central.sonatype.com/search?q=com.google.zxing%3Acore) |
| org.rustls:rustls-platform-verifier | 0.2.0 | Apache-2.0 OR MIT | [Maven Central](https://central.sonatype.com/search?q=org.rustls%3Arustls-platform-verifier) |

## Production-loaded Google Fonts

| Font family | Version or request | License | Upstream source or license |
| --- | --- | --- | --- |
| Inter | Google Fonts stylesheet in src/styles/index.css | OFL-1.1 | [Inter](https://fonts.google.com/specimen/Inter), [OFL-1.1](https://scripts.sil.org/OFL) |
| Merriweather | Google Fonts stylesheet in src/styles/index.css | OFL-1.1 | [Merriweather](https://fonts.google.com/specimen/Merriweather), [OFL-1.1](https://scripts.sil.org/OFL) |
| JetBrains Mono | Google Fonts stylesheet in src/styles/index.css | OFL-1.1 | [JetBrains Mono](https://fonts.google.com/specimen/JetBrains+Mono), [OFL-1.1](https://scripts.sil.org/OFL) |

## Maintenance

Update this file when Cargo.lock, pnpm-lock.yaml, Android Gradle dependencies, bundled native runtimes, or production-loaded fonts change. FFmpeg is user-provided and is intentionally not part of the bundled runtime inventory. The release snapshot described here is version 0.10.10.
