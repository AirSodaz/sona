import groovy.json.JsonSlurper
import org.gradle.api.JavaVersion

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

val maximumAndroidVersionCode = 2_100_000_000L
val sonaFallbackSemver = "0.10.13"

fun environmentValue(name: String): String =
    providers.environmentVariable(name).orNull?.trim().orEmpty()

fun String.escapeBuildConfig(): String =
    replace("\\", "\\\\").replace("\"", "\\\"")

val validAndroidChannels = setOf("stable", "nightly", "ci", "dev")
val suppliedAndroidChannel = environmentValue("SONA_ANDROID_CHANNEL").lowercase()
if (suppliedAndroidChannel.isNotEmpty()) {
    require(suppliedAndroidChannel in validAndroidChannels) {
        "SONA_ANDROID_CHANNEL must be one of: ${validAndroidChannels.joinToString(", ")}"
    }
}

val suppliedAndroidVersionName = environmentValue("SONA_ANDROID_VERSION_NAME")
val suppliedAndroidVersionCode = environmentValue("SONA_ANDROID_VERSION_CODE")

val buildInfoEnvNames = listOf(
    "SONA_ANDROID_CHANNEL",
    "SONA_ANDROID_VERSION_NAME",
    "SONA_ANDROID_VERSION_CODE",
    "SONA_CHANNEL",
    "GITHUB_REF",
    "SONA_NIGHTLY",
    "GITHUB_WORKFLOW",
    "CI",
    "GITHUB_ACTIONS",
    "SONA_COMMIT_SHA",
    "SONA_IS_DIRTY",
    "GITHUB_RUN_NUMBER",
    "SONA_BUILD_NUMBER",
    "SOURCE_DATE_EPOCH",
    "SONA_BUILD_TIMESTAMP",
)

val repoRootDir = rootProject.projectDir.resolve("../../..")
val nodeBuildInfoScript = repoRootDir.resolve("scripts/android-client-apk.js")
val nodeExecOutput = if (nodeBuildInfoScript.isFile) {
    runCatching {
        val exec = providers.exec {
            workingDir = repoRootDir
            isIgnoreExitValue = true
            // Forward Gradle-tracked env vars explicitly so a warm daemon does not reuse stale startup env.
            for (name in buildInfoEnvNames) {
                val value = providers.environmentVariable(name).orNull
                if (value != null) {
                    environment(name, value)
                } else {
                    environment.remove(name)
                }
            }
            commandLine("node", nodeBuildInfoScript.absolutePath, "--print-build-info")
        }
        val exitCode = exec.result.get().exitValue
        val stdout = exec.standardOutput.asText.get().trim()
        val stderr = exec.standardError.asText.get().trim()
        Triple(exitCode, stdout, stderr)
    }.getOrNull()
} else {
    null
}

val parsedBuildInfo: Map<*, *>? = if (nodeExecOutput != null) {
    val (exitCode, stdout, stderr) = nodeExecOutput
    if (exitCode != 0) {
        error(stderr.ifEmpty { "android-client-apk.js --print-build-info failed with exit code $exitCode" })
    }
    JsonSlurper().parseText(stdout) as? Map<*, *>
} else {
    null
}

fun fallbackChannel(): String {
    if (suppliedAndroidChannel.isNotEmpty()) return suppliedAndroidChannel
    val explicit = environmentValue("SONA_CHANNEL").lowercase()
    if (explicit in validAndroidChannels) return explicit
    if (environmentValue("GITHUB_REF").startsWith("refs/tags/v")) return "stable"
    if (environmentValue("SONA_NIGHTLY") == "1" ||
        environmentValue("GITHUB_WORKFLOW").lowercase().contains("nightly")
    ) {
        return "nightly"
    }
    if (environmentValue("CI") == "true" || environmentValue("GITHUB_ACTIONS") == "true") {
        return "ci"
    }
    return "dev"
}

val sonaAndroidChannel = (parsedBuildInfo?.get("channel") as? String)?.trim()?.takeIf(String::isNotEmpty)
    ?: fallbackChannel()
