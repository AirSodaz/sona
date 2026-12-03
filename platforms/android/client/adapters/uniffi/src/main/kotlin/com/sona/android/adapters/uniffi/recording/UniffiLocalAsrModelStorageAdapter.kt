package com.sona.android.adapters.uniffi.recording

import android.content.Context
import com.sona.android.adapters.uniffi.settings.UniffiNetworkProxyAdapter
import com.sona.android.application.recording.AsrMode
import com.sona.android.application.recording.LocalAsrDownloadProgress
import com.sona.android.application.recording.LocalAsrDownloadProgressListener
import com.sona.android.application.recording.LocalAsrDownloadStage
import com.sona.android.application.recording.LocalAsrModel
import com.sona.android.application.recording.LocalAsrModelSource
import com.sona.android.application.recording.LocalAsrModelStoragePort
import com.sona.android.application.recording.LocalSherpaConfig
import com.sona.android.application.recording.LocalSherpaModelFiles
import com.sona.android.application.settings.DownloadMirror
import com.sona.android.application.settings.GitHubMirrorStrategy
import com.sona.android.application.settings.HuggingFaceMirrorStrategy
import com.sona.android.application.settings.MirrorPreferences
import com.sona.android.application.settings.NetworkProxyConfig
import com.sona.android.application.settings.NetworkProxyMode
import uniffi.sona_uniffi_bind.FfiGitHubMirrorStrategy
import uniffi.sona_uniffi_bind.FfiHuggingFaceMirrorStrategy
import uniffi.sona_uniffi_bind.FfiInstalledLocalAsrModel
import uniffi.sona_uniffi_bind.FfiMirrorPreferences
import uniffi.sona_uniffi_bind.FfiModelDownloadObserver
import uniffi.sona_uniffi_bind.FfiModelDownloadProgress
import uniffi.sona_uniffi_bind.FfiModelDownloadStage
import uniffi.sona_uniffi_bind.FfiNetworkProxyConfig
import uniffi.sona_uniffi_bind.FfiNetworkProxyMode
import uniffi.sona_uniffi_bind.FfiSecret
import uniffi.sona_uniffi_bind.deleteLocalAsrModel
import uniffi.sona_uniffi_bind.downloadLocalAsrModelWithNetwork
import uniffi.sona_uniffi_bind.listInstalledLocalAsrModels
import uniffi.sona_uniffi_bind.validateLocalAsrModel

internal interface UniffiLocalAsrModelStorageBindings {
    fun list(modelsDir: String, numThreads: UInt): List<FfiInstalledLocalAsrModel>

    suspend fun download(
        modelId: String,
        modelsDir: String,
        numThreads: UInt,
        mirrorPreferences: MirrorPreferences,
        proxy: NetworkProxyConfig,
        observer: FfiModelDownloadObserver,
    ): FfiInstalledLocalAsrModel

    suspend fun validate(modelId: String, modelsDir: String): Boolean

    fun delete(modelId: String, modelsDir: String)
}

internal object GeneratedUniffiLocalAsrModelStorageBindings : UniffiLocalAsrModelStorageBindings {
    override fun list(modelsDir: String, numThreads: UInt): List<FfiInstalledLocalAsrModel> =
        listInstalledLocalAsrModels(modelsDir, numThreads)

    override suspend fun download(
        modelId: String,
        modelsDir: String,
        numThreads: UInt,
        mirrorPreferences: MirrorPreferences,
        proxy: NetworkProxyConfig,
        observer: FfiModelDownloadObserver,
    ): FfiInstalledLocalAsrModel = downloadLocalAsrModelWithNetwork(
        modelId = modelId,
        modelsDir = modelsDir,
        numThreads = numThreads,
        mirrorPreferences = mirrorPreferences.toFfi(),
        proxy = proxy.toFfi(),
        observer = observer,
    )

    override suspend fun validate(modelId: String, modelsDir: String): Boolean =
        validateLocalAsrModel(modelId, modelsDir)

