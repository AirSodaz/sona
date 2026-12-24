import { type JSX, useEffect } from 'react';
import { useTranslation } from 'react-i18next';
import { useAppUpdater } from '../../hooks/useAppUpdater';
import { openLogFolder, openThirdPartyNotices } from '../../services/tauri/app';
import { openUrl } from '../../services/tauri/platform/opener';
import { formatChannelBadgeLabel, getAppBuildInfo } from '../../utils/channel';
import { logger } from '../../utils/logger';
import {
  BookIcon,
  CheckIcon,
  DownloadIcon,
  ExternalLinkIcon,
  GithubIcon,
  HeartIcon,
  ProcessingIcon,
} from '../Icons';
import { Button } from '../ui/Button';

/**
 * Redesigned About page with centered card-based layout.
 * Features a hero section with app logo, info cards, and action buttons.
 */
export function SettingsAboutTab(): JSX.Element {
  const { t } = useTranslation();
  const {
    status,
    updateInfo,
    checkUpdate,
    resetStatus,
    installUpdate,
    progress,
    relaunchToUpdate,
  } = useAppUpdater();

  useEffect(() => {
    return () => {
      resetStatus();
    };
  }, [resetStatus]);
  const buildInfo = getAppBuildInfo();
  const channel = buildInfo.channel;
  const channelLabel = formatChannelBadgeLabel(channel);
  const displayVersion = `v${buildInfo.displayVersion}`;
  const handleOpenHomepage = async () => {
    try {
      await openUrl('https://github.com/AirSodaz/sona');
    } catch (error) {
      logger.error('Failed to open homepage:', error);
    }
  };

  const handleOpenLogFolder = async () => {
    try {
      await openLogFolder();
    } catch (error) {
      logger.error('Failed to open log folder:', error);
    }
  };

  const handleOpenThirdPartyNotices = async () => {
    try {
      await openThirdPartyNotices();
    } catch (error) {
      logger.error('Failed to open third-party notices:', error);
    }
  };

  const renderUpdateContent = () => {
    if (!buildInfo.isUpdateSupported) {
      return (
        <div className="update-status update-disabled">
          <span>
            {t('settings.update_disabled_for_channel', {
              channel: channelLabel,
              defaultValue: `Auto-update is disabled for ${channelLabel} builds.`,
            })}
          </span>
        </div>
      );
    }
    switch (status) {
      case 'idle':
        return (
          <Button tier="primary" onClick={() => checkUpdate(true)}>
            {t('settings.about_check_updates')}
          </Button>
        );
      case 'checking':
        return (
          <div className="update-status">
            <ProcessingIcon className="w-5 h-5 text-primary queue-icon-spin" />
            <span>{t('settings.update_checking')}</span>
          </div>
        );
      case 'available':
        return (
          <div className="update-available-container">
            <div className="update-info">
              <DownloadIcon className="w-5 h-5 text-primary" />
              <span>{t('settings.update_available', { version: updateInfo?.version })}</span>
            </div>
            <Button tier="primary" onClick={() => void installUpdate()}>
              {t('settings.update_btn_install')}
            </Button>
          </div>
        );
      case 'uptodate':
        return (
          <div className="update-status success">
            <CheckIcon
              className="w-5 h-5 text-green-500"
              style={{ color: 'var(--color-success)' }}
            />
            <span>{t('settings.update_not_available')}</span>
          </div>
        );
      case 'downloading':
      case 'installing':
        return (
          <div className="update-progress-container">
            <div className="update-progress-header">
              <span>
                {status === 'downloading'
                  ? t('settings.update_downloading')
                  : t('settings.update_installing')}
              </span>
              <span>{progress}%</span>
            </div>
            <div className="progress-bar">
              <div className="progress-bar-fill" style={{ width: `${progress}%` }} />
            </div>
          </div>
        );
      case 'downloaded':
        return (
          <div className="update-status success">
            <CheckIcon
              className="w-5 h-5 text-green-500"
              style={{ color: 'var(--color-success)' }}
            />
            <span>{t('settings.update_relaunch')}</span>
            <Button tier="primary" onClick={relaunchToUpdate}>
              {t('settings.update_btn_relaunch')}
            </Button>
          </div>
        );
      case 'error':
      default:
        return (
          <Button tier="primary" onClick={() => checkUpdate(true)}>
            {t('settings.about_check_updates')}
          </Button>
        );
    }
  };

  return (
    <div
      className="about-container"
      role="tabpanel"
      id="settings-panel-about"
      aria-labelledby="settings-tab-about"
    >
      {/* Hero Section */}
      <div className="about-header">
        <div className="about-logo">
          <img
            src="/sona.svg"
            alt="Sona Logo"
            style={{ width: '100%', height: '100%', borderRadius: 'inherit' }}
          />
        </div>
        <div id="settings-about-version" className="about-title">
          <h2>Sona</h2>
          <span className={`about-version-badge channel-${channel}`}>
            <span className="about-version-text">{displayVersion}</span>
            <span className="about-version-divider">/</span>
            <span className="about-channel-text">{channelLabel}</span>
          </span>
        </div>
        <p className="about-description">{t('settings.about_desc')}</p>
      </div>

      {/* Info Cards */}
      <div className="about-cards">
        <button
          id="settings-about-homepage"
          className="about-card about-card-clickable"
          onClick={handleOpenHomepage}
          aria-label={t('settings.about_source_code')}
        >
          <div className="about-card-icon">
            <GithubIcon />
          </div>
          <div className="about-card-content">
            <div className="about-card-title">{t('settings.about_source_code')}</div>
            <div className="about-card-subtitle">github.com/AirSodaz/sona</div>
          </div>
          <div className="about-card-arrow">
            <ExternalLinkIcon />
          </div>
        </button>

        <button
          id="settings-about-logs"
          className="about-card about-card-clickable"
          onClick={handleOpenLogFolder}
          aria-label={t('settings.about_open_logs')}
        >
          <div className="about-card-icon">
            <BookIcon />
          </div>
          <div className="about-card-content">
            <div className="about-card-title">{t('settings.about_open_logs')}</div>
            <div className="about-card-subtitle">{t('settings.about_open_logs_desc')}</div>
          </div>
          <div className="about-card-arrow">
            <ExternalLinkIcon />
          </div>
        </button>

        <button
          id="settings-about-third-party-notices"
          className="about-card about-card-clickable"
          onClick={handleOpenThirdPartyNotices}
          aria-label={t('settings.about_built_with')}
        >
          <div className="about-card-icon">
            <HeartIcon />
          </div>
          <div className="about-card-content">
            <div className="about-card-title">{t('settings.about_built_with')}</div>
            <div className="about-card-subtitle">{t('settings.about_built_with_desc')}</div>
          </div>
          <div className="about-card-arrow">
            <ExternalLinkIcon />
          </div>
        </button>
      </div>

      {/* Actions */}
      <div id="settings-about-check-updates" className="about-actions">
        {renderUpdateContent()}
      </div>

      {/* Footer */}
      <div className="about-footer">
        <span>{t('settings.about_license')}</span>
      </div>
    </div>
  );
}

export default SettingsAboutTab;