require(sonaAndroidChannel in validAndroidChannels) {
    "SONA_ANDROID_CHANNEL must be one of: ${validAndroidChannels.joinToString(", ")}"
}

val sonaBuildNumber = (parsedBuildInfo?.get("buildNumber") as? String)?.trim()?.takeIf(String::isNotEmpty)
    ?: environmentValue("GITHUB_RUN_NUMBER").ifEmpty { environmentValue("SONA_BUILD_NUMBER") }.ifEmpty { null }

if (parsedBuildInfo == null && sonaAndroidChannel == "nightly") {
    require(suppliedAndroidVersionName.isNotEmpty() || sonaBuildNumber != null) {
        "SONA_ANDROID_VERSION_NAME is required for nightly builds"
    }
    require(suppliedAndroidVersionCode.isNotEmpty() || sonaBuildNumber != null) {
        "SONA_ANDROID_VERSION_CODE is required for nightly builds"
    }
}

val sonaBuildSemver = (parsedBuildInfo?.get("semver") as? String)?.trim()?.takeIf(String::isNotEmpty)
    ?: sonaFallbackSemver
val sonaCommitSha = (parsedBuildInfo?.get("commitSha") as? String)?.trim()?.takeIf(String::isNotEmpty)
    ?: environmentValue("SONA_COMMIT_SHA").ifEmpty { "unknown" }
val sonaIsDirty = (parsedBuildInfo?.get("isDirty") as? Boolean) ?: false
val hasExplicitBuildTimestamp = environmentValue("SOURCE_DATE_EPOCH").isNotEmpty() ||
    environmentValue("SONA_BUILD_TIMESTAMP").isNotEmpty()
// Avoid invalidating BuildConfig / Kotlin compilation on every local Gradle invocation when no timestamp is pinned.
val sonaBuildTimestamp = if (hasExplicitBuildTimestamp) {
    (parsedBuildInfo?.get("buildTimestamp") as? String)?.trim().orEmpty()
} else {
    ""
}

val fallbackDisplayVersion = when (sonaAndroidChannel) {
    "stable" -> sonaBuildSemver
    "nightly" -> "$sonaBuildSemver-nightly.${sonaBuildNumber ?: "0"}"
    "ci" -> {
        val numPart = sonaBuildNumber?.let { "ci.$it" } ?: "ci"
        "$sonaBuildSemver+$numPart.$sonaCommitSha"
    }
    else -> "$sonaBuildSemver+dev.$sonaCommitSha"
}

val sonaAndroidVersionName = suppliedAndroidVersionName.ifEmpty {
    (parsedBuildInfo?.get("versionName") as? String)?.trim()?.takeIf(String::isNotEmpty)
        ?: fallbackDisplayVersion
}
val sonaDisplayVersion = suppliedAndroidVersionName.ifEmpty {
    (parsedBuildInfo?.get("displayVersion") as? String)?.trim()?.takeIf(String::isNotEmpty)
        ?: sonaAndroidVersionName
}
val sonaIsUpdateSupported = (parsedBuildInfo?.get("isUpdateSupported") as? Boolean)
    ?: (sonaAndroidChannel == "stable" || sonaAndroidChannel == "nightly")

val sonaAndroidVersionCodeValue = suppliedAndroidVersionCode.ifEmpty {
    (parsedBuildInfo?.get("versionCode") as? Number)?.toLong()?.toString()
        ?: if (sonaAndroidChannel in setOf("nightly", "ci", "stable")) sonaBuildNumber ?: "1" else "1"
}
val parsedAndroidVersionCode = sonaAndroidVersionCodeValue.toLongOrNull()
require(
    sonaAndroidVersionCodeValue.matches(Regex("[0-9]+")) &&
        parsedAndroidVersionCode != null &&
        parsedAndroidVersionCode in 1L..maximumAndroidVersionCode,
) {
    "SONA_ANDROID_VERSION_CODE must be an integer from 1 to $maximumAndroidVersionCode"
}
val sonaAndroidVersionCode = checkNotNull(parsedAndroidVersionCode).toInt()
val sonaAndroidApplicationId = if (sonaAndroidChannel == "nightly") {
    "com.sona.android.nightly"
} else {
    "com.sona.android"
}
val sonaAndroidAppName = if (sonaAndroidChannel == "nightly") "Sona Nightly" else "Sona"

