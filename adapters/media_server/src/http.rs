use std::sync::{Arc, RwLock};
use std::time::Duration;

use super::types::MediaServerError;

#[derive(Clone, Debug)]
pub(crate) struct ProxyAwareHttpClient {
    allow_invalid_certs: bool,
    user_agent: &'static str,
    connect_timeout: Duration,
    timeout: Duration,
    cached: Arc<RwLock<(u64, reqwest::Client)>>,
}

impl ProxyAwareHttpClient {
    pub(crate) fn build(
        allow_invalid_certs: bool,
        user_agent: &'static str,
        connect_timeout: Duration,
        timeout: Duration,
    ) -> Result<Self, MediaServerError> {
        let generation = sona_core::network::network_proxy_generation();
        let initial =
            Self::build_client(allow_invalid_certs, user_agent, connect_timeout, timeout)?;
        Ok(Self {
            allow_invalid_certs,
            user_agent,
            connect_timeout,
            timeout,
            cached: Arc::new(RwLock::new((generation, initial))),
        })
    }

    fn build_client(
        allow_invalid_certs: bool,
        user_agent: &'static str,
        connect_timeout: Duration,
        timeout: Duration,
    ) -> Result<reqwest::Client, MediaServerError> {
        let redirect_policy = reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 5 {
                return attempt.error("too many redirects");
            }
            let Some(origin) = attempt.previous().first() else {
                return attempt.follow();
            };
            let prev = attempt.previous().last().unwrap_or(origin);
            let next = attempt.url();
            let same_host = origin
                .host_str()
                .zip(next.host_str())
                .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
            if !same_host {
                // Stop cross-origin redirects so custom auth headers (X-Emby-Token,
                // X-MediaBrowser-Token, X-Emby-Authorization) are never sent to third-party hosts.
                return attempt.stop();
            }
            let is_downgrade = (origin.scheme().eq_ignore_ascii_case("https")
                || prev.scheme().eq_ignore_ascii_case("https"))
                && next.scheme().eq_ignore_ascii_case("http");
            if is_downgrade {
                return attempt.stop();
            }
            let same_origin_or_upgrade = (origin.scheme().eq_ignore_ascii_case(next.scheme())
                && origin.port_or_known_default() == next.port_or_known_default())
                || (origin.scheme().eq_ignore_ascii_case("http")
                    && next.scheme().eq_ignore_ascii_case("https")
                    && origin.port().is_none()
                    && next.port().is_none());
            if same_origin_or_upgrade {
                attempt.follow()
            } else {
                attempt.stop()
            }
        });
        let builder = reqwest::Client::builder()
            .redirect(redirect_policy)
            .connect_timeout(connect_timeout)
            .timeout(timeout)
            .user_agent(user_agent)
            .danger_accept_invalid_certs(allow_invalid_certs);
        let proxy_cfg = sona_core::network::global_network_proxy_config();
        let builder = sona_core::apply_network_proxy_to_reqwest_builder!(builder, &proxy_cfg)
            .map_err(|err| {
                MediaServerError::Network(sona_core::network::sanitize_proxy_error_text(
                    &err, &proxy_cfg,
                ))
            })?;
        builder.build().map_err(|err| {
            MediaServerError::Network(sona_core::network::sanitize_proxy_error_text(
                &err.to_string(),
                &proxy_cfg,
            ))
        })
    }

    pub(crate) fn get(&self) -> Result<reqwest::Client, MediaServerError> {
        let generation = sona_core::network::network_proxy_generation();
        if let Ok(guard) = self.cached.read()
            && guard.0 == generation
        {
            return Ok(guard.1.clone());
        }
        let rebuilt = Self::build_client(
            self.allow_invalid_certs,
            self.user_agent,
            self.connect_timeout,
            self.timeout,
        )?;
        if let Ok(mut guard) = self.cached.write() {
            *guard = (generation, rebuilt.clone());
        }
        Ok(rebuilt)
    }
}
