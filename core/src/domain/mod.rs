//! Shared product-identity enums used across LLM, automation, and config surfaces.
//!
//! This module is **not** the root of all domain logic. History, Project, Transcription,
//! Recovery, and other domains live in their own `core` modules. Prefer those modules
//! for domain behavior; use `domain` only for the shared identity/preset enums here.

use serde::{Deserialize, Deserializer, Serialize, de};
#[cfg(feature = "specta")]
use specta::Type;

/// A macro to implement backward-compatible deserialization for an enum
/// that is internally represented as `Builtin(BuiltinEnum)` and `Custom(String)`.
/// This macro handles parsing both flat strings (e.g., `"general"`) and the nested struct `{"Builtin": "general"}`.
macro_rules! impl_fallback_deserialize {
    ($enum_name:ident, $builtin_enum:ident) => {
        impl<'de> Deserialize<'de> for $enum_name {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                // We use an untagged temporary enum to try parsing either format.
                #[derive(Deserialize)]
                #[serde(untagged)]
                enum Temp {
                    // Try parsing the flat string first
                    String(String),
                    // If not a flat string, try parsing the nested object representation
                    Tagged {
                        #[serde(rename = "Builtin")]
                        builtin: Option<$builtin_enum>,
                        #[serde(rename = "Custom")]
                        custom: Option<String>,
                    },
                }

                let temp = Temp::deserialize(deserializer)?;
                match temp {
                    Temp::String(s) => {
                        // Attempt to parse the string as the Builtin enum using Serde's string parsing.
                        // We use a small trick: deserialize the string into the Builtin enum.
                        let json_str = format!("\"{}\"", s);
                        match serde_json::from_str::<$builtin_enum>(&json_str) {
                            Ok(builtin) => Ok($enum_name::Builtin(builtin)),
                            Err(_) => Ok($enum_name::Custom(s)),
                        }
                    }
                    Temp::Tagged { builtin, custom } => {
                        if let Some(b) = builtin {
                            Ok($enum_name::Builtin(b))
                        } else if let Some(c) = custom {
                            Ok($enum_name::Custom(c))
                        } else {
                            Err(de::Error::custom("Invalid object structure"))
                        }
                    }
                }
            }
        }
    };
}

// -----------------------------------------------------------------------------
// Polish Preset
// -----------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "snake_case")]
pub enum BuiltinPolishPresetId {
    Clean,
    Verbatim,
    Formal,
    General,
    CustomerService,
    Meeting,
    Interview,
    Lecture,
    Podcast,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(Type))]
pub enum PolishPresetId {
    Builtin(BuiltinPolishPresetId),
    Custom(String),
}

impl_fallback_deserialize!(PolishPresetId, BuiltinPolishPresetId);

// -----------------------------------------------------------------------------
// Summary Template
// -----------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "snake_case")]
pub enum BuiltinSummaryTemplateId {
    General,
    Meeting,
    Lecture,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(Type))]
pub enum SummaryTemplateId {
    Builtin(BuiltinSummaryTemplateId),
    Custom(String),
}

impl_fallback_deserialize!(SummaryTemplateId, BuiltinSummaryTemplateId);

