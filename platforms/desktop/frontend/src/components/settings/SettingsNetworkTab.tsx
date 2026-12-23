import { Download, Globe, Network, RefreshCw, ShieldAlert } from 'lucide-react';
import type React from 'react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  getNetworkStatus,
  type NetworkStatusSnapshot,
  type ProxyTestResult,
  testNetworkProxy,
} from '../../services/tauri/network';
import { useNetworkConfig, useSetConfig } from '../../stores/configStore';
import type {
  GitHubMirrorStrategy,
  HuggingFaceMirrorStrategy,
  MeteredDownloadPolicy,
  NetworkProxyConfig,
  NetworkProxyMode,
} from '../../types/config';
import {
  normalizeCustomGitHubMirrorPrefix,
  normalizeCustomHuggingFaceMirrorOrigin,
} from '../../utils/mirrorCandidates';
import { Dropdown, type DropdownOption } from '../Dropdown';
import { Button } from '../ui/Button';
import {
  SettingsItem,
  SettingsPageHeader,
  SettingsSection,
  SettingsTabContainer,
} from './SettingsLayout';

const DEFAULT_PROXY_CONFIG: NetworkProxyConfig = {
  mode: 'system',
  url: '',
  username: '',
  password: '',
};

function toPersistedProxy(draft: NetworkProxyConfig): NetworkProxyConfig {
  return {
    mode: draft.mode,
    url: draft.url.trim(),
    username: draft.username?.trim() || undefined,
    password: draft.password || undefined,
  };
}

function hasWhitespaceOrControlChars(value: string): boolean {
  if (/\s/.test(value)) return true;
  for (let i = 0; i < value.length; i += 1) {
    const code = value.charCodeAt(i);
    if (code < 0x20 || code === 0x7f) {
      return true;
    }
  }
  return false;
}