val sonaAndroidAbis = providers.environmentVariable("SONA_ANDROID_ABIS")
    .orElse("arm64-v8a,x86_64")
    .get()
    .split(',')
    .map(String::trim)
    .filter(String::isNotEmpty)
    .distinct()

require(sonaAndroidAbis.isNotEmpty()) {
    "SONA_ANDROID_ABIS must select at least one Android ABI"
}

data class AndroidSigningEnv(
    val storePath: String,
    val storePassword: String,
    val keyAlias: String,
    val keyPassword: String,
)

fun resolveAndroidSigningEnv(
    kind: String,
    pathVar: String,
    storePasswordVar: String,
    aliasVar: String,
    keyPasswordVar: String,
): AndroidSigningEnv? {
    val values = listOf(
        pathVar to environmentValue(pathVar),
        storePasswordVar to environmentValue(storePasswordVar),
        aliasVar to environmentValue(aliasVar),
        keyPasswordVar to environmentValue(keyPasswordVar),
    )
    val presentCount = values.count { it.second.isNotEmpty() }
    if (presentCount == 0) {
        return null
    }
    require(presentCount == values.size) {
        "Incomplete Android $kind signing configuration; set all of: " +
            values.joinToString(", ") { it.first }
    }
    val storePath = values[0].second
    require(file(storePath).isFile) {
        "Android $kind keystore file does not exist: $storePath"
    }
    return AndroidSigningEnv(
        storePath = storePath,
        storePassword = values[1].second,
        keyAlias = values[2].second,
        keyPassword = values[3].second,
    )
}

val releaseSigningEnv = resolveAndroidSigningEnv(
    kind = "release",
    pathVar = "SONA_ANDROID_KEYSTORE_PATH",
    storePasswordVar = "SONA_ANDROID_KEYSTORE_PASSWORD",
    aliasVar = "SONA_ANDROID_KEY_ALIAS",
    keyPasswordVar = "SONA_ANDROID_KEY_PASSWORD",
)
val debugSigningEnv = resolveAndroidSigningEnv(
    kind = "debug",
    pathVar = "SONA_ANDROID_DEBUG_KEYSTORE_PATH",
    storePasswordVar = "SONA_ANDROID_DEBUG_KEYSTORE_PASSWORD",
    aliasVar = "SONA_ANDROID_DEBUG_KEY_ALIAS",
    keyPasswordVar = "SONA_ANDROID_DEBUG_KEY_PASSWORD",
)

