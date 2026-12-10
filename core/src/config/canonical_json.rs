use serde_json::Value;
use std::collections::BTreeMap;

/// Recursively sorts all JSON object keys in lexicographical (alphabetical) order.
///
/// Even when `serde_json` has the `preserve_order` feature enabled (which backs
/// `serde_json::Map` with `IndexMap` instead of `BTreeMap`), inserting keys in
/// sorted order guarantees that serialization will output keys in deterministic
/// canonical order.
pub fn canonicalize_json_value(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut btree = BTreeMap::new();
            for (k, v) in map {
                btree.insert(k.clone(), canonicalize_json_value(v));
            }
            let mut sorted_map = serde_json::Map::new();
            for (k, v) in btree {
                sorted_map.insert(k, v);
            }
            Value::Object(sorted_map)
        }
        Value::Array(arr) => Value::Array(arr.iter().map(canonicalize_json_value).collect()),
        _ => value.clone(),
    }
}

/// Serializes a `serde_json::Value` to a canonical JSON string with sorted object keys.
pub fn to_canonical_json_string(value: &Value) -> Result<String, serde_json::Error> {
    let canonical = canonicalize_json_value(value);
    serde_json::to_string(&canonical)
}

/// Recursively sanitizes credentials and sensitive API keys in an application configuration JSON value.
/// Replaces sensitive string values with an empty string (`""`).
/// Preserves `networkProxy` objects so live proxy credentials remain intact for non-backup callers.
pub fn strip_config_credentials(config: &mut Value) {
    match config {
        Value::Object(map) => {
            for (key, value) in map.iter_mut() {
                if key == "networkProxy" || key == "network_proxy" {
                    continue;
                }
                match value {
                    Value::String(s) if super::credentials::is_credential_field_key(key) => {
                        if !s.is_empty() {
                            *s = String::new();
                        }
                    }
                    Value::Object(_) | Value::Array(_) => {
                        strip_config_credentials(value);
                    }
                    _ => {}
                }
            }
        }
        Value::Array(arr) => {
            for item in arr.iter_mut() {
                strip_config_credentials(item);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn canonicalizes_keys_in_alphabetical_order() {
        let input = json!({
            "z": 1,
            "m": {
                "b": 2,
                "a": 1
            },
            "a": [
                {"d": 4, "c": 3}
            ]
        });
        let canonical_str = to_canonical_json_string(&input).unwrap();
        assert_eq!(
            canonical_str,
            r#"{"a":[{"c":3,"d":4}],"m":{"a":1,"b":2},"z":1}"#
        );
    }

    #[test]
    fn strips_sensitive_credentials_from_config() {
        let mut config = json!({
            "language": "en",
            "httpServerApiKey": "my-secret-token",
            "embyApiKey": "emby-secret-key-camel",
            "emby_api_key": "emby-secret-key-snake",
            "llmSettings": {
                "providers": {
                    "openai": {
                        "apiKey": "sk-123456",
                        "model": "gpt-4o"
                    }
                },
                "models": {
                    "custom": {
                        "apiKey": "sk-custom"
                    }
                }
            },
            "asr": {
                "providers": {
                    "online": {
                        "doubao": {
                            "api_key": "doubao-secret",
                            "app_id": "app-123"
                        }
                    }
                }
            }
        });

        strip_config_credentials(&mut config);

        assert_eq!(config["language"], "en");
        assert_eq!(config["httpServerApiKey"], "");
        assert_eq!(config["embyApiKey"], "");
        assert_eq!(config["emby_api_key"], "");
        assert_eq!(config["llmSettings"]["providers"]["openai"]["apiKey"], "");
        assert_eq!(
            config["llmSettings"]["providers"]["openai"]["model"],
            "gpt-4o"
        );
        assert_eq!(config["llmSettings"]["models"]["custom"]["apiKey"], "");
        assert_eq!(
            config["asr"]["providers"]["online"]["doubao"]["api_key"],
            ""
        );
        assert_eq!(
            config["asr"]["providers"]["online"]["doubao"]["app_id"],
            "app-123"
        );
    }

    #[test]
    fn strips_media_server_api_keys() {
        let mut config = json!({
            "mediaServers": [
                {
                    "id": "srv-1",
                    "name": "Jellyfin Server",
                    "serverType": "jellyfin",
                    "serverUrl": "https://jellyfin.example.com",
                    "apiKey": "jf-secret-token",
                    "createdAt": 1000,
                    "updatedAt": 2000
                },
                {
                    "id": "srv-2",
                    "name": "Emby Server",
                    "serverType": "emby",
                    "serverUrl": "https://emby.example.com",
                    "apiKey": "emby-secret-token",
                    "createdAt": 1000,
                    "updatedAt": 2000
                }
            ]
        });
        strip_config_credentials(&mut config);
        assert_eq!(config["mediaServers"][0]["apiKey"], "");
        assert_eq!(config["mediaServers"][1]["apiKey"], "");
        assert_eq!(config["mediaServers"][0]["name"], "Jellyfin Server");
        assert_eq!(config["mediaServers"][1]["name"], "Emby Server");
    }

    #[test]
    fn strips_multifield_secrets_while_preserving_proxy_and_non_secret_token_fields() {
        let mut config = json!({
            "networkProxy": {
                "mode": "custom",
                "username": "alice",
                "password": "proxy-password"
            },
            "asr": {
                "providers": {
                    "online": {
                        "volcengine-doubao": {
                            "appKey": "volc-app-key",
                            "accessKey": "volc-access-key",
                            "model": "seed-asr"
                        }
                    }
                }
            },
            "llmSettings": {
                "models": {
                    "m1": {
                        "privateKey": "priv",
                        "authToken": "tok",
                        "metadata": {
                            "tokenLimitKey": "max_completion_tokens",
                            "maxOutputTokens": 4096
                        }
                    }
                }
            }
        });
        strip_config_credentials(&mut config);
        assert_eq!(config["networkProxy"]["password"], "proxy-password");
        assert_eq!(
            config["asr"]["providers"]["online"]["volcengine-doubao"]["appKey"],
            ""
        );
        assert_eq!(
            config["asr"]["providers"]["online"]["volcengine-doubao"]["accessKey"],
            ""
        );
        assert_eq!(
            config["asr"]["providers"]["online"]["volcengine-doubao"]["model"],
            "seed-asr"
        );
        assert_eq!(config["llmSettings"]["models"]["m1"]["privateKey"], "");
        assert_eq!(config["llmSettings"]["models"]["m1"]["authToken"], "");
        assert_eq!(
            config["llmSettings"]["models"]["m1"]["metadata"]["tokenLimitKey"],
            "max_completion_tokens"
        );
    }

    #[test]
    fn strips_secrets_inside_entries_with_credential_like_ids() {
        let mut config = json!({
            "httpServerApiKey": "top-level-secret",
            "llmSettings": {
                "providers": {
                    "token-provider": {
                        "apiHost": "https://api.example.com",
                        "apiKey": "sk-provider-secret"
                    }
                },
                "customProviders": {
                    "my-secret-llm": {
                        "name": "Custom",
                        "apiKey": "sk-custom-secret"
                    }
                },
                "models": {
                    "openai-tiktoken": {
                        "provider": "openai",
                        "model": "gpt-4o",
                        "apiKey": "sk-model-secret"
                    }
                }
            },
            "asr": {
                "providers": {
                    "online": {
                        "token-asr": {
                            "model": "fast-asr",
                            "apiKey": "asr-secret"
                        }
                    }
                }
            }
        });

        strip_config_credentials(&mut config);

        assert_eq!(config["httpServerApiKey"], "");
        assert_eq!(
            config["llmSettings"]["providers"]["token-provider"]["apiKey"],
            ""
        );
        assert_eq!(
            config["llmSettings"]["providers"]["token-provider"]["apiHost"],
            "https://api.example.com"
        );
        assert_eq!(
            config["llmSettings"]["customProviders"]["my-secret-llm"]["apiKey"],
            ""
        );
        assert_eq!(
            config["llmSettings"]["models"]["openai-tiktoken"]["apiKey"],
            ""
        );
        assert_eq!(
            config["asr"]["providers"]["online"]["token-asr"]["apiKey"],
            ""
        );
        assert_eq!(
            config["asr"]["providers"]["online"]["token-asr"]["model"],
            "fast-asr"
        );
    }
}
