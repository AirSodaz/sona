import { Languages, Stethoscope } from 'lucide-react';
import React from 'react';
import { useTranslation } from 'react-i18next';
import { APP_FONT_OPTIONS, normalizeAppFont } from '../../constants/appFonts';
import { APP_LANGUAGE_OPTIONS } from '../../constants/appLanguages';
import { useSetConfig, useUIConfig } from '../../stores/configStore';
import type { AppFont, AppLanguagePreference, AppLogLevel } from '../../types/config';
import { APP_LOG_LEVELS, normalizeLogLevel } from '../../utils/logLevel';
import { markSettingsPerf } from '../../utils/settingsPerf';
import { Dropdown } from '../Dropdown';
import { GeneralIcon } from '../Icons';
import { Switch } from '../Switch';
import { Button } from '../ui/Button';
import {
  SettingsItem,
  SettingsPageHeader,
  SettingsSection,
  SettingsTabContainer,
} from './SettingsLayout';
import { ThemePreviewAuto, ThemePreviewDark, ThemePreviewLight } from './ThemePreview';

interface SettingsGeneralTabProps {
  isVisible?: boolean;
  isPrewarming?: boolean;
  onOpenDiagnostics?: () => void;
}

export function SettingsGeneralTab({
  isVisible = true,
  isPrewarming = false,
  onOpenDiagnostics,
}: SettingsGeneralTabProps): React.JSX.Element {
  const { t } = useTranslation();
  const config = useUIConfig();
  const updateConfig = useSetConfig();

  React.useEffect(() => {
    if (!isVisible && !isPrewarming) {
      return;
    }

    const markerPrefix = isPrewarming ? 'settings.prewarm.general' : 'settings.general';
    markSettingsPerf(`${markerPrefix}.commit`);
    const frameId = requestAnimationFrame(() => {
      markSettingsPerf(`${markerPrefix}.raf`);
    });

    return () => cancelAnimationFrame(frameId);
  }, [isPrewarming, isVisible]);

  const appLanguage = config.appLanguage || 'auto';
  const theme = config.theme || 'auto';
  const font = config.font || 'system';
  const minimizeToTrayOnExit = config.minimizeToTrayOnExit ?? true;
  const autoStart = config.autoStart ?? false;
  const silentStart = config.silentStart ?? false;
  const autoCheckUpdates = config.autoCheckUpdates ?? true;
  const autoDownloadUpdates = config.autoDownloadUpdates ?? true;
  const logLevel = normalizeLogLevel(config.logLevel);

  return (
    <SettingsTabContainer id="settings-panel-general" ariaLabelledby="settings-tab-general">
      <SettingsPageHeader
        icon={<GeneralIcon width={28} height={28} />}
        title={t('settings.general')}
        description={t('settings.general_description')}
      />
      <SettingsSection title={t('settings.general_title')} icon={<Languages size={20} />}>
        <SettingsItem title={t('settings.language')} hint={t('settings.language_hint')}>
          <div style={{ width: '200px' }}>
            <Dropdown
              id="settings-language"
              value={appLanguage}
              onChange={(value) => updateConfig({ appLanguage: value as AppLanguagePreference })}
              options={APP_LANGUAGE_OPTIONS.map((option) => ({
                value: option.value,
                label: t(option.labelKey, { defaultValue: option.defaultLabel }),
              }))}
            />
          </div>
        </SettingsItem>

        <SettingsItem id="settings-theme" title={t('settings.theme')} layout="vertical">
          <div className="theme-selector-container">
            <button
              type="button"
              className={`theme-card ${theme === 'light' ? 'active' : ''}`}
              onClick={() => updateConfig({ theme: 'light' })}
              aria-label={t('settings.theme_light')}
              aria-pressed={theme === 'light'}
            >
              <div className="theme-preview light">
                <ThemePreviewLight />
              </div>
              <span className="theme-label">{t('settings.theme_light')}</span>
            </button>

            <button
              type="button"
              className={`theme-card ${theme === 'dark' ? 'active' : ''}`}
              onClick={() => updateConfig({ theme: 'dark' })}
              aria-label={t('settings.theme_dark')}
              aria-pressed={theme === 'dark'}
            >
              <div className="theme-preview dark">
                <ThemePreviewDark />
              </div>
              <span className="theme-label">{t('settings.theme_dark')}</span>
            </button>

            <button
              type="button"
              className={`theme-card ${theme === 'auto' ? 'active' : ''}`}
              onClick={() => updateConfig({ theme: 'auto' })}
              aria-label={t('common.auto')}
              aria-pressed={theme === 'auto'}
            >
              <div className="theme-preview auto">
                <ThemePreviewAuto />
              </div>
              <span className="theme-label">{t('common.auto')}</span>
            </button>
          </div>
        </SettingsItem>

        <SettingsItem title={t('settings.font')}>
          <div style={{ width: '240px' }}>
            <Dropdown
              id="settings-font"
              value={normalizeAppFont(font)}
              onChange={(value) => updateConfig({ font: value as AppFont })}
              options={APP_FONT_OPTIONS.map((option) => ({
                value: option.value,
                label: t(option.labelKey, { defaultValue: option.defaultLabel }),
                style: { fontFamily: option.stack },
              }))}
            />
          </div>
        </SettingsItem>
      </SettingsSection>

      <SettingsSection>
        <SettingsItem title={t('settings.log_level')} hint={t('settings.log_level_hint')}>
          <div style={{ width: '180px' }}>
            <Dropdown
              id="settings-log-level"
              aria-label={t('settings.log_level')}
              value={logLevel}
              onChange={(value) => updateConfig({ logLevel: value as AppLogLevel })}
              options={APP_LOG_LEVELS.map((level) => ({
                value: level,
                label: t(`settings.log_level_${level}`),
              }))}
            />
          </div>
        </SettingsItem>

        <SettingsItem
          id="settings-auto-start"
          title={t('settings.auto_start')}
          hint={t('settings.auto_start_hint')}
        >
          <Switch
            checked={autoStart}
            onChange={(enabled) =>
              updateConfig({
                autoStart: enabled,
                ...(!enabled ? { silentStart: false } : {}),
              })
            }
          />
        </SettingsItem>

        <SettingsItem
          id="settings-tray-exit"
          title={t('settings.minimize_to_tray')}
          hint={t('settings.minimize_to_tray_hint')}
        >
          <Switch
            checked={minimizeToTrayOnExit}
            onChange={(enabled) =>
              updateConfig({
                minimizeToTrayOnExit: enabled,
                ...(!enabled ? { silentStart: false } : {}),
              })
            }
          />
        </SettingsItem>

        <SettingsItem
          id="settings-silent-start"
          title={t('settings.silent_start')}
          hint={
            !autoStart || !minimizeToTrayOnExit
              ? t('settings.silent_start_disabled_hint', {
                  defaultValue:
                    'Requires "Launch on startup" and "Minimize to tray on exit" to be enabled.',
                })
              : t('settings.silent_start_hint')
          }
        >
          <Switch
            checked={autoStart && minimizeToTrayOnExit && silentStart}
            disabled={!autoStart || !minimizeToTrayOnExit}
            onChange={(enabled) => updateConfig({ silentStart: enabled })}
          />
        </SettingsItem>

        <SettingsItem id="settings-auto-check-updates" title={t('settings.auto_check_updates')}>
          <Switch
            checked={autoCheckUpdates}
            onChange={(enabled) => updateConfig({ autoCheckUpdates: enabled })}
          />
        </SettingsItem>

        <SettingsItem
          id="settings-auto-download-updates"
          title={t('settings.auto_download_updates')}
          hint={
            !autoCheckUpdates
              ? t('settings.auto_download_updates_disabled_hint', {
                  defaultValue: 'Requires "Automatically check for updates" to be enabled.',
                })
              : t('settings.auto_download_updates_hint', {
                  defaultValue:
                    'Automatically download updates in the background so you can restart to update or install when you exit.',
                })
          }
        >
          <Switch
            checked={autoCheckUpdates && autoDownloadUpdates}
            disabled={!autoCheckUpdates}
            onChange={(enabled) => updateConfig({ autoDownloadUpdates: enabled })}
          />
        </SettingsItem>
      </SettingsSection>

      <SettingsSection
        title={t('settings.diagnostics.title', { defaultValue: 'Model & Environment Diagnostics' })}
        description={t('settings.diagnostics.entry_description', {
          defaultValue:
            'Open a dedicated diagnostics page for the local transcription path, runtime readiness, and packaged environment checks.',
        })}
        icon={<Stethoscope size={20} />}
      >
        <SettingsItem
          id="settings-diagnostics"
          title={t('settings.diagnostics.entry_title', { defaultValue: 'Diagnostics' })}
          hint={t('settings.diagnostics.entry_hint', {
            defaultValue:
              'Review the current local setup and jump straight to the clearest fix when something is off.',
          })}
        >
          <Button tier="secondary" onClick={onOpenDiagnostics} disabled={!onOpenDiagnostics}>
            {t('settings.diagnostics.open_button', { defaultValue: 'Open Diagnostics' })}
          </Button>
        </SettingsItem>
      </SettingsSection>
    </SettingsTabContainer>
  );
}

export default SettingsGeneralTab;