    override fun delete(modelId: String, modelsDir: String) {
        deleteLocalAsrModel(modelId, modelsDir)
    }
}

class UniffiLocalAsrModelStorageAdapter internal constructor(
    private val modelsDir: String,
    private val bindings: UniffiLocalAsrModelStorageBindings,
    private val modelSources: AndroidModelSourceRepository = AndroidModelSourceRepository(),
    private val proxyResolver: (NetworkProxyConfig) -> NetworkProxyConfig = { proxy ->
        UniffiNetworkProxyAdapter.resolveEffectiveProxy(proxy, null)
    },
) : LocalAsrModelStoragePort {
    constructor(
        modelsDir: String,
        context: Context? = null,
        modelSources: AndroidModelSourceRepository = AndroidModelSourceRepository(),
    ) : this(
        modelsDir = modelsDir,
        bindings = GeneratedUniffiLocalAsrModelStorageBindings,
        modelSources = modelSources,
        proxyResolver = { proxy -> UniffiNetworkProxyAdapter.resolveEffectiveProxy(proxy, context) },
    )

    private val sourceNamesById: Map<String, String> by lazy {
        modelSources.loadSources()
            .mapNotNull { source ->
                source.name.takeIf { it.isNotBlank() }?.let { source.id to it }
            }
            .toMap()
    }

    init {
        require(modelsDir.isNotBlank()) { "Models directory must not be blank." }
    }

    override fun listInstalledModels(numThreads: Int): List<LocalAsrModel> =
        bindings.list(modelsDir, numThreads.toBindingThreads())
            .map { it.toApplication(sourceNamesById) }

    override suspend fun downloadModel(
        modelId: String,
        numThreads: Int,
        progress: LocalAsrDownloadProgressListener,
    ): LocalAsrModel = downloadModel(modelId, numThreads, MirrorPreferences(), NetworkProxyConfig(), progress)

    override suspend fun downloadModel(
        modelId: String,
        numThreads: Int,
        mirror: DownloadMirror,
        progress: LocalAsrDownloadProgressListener,
    ): LocalAsrModel = downloadModel(
        modelId = modelId,
        numThreads = numThreads,
        mirrorPreferences = mirror.toMirrorPreferences(),
        proxy = NetworkProxyConfig(),
        progress = progress,
    )

    override suspend fun downloadModel(
        modelId: String,
        numThreads: Int,
        mirrorPreferences: MirrorPreferences,
        proxy: NetworkProxyConfig,
        progress: LocalAsrDownloadProgressListener,
    ): LocalAsrModel = bindings.download(
        modelId = modelId,
        modelsDir = modelsDir,
        numThreads = numThreads.toBindingThreads(),
        mirrorPreferences = mirrorPreferences,
        proxy = proxyResolver(proxy),
        observer = object : FfiModelDownloadObserver {
            override fun onProgress(event: FfiModelDownloadProgress) {
                progress.onProgress(event.toApplication())
            }
        },
    ).toApplication(sourceNamesById)

    override suspend fun validateModel(modelId: String): Boolean =
        bindings.validate(modelId, modelsDir)

    override suspend fun deleteModel(modelId: String) {
        bindings.delete(modelId, modelsDir)
    }
}

internal fun sanitizeLocalModelDisplayName(displayName: String): String = displayName
    .replace(Regex("""\s*\(\s*int8\s*\)\s*""", RegexOption.IGNORE_CASE), " ")
    .replace(Regex("""(?i)(?:^|\s+)int8(?:\s+|$)"""), " ")
    .replace(Regex("""\s{2,}"""), " ")
    .trim()