android {
    namespace = "com.sona.android.app"
    compileSdk {
        version = release(37) {
            minorApiLevel = 2
        }
    }

    if (releaseSigningEnv != null || debugSigningEnv != null) {
        signingConfigs {
            if (debugSigningEnv != null) {
                getByName("debug") {
                    storeFile = file(debugSigningEnv.storePath)
                    storePassword = debugSigningEnv.storePassword
                    keyAlias = debugSigningEnv.keyAlias
                    keyPassword = debugSigningEnv.keyPassword
                }
            }
            if (releaseSigningEnv != null) {
                create("release") {
                    storeFile = file(releaseSigningEnv.storePath)
                    storePassword = releaseSigningEnv.storePassword
                    keyAlias = releaseSigningEnv.keyAlias
                    keyPassword = releaseSigningEnv.keyPassword
                }
            }
        }
    }

    defaultConfig {
        applicationId = sonaAndroidApplicationId
        minSdk = 24
        targetSdk = 37
        versionCode = sonaAndroidVersionCode
        versionName = sonaAndroidVersionName
        manifestPlaceholders["sonaAppName"] = sonaAndroidAppName
        buildConfigField("String", "APP_NAME", "\"${sonaAndroidAppName.escapeBuildConfig()}\"")
        buildConfigField("String", "UPDATE_CHANNEL", "\"${sonaAndroidChannel.escapeBuildConfig()}\"")
        buildConfigField("String", "BUILD_SEMVER", "\"${sonaBuildSemver.escapeBuildConfig()}\"")
        buildConfigField("String", "COMMIT_SHA", "\"${sonaCommitSha.escapeBuildConfig()}\"")
        buildConfigField("boolean", "IS_DIRTY", sonaIsDirty.toString())
        buildConfigField("String", "BUILD_NUMBER", "\"${(sonaBuildNumber ?: "").escapeBuildConfig()}\"")
        buildConfigField("String", "BUILD_TIMESTAMP", "\"${sonaBuildTimestamp.escapeBuildConfig()}\"")
        buildConfigField("String", "DISPLAY_VERSION", "\"${sonaDisplayVersion.escapeBuildConfig()}\"")
        buildConfigField("boolean", "IS_UPDATE_SUPPORTED", sonaIsUpdateSupported.toString())
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
            if (releaseSigningEnv != null) {
                signingConfig = signingConfigs.getByName("release")
            }
        }
        create("benchmark") {
            initWith(getByName("release"))
            isDebuggable = false
            signingConfig = signingConfigs.getByName("debug")
            matchingFallbacks += listOf("release")
        }
    }

    buildFeatures {
        buildConfig = true
        compose = true
    }

    compileOptions {
        isCoreLibraryDesugaringEnabled = true
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    androidResources {
        localeFilters += listOf("en", "b+zh+Hans", "b+zh+Hant", "ja", "ko")
    }

    packaging {
        jniLibs {
            useLegacyPackaging = true
        }
        resources {
            excludes += setOf(
                "/META-INF/{AL2.0,LGPL2.1}",
                "/META-INF/LICENSE*",
                "/META-INF/NOTICE*",
                "/META-INF/androidx/**/LICENSE.txt",
                "/META-INF/versions/9/previous-compilation-data.bin",
                "/DebugProbesKt.bin",
                "/kotlin-tooling-metadata.json",
            )
        }
    }

    lint {
        // The dynamic split list is verified against both generated APKs below.
        disable += setOf("ChromeOsAbiSupport", "GradleDependency")
        enable += setOf("MissingTranslation", "ExtraTranslation")
        lintConfig = file("lint.xml")
        warningsAsErrors = true
    }

    splits {
        abi {
            isEnable = true
            reset()
            include(*sonaAndroidAbis.toTypedArray())
            isUniversalApk = false
        }
    }
}

dependencies {
    coreLibraryDesugaring("com.android.tools:desugar_jdk_libs:2.1.5")

    implementation(project(":application"))
    implementation(project(":adapters:android"))
    implementation(project(":adapters:uniffi"))

    implementation(platform("androidx.compose:compose-bom:2026.12.00"))
    implementation("androidx.activity:activity-compose:1.13.1")
    implementation("androidx.appcompat:appcompat:1.8.0")
    implementation("androidx.core:core-ktx:1.20.0")
    implementation("androidx.compose.material:material-icons-extended")
    implementation("androidx.compose.material3:material3")
    implementation("com.composables:icons-lucide:1.1.0")
    implementation("androidx.compose.material3.adaptive:adaptive-navigation")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.ui:ui-tooling-preview")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.11.1")
    implementation("androidx.lifecycle:lifecycle-process:2.11.1")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.11.1")
    implementation("androidx.lifecycle:lifecycle-viewmodel-ktx:2.11.1")
    implementation("androidx.navigation:navigation-compose:2.10.2")
    implementation("androidx.profileinstaller:profileinstaller:1.4.1")
    implementation("androidx.work:work-runtime-ktx:2.12.0")
    implementation("androidx.camera:camera-core:1.7.0")
    implementation("androidx.camera:camera-camera2:1.7.0")
    implementation("androidx.camera:camera-lifecycle:1.7.0")
    implementation("androidx.camera:camera-view:1.7.0")
    implementation("com.google.zxing:core:3.6.0")
    implementation("org.rustls:rustls-platform-verifier:0.2.0")

    debugImplementation("androidx.compose.ui:ui-tooling")

    testImplementation("junit:junit:4.13.2")
    testImplementation("org.jetbrains.kotlinx:kotlinx-coroutines-test:1.11.0")
}
