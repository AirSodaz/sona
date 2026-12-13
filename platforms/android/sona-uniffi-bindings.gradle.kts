import com.android.build.api.dsl.LibraryExtension
import java.io.File
import org.gradle.api.tasks.Exec
import org.gradle.api.tasks.Sync
import org.jetbrains.kotlin.gradle.tasks.KotlinCompile

val sonaRepoRoot = providers.gradleProperty("SONA_REPO_ROOT")
    .orElse(providers.environmentVariable("SONA_REPO_ROOT"))
    .map { file(it) }
    .orElse(layout.projectDirectory.dir("../..").asFile)
val sonaAndroidAbis = providers.environmentVariable("SONA_ANDROID_ABIS")
val sonaAndroidMinSdk = providers.environmentVariable("SONA_ANDROID_MIN_SDK")
    .orElse("24")
val sonaSherpaOnnxAndroidArchive = providers.environmentVariable("SONA_SHERPA_ONNX_ANDROID_ARCHIVE")
val generatedKotlinDir = layout.buildDirectory.dir("generated/source/uniffi/main/kotlin")
val generatedJniLibsDir = layout.buildDirectory.dir("generated/jniLibs/main")

val buildSonaUniffiAndroidLibraries = tasks.register<Exec>("buildSonaUniffiAndroidLibraries") {
    val repoRoot = sonaRepoRoot.get()
    val outDir = generatedJniLibsDir.get().asFile
    val androidAbis = sonaAndroidAbis.orNull
    val androidMinSdk = sonaAndroidMinSdk.get()
    val sherpaArchive = sonaSherpaOnnxAndroidArchive.orNull?.let {
        val archive = File(it)
        if (archive.isAbsolute) archive else File(repoRoot, it)
    }

    workingDir = repoRoot
    inputs.file(File(repoRoot, "Cargo.toml"))
    inputs.file(File(repoRoot, "Cargo.lock"))
    inputs.file(File(repoRoot, "platforms/uniffi/Cargo.toml"))
    inputs.dir(File(repoRoot, "platforms/uniffi/src"))
    inputs.file(File(repoRoot, "core/Cargo.toml"))
    inputs.dir(File(repoRoot, "core/src"))
    inputs.file(File(repoRoot, "application/Cargo.toml"))
    inputs.dir(File(repoRoot, "application/src"))
    inputs.file(File(repoRoot, "application/sync/Cargo.toml"))
    inputs.dir(File(repoRoot, "application/sync/src"))
    inputs.file(File(repoRoot, "adapters/archive/Cargo.toml"))
    inputs.dir(File(repoRoot, "adapters/archive/src"))
    inputs.file(File(repoRoot, "adapters/export/Cargo.toml"))
    inputs.dir(File(repoRoot, "adapters/export/src"))
    inputs.file(File(repoRoot, "adapters/model_downloads/Cargo.toml"))
    inputs.dir(File(repoRoot, "adapters/model_downloads/src"))
    inputs.file(File(repoRoot, "adapters/online_llm/Cargo.toml"))
    inputs.dir(File(repoRoot, "adapters/online_llm/src"))
    inputs.file(File(repoRoot, "adapters/recovery_fs/Cargo.toml"))
    inputs.dir(File(repoRoot, "adapters/recovery_fs/src"))
    inputs.file(File(repoRoot, "adapters/runtime_fs/Cargo.toml"))
    inputs.dir(File(repoRoot, "adapters/runtime_fs/src"))
    inputs.file(File(repoRoot, "adapters/sqlite/Cargo.toml"))
    inputs.dir(File(repoRoot, "adapters/sqlite/src"))
    inputs.file(File(repoRoot, "adapters/sync_webdav/Cargo.toml"))
    inputs.dir(File(repoRoot, "adapters/sync_webdav/src"))
    inputs.file(File(repoRoot, "adapters/sync_s3/Cargo.toml"))
    inputs.dir(File(repoRoot, "adapters/sync_s3/src"))
    inputs.file(File(repoRoot, "providers/asr/online/Cargo.toml"))
    inputs.dir(File(repoRoot, "providers/asr/online/src"))
    inputs.file(File(repoRoot, "providers/asr/local/sherpa_onnx/Cargo.toml"))
    inputs.file(File(repoRoot, "providers/asr/local/sherpa_onnx/build.rs"))
    inputs.dir(File(repoRoot, "providers/asr/local/sherpa_onnx/src"))
    inputs.file(File(repoRoot, "providers/asr/local/vad/Cargo.toml"))
    inputs.dir(File(repoRoot, "providers/asr/local/vad/src"))
    inputs.file(File(repoRoot, "providers/asr/local/punct/Cargo.toml"))
    inputs.dir(File(repoRoot, "providers/asr/local/punct/src"))
    inputs.file(File(repoRoot, "scripts/build-uniffi-android-libs.js"))
    inputs.file(File(repoRoot, "scripts/android-sherpa-runtime.js"))
    inputs.file(File(repoRoot, "platforms/android/packaging/sherpa-onnx-sources.json"))
    inputs.property("sonaAndroidAbis", androidAbis ?: "")
    inputs.property("sonaAndroidMinSdk", androidMinSdk)
    inputs.property("sonaSherpaOnnxAndroidArchive", sherpaArchive?.absolutePath ?: "")
    if (sherpaArchive != null) {
        inputs.file(sherpaArchive)
        environment("SONA_SHERPA_ONNX_ANDROID_ARCHIVE", sherpaArchive.absolutePath)
    }
    outputs.dir(outDir)
    val command = mutableListOf(
        "node",
        File(repoRoot, "scripts/build-uniffi-android-libs.js").path,
        "--out-dir",
        outDir.path,
        "--min-sdk",
        androidMinSdk,
    )
    if (!androidAbis.isNullOrBlank()) {
        command.addAll(listOf("--abis", androidAbis))
    }
    commandLine(command)
}