export function isValidCustomProxyUrl(raw: string): boolean {
  const trimmed = raw.trim();
  if (!trimmed || hasWhitespaceOrControlChars(trimmed)) return false;
  const normalized = trimmed.includes('://') ? trimmed : `http://${trimmed}`;
  try {
    const parsed = new URL(normalized);
    const scheme = parsed.protocol.replace(':', '').toLowerCase();
    if (!['http', 'https', 'socks5', 'socks5h', 'socks4', 'socks4a'].includes(scheme)) {
      return false;
    }
    const authority = normalized.slice(normalized.indexOf('://') + 3).split(/[/?#]/)[0] ?? '';
    if (!authority) {
      return false;
    }
    const hostPort = authority.includes('@')
      ? authority.slice(authority.lastIndexOf('@') + 1)
      : authority;
    const portMatch = hostPort.startsWith('[')
      ? /^\[([^\]]+)\]:(\d+)$/.exec(hostPort)
      : /^([^:]+):(\d+)$/.exec(hostPort);
    if (!portMatch) return false;
    const port = Number(portMatch[2]);
    if (!Number.isInteger(port) || port < 1 || port > 65535) return false;
    const hostCheck = new URL(`http://${hostPort}`);
    return Boolean(hostCheck.hostname);
  } catch {
    return false;
  }
}

export interface SettingsNetworkTabProps {
  isActive?: boolean;
}

export function SettingsNetworkTab({
  isActive = true,
}: SettingsNetworkTabProps = {}): React.JSX.Element {
  const { t } = useTranslation();
  const networkConfig = useNetworkConfig();
  const updateConfig = useSetConfig();

  const persistedProxy: NetworkProxyConfig = useMemo(
    () => ({
      ...DEFAULT_PROXY_CONFIG,
      ...networkConfig.networkProxy,
    }),
    [networkConfig.networkProxy]
  );

  const persistedGithubMirror = networkConfig.githubMirror ?? 'auto';
  const persistedGithubCustomMirrorUrl = networkConfig.githubCustomMirrorUrl ?? '';
  const persistedHuggingfaceMirror = networkConfig.huggingfaceMirror ?? 'auto';
  const persistedHuggingfaceCustomMirrorUrl = networkConfig.huggingfaceCustomMirrorUrl ?? '';
  const meteredPolicy = networkConfig.meteredDownloadPolicy ?? 'ask';

  const [proxyDraft, setProxyDraft] = useState<NetworkProxyConfig>(persistedProxy);
  const [githubMirrorDraft, setGithubMirrorDraft] =
    useState<GitHubMirrorStrategy>(persistedGithubMirror);
  const [githubCustomUrlDraft, setGithubCustomUrlDraft] = useState<string>(
    persistedGithubCustomMirrorUrl
  );
  const [hfMirrorDraft, setHfMirrorDraft] = useState<HuggingFaceMirrorStrategy>(
    persistedHuggingfaceMirror
  );
  const [hfCustomUrlDraft, setHfCustomUrlDraft] = useState<string>(
    persistedHuggingfaceCustomMirrorUrl
  );

  useEffect(() => {
    const nextPersisted = toPersistedProxy(persistedProxy);
    setProxyDraft((prev) => {
      const prevPersisted = toPersistedProxy(prev);
      if (
        prevPersisted.mode === nextPersisted.mode &&
        prevPersisted.url === nextPersisted.url &&
        prevPersisted.username === nextPersisted.username &&
        prevPersisted.password === nextPersisted.password
      ) {
        return prev;
      }
      return persistedProxy;
    });
  }, [persistedProxy]);

  useEffect(() => {
    setGithubMirrorDraft(persistedGithubMirror);
    setGithubCustomUrlDraft((prev) =>
      prev.trim() === persistedGithubCustomMirrorUrl ? prev : persistedGithubCustomMirrorUrl
    );
  }, [persistedGithubMirror, persistedGithubCustomMirrorUrl]);

  useEffect(() => {
    setHfMirrorDraft(persistedHuggingfaceMirror);
    setHfCustomUrlDraft((prev) =>
      prev.trim() === persistedHuggingfaceCustomMirrorUrl
        ? prev
        : persistedHuggingfaceCustomMirrorUrl
    );
  }, [persistedHuggingfaceMirror, persistedHuggingfaceCustomMirrorUrl]);

  const proxy = proxyDraft;
  const githubMirror = githubMirrorDraft;
  const githubCustomMirrorUrl = githubCustomUrlDraft;
  const huggingfaceMirror = hfMirrorDraft;
  const huggingfaceCustomMirrorUrl = hfCustomUrlDraft;

  const [networkStatus, setNetworkStatus] = useState<NetworkStatusSnapshot | null>(null);
  const [statusLoading, setStatusLoading] = useState(false);
  const [proxyTesting, setProxyTesting] = useState(false);
  const [proxyTestResult, setProxyTestResult] = useState<ProxyTestResult | null>(null);
  const proxyTestRequestIdRef = useRef(0);

  const refreshNetworkStatus = useCallback(async () => {
    setStatusLoading(true);
    try {
      const snapshot = await getNetworkStatus();
      setNetworkStatus(snapshot);
    } catch {
      setNetworkStatus({ isMetered: false, source: 'unknown' });
    } finally {
      setStatusLoading(false);
    }
  }, []);

  const wasActiveRef = useRef(false);

  useEffect(() => {
    if (isActive && !wasActiveRef.current) {
      void refreshNetworkStatus();
    }
    if (!isActive && wasActiveRef.current) {
      // Discard unpersisted invalid drafts when leaving/closing Settings.
      setProxyDraft(persistedProxy);
      setGithubMirrorDraft(persistedGithubMirror);
      setGithubCustomUrlDraft(persistedGithubCustomMirrorUrl);
      setHfMirrorDraft(persistedHuggingfaceMirror);
      setHfCustomUrlDraft(persistedHuggingfaceCustomMirrorUrl);
    }
    wasActiveRef.current = isActive;
  }, [
    isActive,
    refreshNetworkStatus,
    persistedProxy,
    persistedGithubMirror,
    persistedGithubCustomMirrorUrl,
    persistedHuggingfaceMirror,
    persistedHuggingfaceCustomMirrorUrl,
  ]);

  const updateProxy = useCallback(
    (patch: Partial<NetworkProxyConfig>) => {
      proxyTestRequestIdRef.current += 1;
      setProxyTesting(false);
      setProxyTestResult(null);
      const nextDraft: NetworkProxyConfig = {
        ...proxyDraft,
        ...patch,
      };
      setProxyDraft(nextDraft);
      if (nextDraft.mode !== 'custom' || isValidCustomProxyUrl(nextDraft.url)) {
        updateConfig({ networkProxy: toPersistedProxy(nextDraft) });
      }
    },
    [proxyDraft, updateConfig]
  );

  const updateGithubMirrorDraft = useCallback(
    (nextStrategy: GitHubMirrorStrategy, nextCustomUrl: string) => {
      setGithubMirrorDraft(nextStrategy);
      setGithubCustomUrlDraft(nextCustomUrl);
      if (nextStrategy !== 'custom') {
        updateConfig({ githubMirror: nextStrategy });
      } else if (normalizeCustomGitHubMirrorPrefix(nextCustomUrl)) {
        updateConfig({
          githubMirror: 'custom',
          githubCustomMirrorUrl: nextCustomUrl.trim(),
        });
      }
    },
    [updateConfig]
  );

  const updateHfMirrorDraft = useCallback(
    (nextStrategy: HuggingFaceMirrorStrategy, nextCustomUrl: string) => {
      setHfMirrorDraft(nextStrategy);
      setHfCustomUrlDraft(nextCustomUrl);
      if (nextStrategy !== 'custom') {
        updateConfig({ huggingfaceMirror: nextStrategy });
      } else if (normalizeCustomHuggingFaceMirrorOrigin(nextCustomUrl)) {
        updateConfig({
          huggingfaceMirror: 'custom',
          huggingfaceCustomMirrorUrl: nextCustomUrl.trim(),
        });
      }
    },
    [updateConfig]
  );

  const handleTestProxy = useCallback(async () => {
    const requestId = ++proxyTestRequestIdRef.current;
    setProxyTesting(true);
    setProxyTestResult(null);
    try {
      const payload: NetworkProxyConfig =
        proxy.mode === 'custom' ? toPersistedProxy(proxy) : { mode: proxy.mode, url: '' };
      const result = await testNetworkProxy(payload);
      if (proxyTestRequestIdRef.current === requestId) {
        setProxyTestResult(result);
      }
    } catch (error) {
      if (proxyTestRequestIdRef.current === requestId) {
        setProxyTestResult({
          ok: false,
          latencyMs: 0,
          testedUrl: 'https://github.com',
          error: String(error),
        });
      }
    } finally {
      if (proxyTestRequestIdRef.current === requestId) {
        setProxyTesting(false);
      }
    }
  }, [proxy]);

  const proxyModeOptions: DropdownOption[] = useMemo(() => {
    const options: DropdownOption[] = [
      {
        value: 'system',
        label: t('settings.network.proxy_mode_system', { defaultValue: 'Follow System Proxy' }),
      },
      {
        value: 'direct',
        label: t('settings.network.proxy_mode_direct', { defaultValue: 'Direct (No Proxy)' }),
      },
      {
        value: 'custom',
        label: t('settings.network.proxy_mode_custom', { defaultValue: 'Custom Proxy' }),
      },
    ];
    if (proxy.mode === 'env') {
      options.unshift({
        value: 'env',
        label: t('settings.network.proxy_mode_env', {
          defaultValue: 'Environment Variables (External Config)',
        }),
      });
    }
    return options;
  }, [proxy.mode, t]);

  const githubMirrorOptions: DropdownOption[] = useMemo(
    () => [
      {
        value: 'auto',
        label: t('settings.model_download_mirror_auto', { defaultValue: 'Auto' }),
      },
      {
        value: 'direct',
        label: t('settings.model_download_mirror_direct', { defaultValue: 'Direct (Official)' }),
      },
      {
        value: 'ghproxy',
        label: t('settings.model_download_mirror_ghproxy', {
          defaultValue: 'Mirror 1 (gh-proxy.org)',
        }),
      },
      {
        value: 'ghnet',
        label: t('settings.model_download_mirror_ghnet', {
          defaultValue: 'Mirror 2 (ghproxy.net)',
        }),
      },
      {
        value: 'custom',
        label: t('settings.network.mirror_custom', { defaultValue: 'Custom Mirror URL' }),
      },
    ],
    [t]
  );

  const huggingfaceMirrorOptions: DropdownOption[] = useMemo(
    () => [
      {
        value: 'auto',
        label: t('settings.model_download_mirror_auto', { defaultValue: 'Auto' }),
      },
      {
        value: 'direct',
        label: t('settings.model_download_mirror_direct', { defaultValue: 'Direct (Official)' }),
      },
      {
        value: 'hf-mirror',
        label: t('settings.model_download_mirror_hfmirror', {
          defaultValue: 'Mirror (hf-mirror.com)',
        }),
      },
      {
        value: 'custom',
        label: t('settings.network.mirror_custom', { defaultValue: 'Custom Mirror URL' }),
      },
    ],
    [t]
  );

  const meteredPolicyOptions: DropdownOption[] = useMemo(
    () => [
      {
        value: 'ask',
        label: t('settings.network.metered_policy_ask', { defaultValue: 'Ask before downloading' }),
      },
      {
        value: 'allow',
        label: t('settings.network.metered_policy_allow', { defaultValue: 'Always allow' }),
      },
      {
        value: 'block',
        label: t('settings.network.metered_policy_block', {
          defaultValue: 'Unmetered / Wi-Fi only',
        }),
      },
    ],
    [t]
  );

  const customProxyUrlMissing = proxy.mode === 'custom' && proxy.url.trim().length === 0;
  const customProxyUrlInvalid =
    proxy.mode === 'custom' && proxy.url.trim().length > 0 && !isValidCustomProxyUrl(proxy.url);
  const customGithubMissing =
    githubMirror === 'custom' && githubCustomMirrorUrl.trim().length === 0;
  const customGithubInvalid =
    githubMirror === 'custom' &&
    githubCustomMirrorUrl.trim().length > 0 &&
    !normalizeCustomGitHubMirrorPrefix(githubCustomMirrorUrl);
  const customHfMissing =
    huggingfaceMirror === 'custom' && huggingfaceCustomMirrorUrl.trim().length === 0;
  const customHfInvalid =
    huggingfaceMirror === 'custom' &&
    huggingfaceCustomMirrorUrl.trim().length > 0 &&
    !normalizeCustomHuggingFaceMirrorOrigin(huggingfaceCustomMirrorUrl);

  const meteredBadgeText = useMemo(() => {
    if (!networkStatus || networkStatus.source === 'unknown') {
      return t('settings.network.status_unknown', { defaultValue: 'Unknown' });
    }
    return networkStatus.isMetered
      ? t('settings.network.status_metered', { defaultValue: 'Metered Connection' })
      : t('settings.network.status_unmetered', { defaultValue: 'Unmetered Connection' });
  }, [networkStatus, t]);

  return (
    <SettingsTabContainer id="settings-panel-network" ariaLabelledby="settings-tab-network">
      <SettingsPageHeader
        icon={<Globe size={28} />}
        title={t('settings.network.title', { defaultValue: 'Network' })}
        description={t('settings.network.description', {
          defaultValue:
            'Configure client-wide network proxy, separate GitHub & Hugging Face download mirrors, and metered-network download rules.',
        })}
      />

      <SettingsSection
        id="settings-network-proxy-section"
        title={t('settings.network.proxy_section_title', { defaultValue: 'Network Proxy' })}
        description={t('settings.network.proxy_section_desc', {
          defaultValue:
            'Applies globally to model downloads, client update checks and downloads, online speech/LLM services, cloud sync, and media servers.',
        })}
        icon={<Network size={20} />}
      >
        <SettingsItem
          id="settings-network-proxy-mode"
          title={t('settings.network.proxy_mode', { defaultValue: 'Proxy Mode' })}
          hint={t('settings.network.proxy_mode_hint', {
            defaultValue:
              'Choose whether Sona follows the system proxy, connects directly, or routes traffic through a custom HTTP/HTTPS/SOCKS5 proxy.',
          })}
        >
          <div style={{ width: '220px' }}>
            <Dropdown
              id="settings-network-proxy-mode-select"
              aria-label={t('settings.network.proxy_mode', { defaultValue: 'Proxy Mode' })}
              value={proxy.mode}
              onChange={(value) => updateProxy({ mode: value as NetworkProxyMode })}
              options={proxyModeOptions}
            />
          </div>
        </SettingsItem>

        {proxy.mode === 'custom' && (
          <>
            <SettingsItem
              id="settings-network-proxy-url"
              title={t('settings.network.proxy_url', { defaultValue: 'Proxy Address' })}
              hint={
                <span id="settings-network-proxy-url-hint">
                  {customProxyUrlInvalid
                    ? t('settings.network.proxy_url_invalid', {
                        defaultValue:
                          'Enter a valid HTTP, HTTPS, or SOCKS5 proxy URL including port (e.g. http://127.0.0.1:7890).',
                      })
                    : customProxyUrlMissing
                      ? t('settings.network.proxy_url_required', {
                          defaultValue:
                            'Enter a valid proxy URL above to activate Custom Proxy mode.',
                        })
                      : t('settings.network.proxy_url_hint', {
                          defaultValue:
                            'Supports http://, https://, socks5://, socks5h://, socks4://, and socks4a://.',
                        })}
                </span>
              }
              indent
            >
              <input
                id="settings-network-proxy-url-input"
                type="text"
                aria-label={t('settings.network.proxy_url', { defaultValue: 'Proxy Address' })}
                aria-invalid={customProxyUrlInvalid}
                aria-describedby="settings-network-proxy-url-hint"
                className={`settings-input ${customProxyUrlInvalid ? 'invalid' : ''}`}
                style={{ width: '280px' }}
                placeholder="http://127.0.0.1:7890"
                value={proxy.url}
                onChange={(e) => updateProxy({ url: e.target.value })}
                onBlur={() => setProxyDraft((prev) => ({ ...prev, url: prev.url.trim() }))}
              />
            </SettingsItem>

            <SettingsItem
              id="settings-network-proxy-username"
              title={t('settings.network.proxy_username', { defaultValue: 'Username (Optional)' })}
              indent
            >
              <input
                id="settings-network-proxy-username-input"
                type="text"
                aria-label={t('settings.network.proxy_username', {
                  defaultValue: 'Username (Optional)',
                })}
                className="settings-input"
                style={{ width: '220px' }}
                value={proxy.username ?? ''}
                onChange={(e) => updateProxy({ username: e.target.value })}
                onBlur={() =>
                  setProxyDraft((prev) => ({ ...prev, username: prev.username?.trim() ?? '' }))
                }
              />
            </SettingsItem>

            <SettingsItem
              id="settings-network-proxy-password"
              title={t('settings.network.proxy_password', { defaultValue: 'Password (Optional)' })}
              indent
            >
              <input
                id="settings-network-proxy-password-input"
                type="password"
                aria-label={t('settings.network.proxy_password', {
                  defaultValue: 'Password (Optional)',
                })}
                className="settings-input"
                style={{ width: '220px' }}
                value={proxy.password ?? ''}
                onChange={(e) => updateProxy({ password: e.target.value || undefined })}
              />
            </SettingsItem>
          </>
        )}

        <SettingsItem
          id="settings-network-proxy-test"
          title={t('settings.network.proxy_test_title', { defaultValue: 'Connection Test' })}
          hint={
            <span role="status" aria-live="polite">
              {proxyTestResult
                ? proxyTestResult.ok
                  ? t('settings.network.proxy_test_success', {
                      ms: proxyTestResult.latencyMs,
                      url: proxyTestResult.testedUrl,
                      defaultValue: `Connected to ${proxyTestResult.testedUrl} (${proxyTestResult.latencyMs} ms)`,
                    })
                  : t('settings.network.proxy_test_failed', {
                      error: proxyTestResult.error ?? 'Unknown error',
                      defaultValue: `Connection failed: ${proxyTestResult.error ?? 'Unknown error'}`,
                    })
                : t('settings.network.proxy_test_hint', {
                    defaultValue: 'Verify connectivity using the active proxy configuration.',
                  })}
            </span>
          }
        >
          <Button
            tier="secondary"
            onClick={handleTestProxy}
            disabled={
              proxyTesting || (proxy.mode === 'custom' && !isValidCustomProxyUrl(proxy.url))
            }
          >
            {proxyTesting
              ? t('settings.network.proxy_testing', { defaultValue: 'Testing...' })
              : t('settings.network.proxy_test_button', { defaultValue: 'Test Connection' })}
          </Button>
        </SettingsItem>
      </SettingsSection>

      <SettingsSection
        id="settings-network-mirrors-section"
        title={t('settings.network.mirrors_section_title', { defaultValue: 'Download Mirrors' })}
        description={t('settings.network.mirrors_section_desc', {
          defaultValue:
            'Configure mirrors separately for GitHub and Hugging Face. The GitHub mirror also accelerates client update checks and package downloads.',
        })}
        icon={<Download size={20} />}
      >
        <SettingsItem
          id="settings-network-github-mirror"
          title={t('settings.network.github_mirror', { defaultValue: 'GitHub Mirror' })}
          hint={t('settings.network.github_mirror_hint', {
            defaultValue:
              'Used for GitHub-hosted models, CUDA runtime addons, and Sona client update checks & downloads.',
          })}
        >
          <div style={{ width: '220px' }}>
            <Dropdown
              id="settings-network-github-mirror-select"
              aria-label={t('settings.network.github_mirror', { defaultValue: 'GitHub Mirror' })}
              value={githubMirror}
              onChange={(value) =>
                updateGithubMirrorDraft(value as GitHubMirrorStrategy, githubCustomMirrorUrl)
              }
              options={githubMirrorOptions}
            />
          </div>
        </SettingsItem>

        {githubMirror === 'custom' && (
          <SettingsItem
            id="settings-network-github-custom-url"
            title={t('settings.network.github_custom_url', {
              defaultValue: 'Custom GitHub Mirror Prefix',
            })}
            hint={
              <span id="settings-network-github-custom-url-hint">
                {customGithubInvalid
                  ? t('settings.network.custom_mirror_invalid', {
                      defaultValue: 'Enter a valid http:// or https:// mirror URL.',
                    })
                  : customGithubMissing
                    ? t('settings.network.custom_mirror_required', {
                        defaultValue:
                          'Enter a valid mirror URL above to activate Custom Mirror mode.',
                      })
                    : t('settings.network.github_custom_url_hint', {
                        defaultValue: 'Prefix prepended to GitHub URLs, e.g. https://gh-proxy.org/',
                      })}
              </span>
            }
            indent
          >
            <input
              id="settings-network-github-custom-url-input"
              type="text"
              aria-label={t('settings.network.github_custom_url', {
                defaultValue: 'Custom GitHub Mirror Prefix',
              })}
              aria-invalid={customGithubInvalid}
              aria-describedby="settings-network-github-custom-url-hint"
              className={`settings-input ${customGithubInvalid ? 'invalid' : ''}`}
              style={{ width: '280px' }}
              placeholder="https://gh-proxy.org/"
              value={githubCustomMirrorUrl}
              onChange={(e) => updateGithubMirrorDraft('custom', e.target.value)}
              onBlur={() => setGithubCustomUrlDraft((prev) => prev.trim())}
            />
          </SettingsItem>
        )}

        <SettingsItem
          id="settings-network-huggingface-mirror"
          title={t('settings.network.huggingface_mirror', { defaultValue: 'Hugging Face Mirror' })}
          hint={t('settings.network.huggingface_mirror_hint', {
            defaultValue: 'Used for Hugging Face-hosted local speech and LLM models.',
          })}
        >
          <div style={{ width: '220px' }}>
            <Dropdown
              id="settings-network-huggingface-mirror-select"
              aria-label={t('settings.network.huggingface_mirror', {
                defaultValue: 'Hugging Face Mirror',
              })}
              value={huggingfaceMirror}
              onChange={(value) =>
                updateHfMirrorDraft(value as HuggingFaceMirrorStrategy, huggingfaceCustomMirrorUrl)
              }
              options={huggingfaceMirrorOptions}
            />
          </div>
        </SettingsItem>

        {huggingfaceMirror === 'custom' && (
          <SettingsItem
            id="settings-network-huggingface-custom-url"
            title={t('settings.network.huggingface_custom_url', {
              defaultValue: 'Custom Hugging Face Mirror URL',
            })}
            hint={
              <span id="settings-network-huggingface-custom-url-hint">
                {customHfInvalid
                  ? t('settings.network.custom_mirror_invalid', {
                      defaultValue: 'Enter a valid http:// or https:// mirror URL.',
                    })
                  : customHfMissing
                    ? t('settings.network.custom_mirror_required', {
                        defaultValue:
                          'Enter a valid mirror URL above to activate Custom Mirror mode.',
                      })
                    : t('settings.network.huggingface_custom_url_hint', {
                        defaultValue:
                          'Mirror origin replacing https://huggingface.co, e.g. https://hf-mirror.com',
                      })}
              </span>
            }
            indent
          >
            <input
              id="settings-network-huggingface-custom-url-input"
              type="text"
              aria-label={t('settings.network.huggingface_custom_url', {
                defaultValue: 'Custom Hugging Face Mirror URL',
              })}
              aria-invalid={customHfInvalid}
              aria-describedby="settings-network-huggingface-custom-url-hint"
              className={`settings-input ${customHfInvalid ? 'invalid' : ''}`}
              style={{ width: '280px' }}
              placeholder="https://hf-mirror.com"
              value={huggingfaceCustomMirrorUrl}
              onChange={(e) => updateHfMirrorDraft('custom', e.target.value)}
              onBlur={() => setHfCustomUrlDraft((prev) => prev.trim())}
            />
          </SettingsItem>
        )}
      </SettingsSection>

      <SettingsSection
        id="settings-network-metered-section"
        title={t('settings.network.metered_section_title', {
          defaultValue: 'Metered Network Downloads',
        })}
        description={t('settings.network.metered_section_desc', {
          defaultValue:
            'Control large downloads (client update packages, local models, and CUDA runtime addons) when the active connection is metered.',
        })}
        icon={<ShieldAlert size={20} />}
      >
        <SettingsItem
          id="settings-network-metered-status"
          title={t('settings.network.current_network_status', {
            defaultValue: 'Current Connection',
          })}
          hint={meteredBadgeText}
        >
          <Button
            tier="secondary"
            size="sm"
            leftIcon={<RefreshCw size={14} />}
            onClick={refreshNetworkStatus}
            disabled={statusLoading}
          >
            {t('common.refresh', { defaultValue: 'Refresh' })}
          </Button>
        </SettingsItem>

        <SettingsItem
          id="settings-network-metered-policy"
          title={t('settings.network.metered_policy', {
            defaultValue: 'Downloads on Metered Networks',
          })}
          hint={t('settings.network.metered_policy_hint', {
            defaultValue:
              'Choose whether to ask for confirmation, always allow, or block large downloads when connected to a metered network.',
          })}
        >
          <div style={{ width: '220px' }}>
            <Dropdown
              id="settings-network-metered-policy-select"
              aria-label={t('settings.network.metered_policy', {
                defaultValue: 'Downloads on Metered Networks',
              })}
              value={meteredPolicy}
              onChange={(value) =>
                updateConfig({ meteredDownloadPolicy: value as MeteredDownloadPolicy })
              }
              options={meteredPolicyOptions}
            />
          </div>
        </SettingsItem>
      </SettingsSection>
    </SettingsTabContainer>
  );
}

export default SettingsNetworkTab;