internal fun FfiInstalledLocalAsrModel.toApplication(
    sourceNamesById: Map<String, String> = emptyMap(),
): LocalAsrModel = LocalAsrModel(
    id = id,
    displayName = sourceNamesById[id] ?: sanitizeLocalModelDisplayName(displayName),
    config = LocalSherpaConfig(
        modelPath = modelPath,
        numThreads = numThreads.toInt(),
        modelType = modelType,
        punctuationModel = punctuationModelPath,
        vadModel = vadModelPath,
        fileConfig = LocalSherpaModelFiles(
            encoder = files.encoder,
            decoder = files.decoder,
            model = files.model,
            joiner = files.joiner,
            tokens = files.tokens,
            convFrontend = files.convFrontend,
            encoderAdaptor = files.encoderAdaptor,
            llm = files.llm,
            embedding = files.embedding,
            tokenizer = files.tokenizer,
            mmproj = files.mmproj,
            preprocessor = files.preprocessor,
            uncachedDecoder = files.uncachedDecoder,
            cachedDecoder = files.cachedDecoder,
            mergedDecoder = files.mergedDecoder,
        ),
    ),
    supportedModes = modes.mapNotNullTo(mutableSetOf()) {
        when (it) {
            "streaming" -> AsrMode.STREAMING
            "batch" -> AsrMode.BATCH
            else -> null
        }
    },
    sizeBytes = sizeBytes.toLongSaturated(),
    source = LocalAsrModelSource.CATALOG,
)

internal fun FfiModelDownloadProgress.toApplication(): LocalAsrDownloadProgress =
    LocalAsrDownloadProgress(
        modelId = modelId,
        stage = when (stage) {
            FfiModelDownloadStage.DOWNLOADING -> LocalAsrDownloadStage.DOWNLOADING
            FfiModelDownloadStage.VERIFYING -> LocalAsrDownloadStage.VERIFYING
            FfiModelDownloadStage.INSTALLING -> LocalAsrDownloadStage.INSTALLING
        },
        downloadedBytes = downloadedBytes.toLongSaturated(),
        totalBytes = totalBytes.toLongSaturated(),
    )

private fun Int.toBindingThreads(): UInt {
    require(this in 1..8) { "Model thread count must be between 1 and 8." }
    return toUInt()
}

private fun ULong.toLongSaturated(): Long =
    coerceAtMost(Long.MAX_VALUE.toULong()).toLong()

internal fun MirrorPreferences.toFfi(): FfiMirrorPreferences = FfiMirrorPreferences(
    githubMirror = when (githubMirror) {
        GitHubMirrorStrategy.AUTO -> FfiGitHubMirrorStrategy.AUTO
        GitHubMirrorStrategy.DIRECT -> FfiGitHubMirrorStrategy.DIRECT
        GitHubMirrorStrategy.GH_NET -> FfiGitHubMirrorStrategy.GHNET
        GitHubMirrorStrategy.GH_PROXY -> FfiGitHubMirrorStrategy.GHPROXY
        GitHubMirrorStrategy.CUSTOM -> FfiGitHubMirrorStrategy.CUSTOM
    },
    githubCustomMirrorUrl = githubCustomMirrorUrl,
    huggingfaceMirror = when (huggingfaceMirror) {
        HuggingFaceMirrorStrategy.AUTO -> FfiHuggingFaceMirrorStrategy.AUTO
        HuggingFaceMirrorStrategy.DIRECT -> FfiHuggingFaceMirrorStrategy.DIRECT
        HuggingFaceMirrorStrategy.HF_MIRROR -> FfiHuggingFaceMirrorStrategy.HF_MIRROR
        HuggingFaceMirrorStrategy.CUSTOM -> FfiHuggingFaceMirrorStrategy.CUSTOM
    },
    huggingfaceCustomMirrorUrl = huggingfaceCustomMirrorUrl,
)

internal fun NetworkProxyConfig.toFfi(): FfiNetworkProxyConfig = FfiNetworkProxyConfig(
    mode = when (mode) {
        NetworkProxyMode.SYSTEM -> FfiNetworkProxyMode.SYSTEM
        NetworkProxyMode.DIRECT -> FfiNetworkProxyMode.DIRECT
        NetworkProxyMode.CUSTOM -> FfiNetworkProxyMode.CUSTOM
    },
    url = url,
    username = username,
    password = password?.takeIf { it.isNotEmpty() }?.let(::FfiSecret),
)