// PR CI supplies the verified source from the preceding sample build in this checkout.
// Only Kotlin is ABI-independent; JNI libraries still use this module's ABI selection.
val verifiedKotlinDir = providers.gradleProperty("SONA_VERIFIED_UNIFFI_KOTLIN_DIR").orNull
val generateSonaUniffiKotlin = if (verifiedKotlinDir != null) {
    tasks.register<Sync>("generateSonaUniffiKotlin") {
        val sourceDir = file(verifiedKotlinDir)
        // Sync skips empty sources before validating task inputs.
        require(sourceDir.resolve("uniffi/sona_uniffi_bind/sona_uniffi_bind.kt").isFile) {
            "Missing verified UniFFI Kotlin bindings in $sourceDir"
        }
        from(sourceDir)
        into(generatedKotlinDir)
        doFirst { logger.quiet("Reusing verified UniFFI Kotlin bindings from $sourceDir") }
    }
} else tasks.register<Exec>("generateSonaUniffiKotlin") {
    val repoRoot = sonaRepoRoot.get()
    val outDir = generatedKotlinDir.get().asFile

    workingDir = repoRoot
    inputs.file(File(repoRoot, "Cargo.toml"))
    inputs.file(File(repoRoot, "Cargo.lock"))
    inputs.file(File(repoRoot, "platforms/uniffi/Cargo.toml"))
    inputs.dir(File(repoRoot, "platforms/uniffi/src"))
    inputs.file(File(repoRoot, "core/Cargo.toml"))
    inputs.dir(File(repoRoot, "core/src"))
    inputs.file(File(repoRoot, "application/Cargo.toml"))
    inputs.dir(File(repoRoot, "application/src"))
    inputs.file(File(repoRoot, "application/sync/Cargo.toml"))
    inputs.dir(File(repoRoot, "application/sync/src"))
    inputs.file(File(repoRoot, "adapters/archive/Cargo.toml"))
    inputs.dir(File(repoRoot, "adapters/archive/src"))
    inputs.file(File(repoRoot, "adapters/export/Cargo.toml"))
    inputs.dir(File(repoRoot, "adapters/export/src"))
    inputs.file(File(repoRoot, "adapters/model_downloads/Cargo.toml"))
    inputs.dir(File(repoRoot, "adapters/model_downloads/src"))
    inputs.file(File(repoRoot, "adapters/online_llm/Cargo.toml"))
    inputs.dir(File(repoRoot, "adapters/online_llm/src"))
    inputs.file(File(repoRoot, "adapters/recovery_fs/Cargo.toml"))
    inputs.dir(File(repoRoot, "adapters/recovery_fs/src"))
    inputs.file(File(repoRoot, "adapters/runtime_fs/Cargo.toml"))
    inputs.dir(File(repoRoot, "adapters/runtime_fs/src"))
    inputs.file(File(repoRoot, "adapters/sqlite/Cargo.toml"))
    inputs.dir(File(repoRoot, "adapters/sqlite/src"))
    inputs.file(File(repoRoot, "adapters/sync_webdav/Cargo.toml"))
    inputs.dir(File(repoRoot, "adapters/sync_webdav/src"))
    inputs.file(File(repoRoot, "adapters/sync_s3/Cargo.toml"))
    inputs.dir(File(repoRoot, "adapters/sync_s3/src"))
    inputs.file(File(repoRoot, "providers/asr/online/Cargo.toml"))
    inputs.dir(File(repoRoot, "providers/asr/online/src"))
    inputs.file(File(repoRoot, "providers/asr/local/sherpa_onnx/Cargo.toml"))
    inputs.dir(File(repoRoot, "providers/asr/local/sherpa_onnx/src"))
    inputs.file(File(repoRoot, "providers/asr/local/vad/Cargo.toml"))
    inputs.dir(File(repoRoot, "providers/asr/local/vad/src"))
    inputs.file(File(repoRoot, "providers/asr/local/punct/Cargo.toml"))
    inputs.dir(File(repoRoot, "providers/asr/local/punct/src"))
    inputs.file(File(repoRoot, "scripts/generate-uniffi-kotlin.js"))
    inputs.file(File(repoRoot, "tools/uniffi_bindgen/Cargo.toml"))
    inputs.dir(File(repoRoot, "tools/uniffi_bindgen/src"))
    outputs.dir(outDir)
    commandLine(
        "node",
        File(repoRoot, "scripts/generate-uniffi-kotlin.js").path,
        "--profile",
        "debug",
        "--out-dir",
        outDir.path,
    )
}

plugins.withId("com.android.library") {
    extensions.configure<LibraryExtension>("android") {
        sourceSets.getByName("main") {
            java.directories.add(generatedKotlinDir.get().asFile.path)
            jniLibs.directories.add(generatedJniLibsDir.get().asFile.path)
        }
    }

    dependencies.add("implementation", "net.java.dev.jna:jna:5.19.1@aar")
    dependencies.add("implementation", "org.jetbrains.kotlinx:kotlinx-coroutines-core:1.11.0")

    tasks.matching { it.name == "preBuild" }
        .configureEach {
            dependsOn(buildSonaUniffiAndroidLibraries)
        }
    tasks.matching { it.name.startsWith("extract") && it.name.endsWith("Annotations") }
        .configureEach {
            dependsOn(generateSonaUniffiKotlin)
        }
    tasks.withType<KotlinCompile>()
        .configureEach {
            if (!name.endsWith("AndroidTestKotlin") && !name.endsWith("UnitTestKotlin")) {
                source(generatedKotlinDir)
            }
            dependsOn(buildSonaUniffiAndroidLibraries)
            dependsOn(generateSonaUniffiKotlin)
        }
}