// -----------------------------------------------------------------------------
// LLM Provider
// -----------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(Type))]
#[serde(rename_all = "snake_case")]
pub enum BuiltinLlmProvider {
    GoogleTranslate,
    GoogleTranslateFree,
    Deepl,
    MicrosoftTranslator,
    LibreTranslate,
    Deeplx,
    BaiduTranslate,
    YoudaoTranslate,
    OpenAi,
    OpenAiResponses,
    AzureOpenai,
    Anthropic,
    Gemini,
    Ollama,
    DeepSeek,
    MoonshotAi,
    MoonshotCn,
    Xiaomi,
    Kimi,
    SiliconFlow,
    Qwen,
    QwenPortal,
    MinimaxGlobal,
    MinimaxCn,
    Openrouter,
    LmStudio,
    Groq,
    XAi,
    MistralAi,
    Perplexity,
    Volcengine,
    Chatglm,
    #[serde(rename = "copilot", alias = "github_copilot")]
    Copilot,
    Cohere,
    Together,
    Venice,
    Hyperbolic,
    Llamafile,
    Baidu,
    Tencent,
    Stepfun,
    Lingyiwanwu,
    Cerebras,
    #[serde(alias = "bedrock")]
    AmazonBedrock,
    #[serde(alias = "cloudflare")]
    CloudflareWorkersAi,
    #[serde(rename = "huggingface", alias = "hugging_face")]
    HuggingFace,
    #[serde(rename = "nvidia_nim", alias = "nvidia")]
    NvidiaNim,
    #[serde(alias = "fireworks_ai")]
    Fireworks,
    #[serde(rename = "deepinfra", alias = "deep_infra")]
    DeepInfra,
    #[serde(alias = "novita_ai")]
    Novita,
    Anyscale,
    Baseten,
    Databricks,
    #[serde(rename = "friendliai", alias = "friendli_ai", alias = "friendli")]
    FriendliAi,
    Vllm,
    Laya,
    #[serde(
        rename = "custom-openai-compatible",
        alias = "openai_compatible",
        alias = "open_ai_compatible"
    )]
    CustomOpenAiCompatible,
    #[serde(rename = "local", alias = "llama_cpp", alias = "local_model")]
    Local,
}

impl BuiltinLlmProvider {
    pub fn default_api_host(&self) -> &str {
        match self {
            Self::GoogleTranslateFree => "https://translate.googleapis.com/translate_a/single",
            Self::GoogleTranslate => "https://translation.googleapis.com/language/translate/v2",
            Self::Deepl => "https://api-free.deepl.com",
            Self::MicrosoftTranslator => "https://api.cognitive.microsofttranslator.com",
            Self::LibreTranslate | Self::Deeplx => "",
            Self::BaiduTranslate => "https://fanyi-api.baidu.com/api/trans/vip/translate",
            Self::YoudaoTranslate => "https://openapi.youdao.com/api",
            Self::OpenAi | Self::OpenAiResponses => "https://api.openai.com",
            Self::AzureOpenai => "",
            Self::Anthropic => "https://api.anthropic.com",
            Self::Gemini => "https://generativelanguage.googleapis.com",
            Self::Ollama => "http://127.0.0.1:11434",
            Self::DeepSeek => "https://api.deepseek.com",
            Self::MoonshotAi => "https://api.moonshot.ai/v1",
            Self::MoonshotCn | Self::Kimi => "https://api.moonshot.cn/v1",
            Self::Xiaomi => "https://api.xiaomimimo.com/v1",
            Self::SiliconFlow => "https://api.siliconflow.cn/v1",
            Self::Qwen => "https://dashscope.aliyuncs.com/compatible-mode/v1",
            Self::QwenPortal => "https://portal.qwen.ai/v1",
            Self::MinimaxGlobal => "https://api.minimaxi.chat/v1",
            Self::MinimaxCn => "https://api.minimax.chat/v1",
            Self::Openrouter => "https://openrouter.ai/api/v1",
            Self::LmStudio => "http://localhost:1234/v1",
            Self::Groq => "https://api.groq.com/openai/v1",
            Self::XAi => "https://api.x.ai",
            Self::MistralAi => "https://api.mistral.ai",
            Self::Perplexity => "https://api.perplexity.ai",
            Self::Volcengine => "https://ark.cn-beijing.volces.com/api/v3",
            Self::Chatglm => "https://open.bigmodel.cn/api/paas/v4/",
            Self::Copilot => "https://api.githubcopilot.com",
            Self::Cohere => "https://api.cohere.ai",
            Self::Together => "https://api.together.xyz",
            Self::Venice => "https://api.venice.ai/api/v1",
            Self::Hyperbolic => "https://api.hyperbolic.xyz",
            Self::Llamafile => "http://127.0.0.1:8080",
            Self::Baidu => "https://qianfan.baidubce.com/v2",
            Self::Tencent => "https://api.hunyuan.cloud.tencent.com/v1",
            Self::Stepfun => "https://api.stepfun.com/v1",
            Self::Lingyiwanwu => "https://api.lingyiwanwu.com/v1",
            Self::Cerebras => "https://api.cerebras.ai/v1",
            Self::AmazonBedrock => "",
            Self::CloudflareWorkersAi => {
                "https://api.cloudflare.com/client/v4/accounts/{account_id}/ai/v1"
            }
            Self::HuggingFace => "https://api-inference.huggingface.co/v1",
            Self::NvidiaNim => "https://integrate.api.nvidia.com/v1",
            Self::Fireworks => "https://api.fireworks.ai/inference/v1",
            Self::DeepInfra => "https://api.deepinfra.com/v1/openai",
            Self::Novita => "https://api.novita.ai/v3/openai",
            Self::Anyscale => "https://api.endpoints.anyscale.com/v1",
            Self::Baseten => "https://bridge.baseten.co/v1",
            Self::Databricks => "https://{workspace}.cloud.databricks.com/serving-endpoints",
            Self::FriendliAi => "https://inference.friendli.ai/v1",
            Self::Vllm => "http://localhost:8000/v1",
            Self::Laya => "http://localhost:8000/v1",
            Self::CustomOpenAiCompatible | Self::Local => "",
        }
    }

