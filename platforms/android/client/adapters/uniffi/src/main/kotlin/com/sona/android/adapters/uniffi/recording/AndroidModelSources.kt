package com.sona.android.adapters.uniffi.recording

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import java.io.InputStream

data class AndroidModelSource(
    val id: String,
    val name: String,
    val modelType: String,
    val quantization: String = "int8",
    val size: String,
    val languages: List<String> = emptyList(),
    val languageMode: String = "auto",
    val modes: List<String> = emptyList(),
    val isRecommended: Boolean = false,
    val description: String? = null,
)

class AndroidModelSourceRepository(
    private val resourceStreamProvider: () -> InputStream? = {
        AndroidModelSourceRepository::class.java.classLoader
            ?.getResourceAsStream("android-model-sources.json")
    },
) {
    private val json = Json {
        ignoreUnknownKeys = true
        isLenient = true
    }

    fun loadSources(): List<AndroidModelSource> {
        val stream = try {
            resourceStreamProvider()
        } catch (_: Throwable) {
            null
        }

        val parsed = if (stream != null) {
            try {
                val text = stream.bufferedReader().use { it.readText() }
                parseSourcesJson(text)
            } catch (_: Throwable) {
                FALLBACK_SOURCES
            }
        } else {
            FALLBACK_SOURCES
        }

        return parsed.filter { it.quantization.equals("int8", ignoreCase = true) }
    }

    private fun parseSourcesJson(text: String): List<AndroidModelSource> {
        val root = json.parseToJsonElement(text).jsonObject
        val modelsArray = root["models"]?.jsonArray ?: return FALLBACK_SOURCES
        return modelsArray.mapNotNull { element ->
            val obj = element.jsonObject
            val id = obj["id"]?.jsonPrimitive?.content ?: return@mapNotNull null
            val name = obj["name"]?.jsonPrimitive?.content ?: id
            val modelType = obj["modelType"]?.jsonPrimitive?.content ?: ""
            val quantization = obj["quantization"]?.jsonPrimitive?.content ?: "int8"
            val size = obj["size"]?.jsonPrimitive?.content ?: ""
            val languages = obj["languages"]?.jsonArray?.mapNotNull { it.jsonPrimitive.content } ?: emptyList()
            val languageMode = obj["languageMode"]?.jsonPrimitive?.content ?: "auto"
            val modes = obj["modes"]?.jsonArray?.mapNotNull { it.jsonPrimitive.content } ?: emptyList()
            val isRecommended = obj["isRecommended"]?.jsonPrimitive?.booleanOrNull ?: false
            val description = obj["description"]?.jsonPrimitive?.content

            AndroidModelSource(
                id = id,
                name = name,
                modelType = modelType,
                quantization = quantization,
                size = size,
                languages = languages,
                languageMode = languageMode,
                modes = modes,
                isRecommended = isRecommended,
                description = description,
            )
        }
    }

    companion object {
        val FALLBACK_SOURCES: List<AndroidModelSource> = listOf(
            AndroidModelSource(
                id = "sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17",
                name = "SenseVoice",
                modelType = "sensevoice",
                quantization = "int8",
                size = "~228 MB",
                languages = listOf("en", "ja", "ko", "yue", "zh"),
                languageMode = "selectable",
                modes = listOf("streaming", "batch"),
                isRecommended = true,
                description = "Multi-language (Chinese, English, Japanese, Korean, Cantonese) high-accuracy recognition, recommended for mobile devices",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-fire-red-asr2-ctc-zh_en-int8-2026-02-25",
                name = "FireRedASR2 CTC",
                modelType = "fire-red-asr-ctc",
                quantization = "int8",
                size = "~740 MB",
                languages = listOf("en", "zh"),
                languageMode = "auto",
                modes = listOf("streaming", "batch"),
                isRecommended = false,
                description = "Fast Chinese and English CTC recognition model with native token timestamps",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-rumble-2-flash-int8-2026-12-04",
                name = "Rumble-2-Flash",
                modelType = "qwen3-asr",
                quantization = "int8",
                size = "~628 MB",
                languages = listOf("af", "ar", "bn", "bs", "ca", "ceb", "cs", "da", "de", "el", "en", "es", "eu", "fa", "fi", "fil", "fr", "hi", "hr", "hu", "id", "is", "it", "ja", "ko", "lt", "lv", "mk", "ms", "mt", "nb", "nl", "pl", "pt", "ro", "ru", "sq", "sr", "sv", "th", "tr", "uk", "vi", "yue", "zh"),
                languageMode = "auto",
                modes = listOf("streaming", "batch"),
                isRecommended = false,
                description = "Lightweight multilingual recognition model supporting 45 languages with strong noise robustness",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-whisper-turbo",
                name = "Whisper Large Turbo",
                modelType = "whisper",
                quantization = "int8",
                size = "~989 MB",
                languages = listOf("af", "am", "ar", "as", "az", "ba", "be", "bg", "bn", "bo", "br", "bs", "ca", "cs", "cy", "da", "de", "el", "en", "es", "et", "eu", "fa", "fi", "fo", "fr", "gl", "gu", "ha", "haw", "he", "hi", "hr", "ht", "hu", "hy", "id", "is", "it", "ja", "jw", "ka", "kk", "km", "kn", "ko", "la", "lb", "ln", "lo", "lt", "lv", "mg", "mi", "mk", "ml", "mn", "mr", "ms", "mt", "my", "ne", "nl", "nn", "no", "oc", "pa", "pl", "ps", "pt", "ro", "ru", "sa", "sd", "si", "sk", "sl", "sn", "so", "sq", "sr", "su", "sv", "sw", "ta", "te", "tg", "th", "tk", "tl", "tr", "tt", "uk", "ur", "uz", "vi", "yi", "yo", "yue", "zh"),
                languageMode = "selectable",
                modes = listOf("streaming", "batch"),
                // Intentionally false on Android (~989 MB); mobile defaults recommend lighter SenseVoice.
                isRecommended = false,
                description = "Fast multilingual Whisper model covering 99 languages",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-whisper-medium-aishell",
                name = "Whisper Medium-AISHELL",
                modelType = "whisper",
                quantization = "int8",
                size = "~902 MB",
                languages = listOf("en", "zh"),
                languageMode = "selectable",
                modes = listOf("streaming", "batch"),
                isRecommended = false,
                description = "Whisper medium fine-tuned on AISHELL for improved Chinese recognition",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-nemo-canary-180m-flash-en-es-de-fr-int8",
                name = "Canary 180M Flash",
                modelType = "canary",
                quantization = "int8",
                size = "~198 MB",
                languages = listOf("de", "en", "es", "fr"),
                languageMode = "selectable",
                modes = listOf("streaming", "batch"),
                isRecommended = false,
                description = "Compact NVIDIA multilingual model for English, Spanish, German, and French with native punctuation",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-nemo-haas-ja-v1.5-int8",
                name = "Haas-ja v1.5",
                modelType = "parakeet-tdt",
                quantization = "int8",
                size = "~866 MB",
                languages = listOf("ja"),
                languageMode = "fixed",
                modes = listOf("streaming", "batch"),
                isRecommended = false,
                description = "Latest high-accuracy Japanese FastConformer-TDT recognition model with improved punctuation and noise robustness",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-nemo-haas-ja-v1.0-int8",
                name = "Haas-ja v1.0",
                modelType = "parakeet-tdt",
                quantization = "int8",
                size = "~629 MB",
                languages = listOf("ja"),
                languageMode = "fixed",
                modes = listOf("streaming", "batch"),
                isRecommended = false,
                description = "High-accuracy Japanese FastConformer-TDT recognition model",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-x-asr-160ms-streaming-zipformer-transducer-zh-en-punct-int8-2026-06-05",
                name = "X-ASR 160ms",
                modelType = "zipformer",
                quantization = "int8",
                size = "~128 MB",
                languages = listOf("en", "zh"),
                languageMode = "auto",
                modes = listOf("streaming"),
                isRecommended = false,
                description = "Low-latency Chinese and English streaming recognition model",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-x-asr-1920ms-streaming-zipformer-transducer-zh-en-punct-int8-2026-06-05",
                name = "X-ASR 1920ms",
                modelType = "zipformer",
                quantization = "int8",
                size = "~128 MB",
                languages = listOf("en", "zh"),
                languageMode = "auto",
                modes = listOf("streaming"),
                isRecommended = false,
                description = "Higher-accuracy Chinese and English streaming recognition model",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-streaming-paraformer-trilingual-zh-cantonese-en-int8",
                name = "Paraformer Trilingual",
                modelType = "paraformer",
                quantization = "int8",
                size = "~227 MB",
                languages = listOf("en", "yue", "zh"),
                languageMode = "auto",
                modes = listOf("streaming"),
                isRecommended = false,
                description = "Trilingual streaming recognition model for Chinese, Cantonese, and English with low latency",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8",
                name = "Parakeet TDT 0.6B V3",
                modelType = "parakeet-tdt",
                quantization = "int8",
                size = "~640 MB",
                languages = listOf("bg", "cs", "da", "de", "el", "en", "es", "et", "fi", "fr", "hr", "hu", "it", "lt", "lv", "mt", "nl", "pl", "pt", "ro", "ru", "sk", "sl", "sv", "uk"),
                languageMode = "auto",
                modes = listOf("streaming", "batch"),
                isRecommended = false,
                description = "High-accuracy FastConformer-TDT model supporting 25 European languages with punctuation",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-nemo-parakeet-tdt-0.6b-ultra-int8",
                name = "Parakeet TDT 0.6B Ultra",
                modelType = "parakeet-tdt",
                quantization = "int8",
                size = "~640 MB",
                languages = listOf("bg", "cs", "da", "de", "el", "en", "es", "et", "fi", "fr", "hr", "hu", "it", "lt", "lv", "mt", "nl", "pl", "pt", "ro", "ru", "sk", "sl", "sv", "uk"),
                languageMode = "auto",
                modes = listOf("streaming", "batch"),
                isRecommended = false,
                description = "Post-trained high-accuracy Parakeet TDT model for 25 European languages",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-nemo-parakeet-tdt-0.6b-redux-int8",
                name = "Parakeet TDT 0.6B Redux",
                modelType = "parakeet-tdt",
                quantization = "int8",
                size = "~640 MB",
                languages = listOf("bg", "cs", "da", "de", "el", "en", "es", "et", "fi", "fr", "hr", "hu", "it", "lt", "lv", "mt", "nl", "pl", "pt", "ro", "ru", "sk", "sl", "sv", "uk"),
                languageMode = "auto",
                modes = listOf("streaming", "batch"),
                isRecommended = false,
                description = "Compressed Parakeet TDT model for 25 European languages",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-nemo-parakeet-unified-en-0.6b-int8-streaming-240ms",
                name = "Parakeet Unified 240ms",
                modelType = "parakeet-unified",
                quantization = "int8",
                size = "~632 MB",
                languages = listOf("en"),
                languageMode = "fixed",
                modes = listOf("streaming"),
                isRecommended = false,
                description = "Low-latency native English streaming FastConformer model",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-nemo-parakeet-unified-en-0.6b-int8-streaming-1120ms",
                name = "Parakeet Unified 1120ms",
                modelType = "parakeet-unified",
                quantization = "int8",
                size = "~632 MB",
                languages = listOf("en"),
                languageMode = "fixed",
                modes = listOf("streaming"),
                isRecommended = false,
                description = "High-accuracy native English streaming FastConformer model",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-qwen3-asr-0.6B-int8-2026-03-25",
                name = "Qwen3 ASR 0.6B",
                modelType = "qwen3-asr",
                quantization = "int8",
                size = "~941 MB",
                languages = listOf("ar", "cs", "da", "de", "el", "en", "es", "fa", "fi", "fil", "fr", "hi", "hu", "id", "it", "ja", "ko", "mk", "ms", "nl", "pl", "pt", "ro", "ru", "sv", "th", "tr", "vi", "yue", "zh"),
                languageMode = "auto",
                modes = listOf("streaming", "batch"),
                isRecommended = false,
                description = "Qwen3 architecture compact on-device ASR model",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-funasr-nano-int8-2025-12-30",
                name = "FunASR Nano",
                modelType = "funasr-nano",
                quantization = "int8",
                size = "~963 MB",
                languages = listOf("en", "ja", "zh"),
                languageMode = "selectable",
                modes = listOf("streaming", "batch"),
                isRecommended = false,
                description = "FunASR compact model with Qwen-0.6B backbone",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-dolphin-small-ctc-multi-lang-int8-2025-04-02",
                name = "Dolphin Small Multi-Lang",
                modelType = "dolphin",
                quantization = "int8",
                size = "~239 MB",
                languages = listOf("ar", "az", "ba", "bn", "fa", "fil", "gu", "hi", "id", "ja", "jv", "kab", "kk", "km", "ko", "ks", "ky", "lo", "mn", "mr", "ms", "my", "ne", "or", "pa", "ps", "ru", "si", "su", "ta", "te", "tg", "th", "tl", "ug", "ur", "uz", "vi", "yue", "zh"),
                languageMode = "auto",
                modes = listOf("streaming", "batch"),
                isRecommended = false,
                description = "Compact multilingual CTC speech recognition model with low memory footprint",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-omnilingual-asr-1600-languages-300M-ctc-v2-int8-2026-02-05",
                name = "Omnilingual ASR 300M",
                modelType = "omnilingual",
                quantization = "int8",
                size = "~236 MB",
                languages = listOf("ar", "bn", "de", "el", "en", "es", "fa", "fil", "fr", "hi", "id", "it", "ja", "ko", "ms", "my", "nl", "pl", "pt", "ro", "ru", "th", "tr", "uk", "ur", "vi", "yue", "zh"),
                languageMode = "auto",
                modes = listOf("streaming", "batch"),
                isRecommended = false,
                description = "Compact multilingual streaming and batch recognition model covering more than 1,600 languages",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-moonshine-base-zh-quantized-2026-02-27",
                name = "Moonshine Base ZH",
                modelType = "moonshine",
                quantization = "int8",
                size = "~135 MB",
                languages = listOf("en", "zh"),
                languageMode = "auto",
                modes = listOf("streaming", "batch"),
                isRecommended = false,
                description = "Lightweight Chinese speech recognition model, low energy consumption and fast response",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-moonshine-base-en-quantized-2026-02-27",
                name = "Moonshine Base EN",
                modelType = "moonshine",
                quantization = "int8",
                size = "~135 MB",
                languages = listOf("en"),
                languageMode = "fixed",
                modes = listOf("streaming", "batch"),
                isRecommended = false,
                description = "Lightweight English speech recognition model, balancing accuracy and inference speed",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-moonshine-tiny-en-quantized-2026-02-27",
                name = "Moonshine Tiny EN",
                modelType = "moonshine",
                quantization = "int8",
                size = "~42 MB",
                languages = listOf("en"),
                languageMode = "fixed",
                modes = listOf("streaming", "batch"),
                isRecommended = false,
                description = "Ultra-lightweight English speech recognition model, ideal for low-spec mobile environments",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-moonshine-base-ja-quantized-2026-02-27",
                name = "Moonshine Base JA",
                modelType = "moonshine",
                quantization = "int8",
                size = "~135 MB",
                languages = listOf("ja"),
                languageMode = "fixed",
                modes = listOf("streaming", "batch"),
                isRecommended = false,
                description = "Lightweight Japanese on-device speech recognition model",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-moonshine-tiny-ja-quantized-2026-02-27",
                name = "Moonshine Tiny JA",
                modelType = "moonshine",
                quantization = "int8",
                size = "~69 MB",
                languages = listOf("ja"),
                languageMode = "fixed",
                modes = listOf("streaming", "batch"),
                isRecommended = false,
                description = "Ultra-lightweight Japanese on-device speech recognition model",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-moonshine-tiny-ko-quantized-2026-02-27",
                name = "Moonshine Tiny KO",
                modelType = "moonshine",
                quantization = "int8",
                size = "~69 MB",
                languages = listOf("ko"),
                languageMode = "fixed",
                modes = listOf("streaming", "batch"),
                isRecommended = false,
                description = "Ultra-lightweight Korean on-device speech recognition model",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-moonshine-base-es-quantized-2026-02-27",
                name = "Moonshine Base ES",
                modelType = "moonshine",
                quantization = "int8",
                size = "~62 MB",
                languages = listOf("es"),
                languageMode = "fixed",
                modes = listOf("streaming", "batch"),
                isRecommended = false,
                description = "Lightweight Spanish on-device speech recognition model",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-moonshine-base-ar-quantized-2026-02-27",
                name = "Moonshine Base AR",
                modelType = "moonshine",
                quantization = "int8",
                size = "~135 MB",
                languages = listOf("ar"),
                languageMode = "fixed",
                modes = listOf("streaming", "batch"),
                isRecommended = false,
                description = "Lightweight Arabic on-device speech recognition model",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-moonshine-base-vi-quantized-2026-02-27",
                name = "Moonshine Base VI",
                modelType = "moonshine",
                quantization = "int8",
                size = "~135 MB",
                languages = listOf("vi"),
                languageMode = "fixed",
                modes = listOf("streaming", "batch"),
                isRecommended = false,
                description = "Lightweight Vietnamese on-device speech recognition model",
            ),
            AndroidModelSource(
                id = "sherpa-onnx-moonshine-base-uk-quantized-2026-02-27",
                name = "Moonshine Base UK",
                modelType = "moonshine",
                quantization = "int8",
                size = "~135 MB",
                languages = listOf("uk"),
                languageMode = "fixed",
                modes = listOf("streaming", "batch"),
                isRecommended = false,
                description = "Lightweight Ukrainian on-device speech recognition model",
            ),
        )
    }
}