    pub fn requires_api_key(&self) -> bool {
        !matches!(
            self,
            Self::GoogleTranslateFree
                | Self::LibreTranslate
                | Self::Deeplx
                | Self::Ollama
                | Self::LmStudio
                | Self::Llamafile
                | Self::Local
                | Self::Vllm
                | Self::Laya
        )
    }

    pub fn requires_app_id(&self) -> bool {
        matches!(self, Self::BaiduTranslate | Self::YoudaoTranslate)
    }

    pub fn is_translation_only(&self) -> bool {
        matches!(
            self,
            Self::GoogleTranslate
                | Self::GoogleTranslateFree
                | Self::Deepl
                | Self::MicrosoftTranslator
                | Self::LibreTranslate
                | Self::Deeplx
                | Self::BaiduTranslate
                | Self::YoudaoTranslate
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(Type))]
pub enum LlmProvider {
    Builtin(BuiltinLlmProvider),
    Custom(String),
}

impl LlmProvider {
    pub fn as_str(&self) -> String {
        match self {
            Self::Builtin(b) => serde_json::to_string(b)
                .unwrap_or_default()
                .trim_matches('"')
                .to_string(),
            Self::Custom(c) => c.clone(),
        }
    }
}

impl_fallback_deserialize!(LlmProvider, BuiltinLlmProvider);

// Add a helper trait to map common enum patterns
pub trait IntoLlmProvider {
    fn into_provider(self) -> LlmProvider;
}

impl IntoLlmProvider for &str {
    fn into_provider(self) -> LlmProvider {
        let json_str = format!("\"{}\"", self);
        match serde_json::from_str::<BuiltinLlmProvider>(&json_str) {
            Ok(builtin) => LlmProvider::Builtin(builtin),
            Err(_) => LlmProvider::Custom(self.to_string()),
        }
    }
}

impl IntoLlmProvider for String {
    fn into_provider(self) -> LlmProvider {
        self.as_str().into_provider()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_provider_keeps_transport_string() {
        assert_eq!(
            LlmProvider::Builtin(BuiltinLlmProvider::OpenAi).as_str(),
            "open_ai"
        );
    }

    #[test]
    fn provider_deserializes_custom_flat_string() {
        let provider: LlmProvider = serde_json::from_str("\"private-gateway\"").unwrap();

        assert_eq!(provider, LlmProvider::Custom("private-gateway".to_string()));
    }
}
