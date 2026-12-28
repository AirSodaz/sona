import { AlertCircle, ChevronRight } from 'lucide-react';
import { type JSX, useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { useAppUpdater } from '../../hooks/useAppUpdater';
import { openLogFolder } from '../../services/tauri/app';
import { openUrl } from '../../services/tauri/platform/opener';
import { openLatestReleasePage } from '../../stores/appUpdaterStore';
import { formatChannelBadgeLabel, getAppBuildInfo } from '../../utils/channel';
import { logger } from '../../utils/logger';
import {
  formatCheckTimestamp,
  formatDownloadBytes,
  formatReleaseDate,
  sanitizeReleaseNotes,
} from '../../utils/updateMetadataStorage';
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
import { type AboutDocument, AboutDocumentModal } from './AboutDocumentModal';

/**
 * Redesigned About page with centered card-based layout.
 * Features a hero section with app logo, info cards, and a unified update card.
 */
export function SettingsAboutTab(): JSX.Element {
  const { t, i18n } = useTranslation();
  const [openDocument, setOpenDocument] = useState<AboutDocument | null>(null);
  const {
    status,
    updateInfo,
    checkUpdate,
    resetStatus,
    installUpdate,
    cancelDownload,
    progress,
    downloadedBytes,
    totalBytes,
    isVerifying,
    lastCheckedAt,
    lastApplyError,
    relaunchToUpdate,
    isRelaunching,
    openReleaseNotesModal,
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
  const releaseDateLabel = formatReleaseDate(updateInfo?.date, i18n?.language);
  const fullReleaseNotes = useMemo(
    () => sanitizeReleaseNotes(updateInfo?.body),
    [updateInfo?.body]
  );
  const lastCheckedLabel = lastCheckedAt
    ? formatCheckTimestamp(lastCheckedAt, i18n?.language)
    : null;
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

  const renderReleaseLink = () => {
    if (!updateInfo) {
      return null;
    }
    if (fullReleaseNotes) {
      return (
        <button
          type="button"
          className="about-update-link"
          onClick={() =>
            openReleaseNotesModal({
              version: updateInfo.version,
              body: updateInfo.body ?? fullReleaseNotes,
              date: updateInfo.date ?? null,
              source: 'update',
            })
          }
        >
          <span>{t('settings.update_release_notes_btn', { defaultValue: 'Release notes' })}</span>
        </button>
      );
    }
    return (
      <button
        type="button"
        className="about-update-link"
        onClick={() => void openLatestReleasePage(updateInfo.version)}
      >
        <span>{t('settings.update_view_release', { defaultValue: 'View release on GitHub' })}</span>
        <ExternalLinkIcon />
      </button>
    );
  };

  const renderUpdateCard = () => {
    const updateCardTitle = t('settings.update_card_title', {
      defaultValue: 'Software Updates',
    });

    if (!buildInfo.isUpdateSupported) {
      return (
        <div className="about-update-card is-disabled">
          <div className="about-update-row">
            <div className="about-card-icon">
              <DownloadIcon />
            </div>
            <div className="about-card-content">
              <div className="about-card-title">{updateCardTitle}</div>
              <div className="about-card-subtitle">
                {t('settings.update_disabled_for_channel', {
                  channel: channelLabel,
                  defaultValue: `Auto-update is disabled for ${channelLabel} builds.`,
                })}
              </div>
            </div>
          </div>
        </div>
      );
    }

    const lastCheckedSubtitle = lastCheckedLabel
      ? t('settings.update_last_checked', {
          time: lastCheckedLabel,
          defaultValue: `Last checked: ${lastCheckedLabel}`,
        })
      : t('settings.update_last_checked_never', {
          defaultValue: 'Not checked yet',
        });

    if (status === 'checking') {
      return (
        <div className="about-update-card is-checking">
          <div className="about-update-row">
            <div className="about-card-icon is-info">
              <ProcessingIcon className="queue-icon-spin" />
            </div>
            <div className="about-card-content">
              <div className="about-card-title">{t('settings.update_checking')}</div>
              <div className="about-card-subtitle">{lastCheckedSubtitle}</div>
            </div>
          </div>
        </div>
      );
    }

    if (status === 'uptodate') {
      return (
        <div className="about-update-card is-success">
          <div className="about-update-row">
            <div className="about-card-icon is-success">
              <CheckIcon />
            </div>
            <div className="about-card-content">
              <div className="about-card-title">{t('settings.update_not_available')}</div>
              <div className="about-card-subtitle">{lastCheckedSubtitle}</div>
            </div>
          </div>
        </div>
      );
    }

    if (status === 'available') {
      return (
        <div className="about-update-card is-accent">
          <div className="about-update-row">
            <div className="about-card-icon is-accent">
              <DownloadIcon />
            </div>
            <div className="about-card-content">
              <div className="about-card-title">
                {t('settings.update_available', { version: updateInfo?.version })}
              </div>
              <div className="about-card-subtitle about-update-meta-line">
                {releaseDateLabel ? <span>{releaseDateLabel}</span> : null}
                {releaseDateLabel ? <span aria-hidden="true">·</span> : null}
                {renderReleaseLink()}
              </div>
            </div>
            <div className="about-update-action">
              <Button tier="primary" size="sm" onClick={() => void installUpdate()}>
                {t('settings.update_btn_install')}
              </Button>
            </div>
          </div>
        </div>
      );
    }

    if (status === 'downloading' || status === 'installing') {
      const isIndeterminate = isVerifying || status === 'installing' || !totalBytes;
      const titleText = isVerifying
        ? t('settings.update_verifying', { defaultValue: 'Verifying package...' })
        : status === 'downloading'
          ? t('settings.update_downloading')
          : t('settings.update_installing');
      const progressText =
        isVerifying || status === 'installing'
          ? null
          : totalBytes && totalBytes > 0
            ? `${formatDownloadBytes(downloadedBytes)} / ${formatDownloadBytes(totalBytes)} (${progress}%)`
            : downloadedBytes > 0
              ? formatDownloadBytes(downloadedBytes)
              : null;
      return (
        <div className="about-update-card is-accent">
          <div className="about-update-row">
            <div className="about-card-icon is-accent">
              <ProcessingIcon className="queue-icon-spin" />
            </div>
            <div className="about-card-content">
              <div className="about-card-title" aria-live="polite">
                {titleText}
              </div>
              {progressText ? (
                <div className="about-card-subtitle about-update-progress-text">{progressText}</div>
              ) : null}
            </div>
            {status === 'downloading' && !isVerifying ? (
              <div className="about-update-action">
                <Button tier="ghost" size="sm" onClick={() => void cancelDownload()}>
                  {t('common.cancel', { defaultValue: 'Cancel' })}
                </Button>
              </div>
            ) : null}
          </div>
          <div
            className="about-update-progress-track"
            role="progressbar"
            aria-label={titleText}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={isIndeterminate ? undefined : progress}
            aria-valuetext={progressText ?? titleText}
          >
            <div
              className={
                isIndeterminate
                  ? 'about-update-progress-fill progress-bar-indeterminate'
                  : 'about-update-progress-fill'
              }
              style={isIndeterminate ? undefined : { width: `${progress}%` }}
            />
          </div>
        </div>
      );
    }

    if (status === 'downloaded') {
      return (
        <div className={`about-update-card ${lastApplyError ? 'is-warning' : 'is-success'}`}>
          <div className="about-update-row">
            <div className={`about-card-icon ${lastApplyError ? 'is-warning' : 'is-success'}`}>
              {lastApplyError ? <AlertCircle /> : <CheckIcon />}
            </div>
            <div className="about-card-content">
              <div className="about-card-title">{t('settings.update_relaunch')}</div>
              <div className="about-card-subtitle about-update-meta-line">
                {updateInfo?.version ? <span>v{updateInfo.version}</span> : null}
                {updateInfo?.version && releaseDateLabel ? <span aria-hidden="true">·</span> : null}
                {releaseDateLabel ? <span>{releaseDateLabel}</span> : null}
                {updateInfo?.version || releaseDateLabel ? <span aria-hidden="true">·</span> : null}
                {renderReleaseLink()}
              </div>
            </div>
            <div className="about-update-action">
              <Button
                tier="ghost"
                size="sm"
                onClick={() => void checkUpdate(true)}
                disabled={isRelaunching}
              >
                {t('settings.about_check_updates')}
              </Button>
              <Button tier="primary" size="sm" onClick={relaunchToUpdate} disabled={isRelaunching}>
                {t('settings.update_btn_relaunch')}
              </Button>
            </div>
          </div>
          {lastApplyError ? (
            <div className="about-update-error" role="alert">
              {t('settings.update_apply_failed_hint', {
                error: lastApplyError,
                defaultValue: `Previous install attempt failed: ${lastApplyError}`,
              })}
            </div>
          ) : null}
        </div>
      );
    }

    return (
      <div className="about-update-card">
        <div className="about-update-row">
          <div className="about-card-icon">
            <DownloadIcon />
          </div>
          <div className="about-card-content">
            <div className="about-card-title">{updateCardTitle}</div>
            <div className="about-card-subtitle">{lastCheckedSubtitle}</div>
          </div>
          <div className="about-update-action">
            <Button tier="secondary" size="sm" onClick={() => checkUpdate(true)}>
              {t('settings.about_check_updates')}
            </Button>
          </div>
        </div>
      </div>
    );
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
          onClick={() => setOpenDocument('notices')}
          aria-haspopup="dialog"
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
            <ChevronRight />
          </div>
        </button>

        {/* Unified Update Card */}
        <div className="about-section-divider" aria-hidden="true" />
        <div id="settings-about-check-updates" className="about-actions">
          {renderUpdateCard()}
        </div>
      </div>

      {/* Footer */}
      <div className="about-footer">
        <button
          type="button"
          className="about-license-link"
          aria-haspopup="dialog"
          onClick={() => setOpenDocument('license')}
        >
          {t('settings.about_license')}
        </button>
      </div>
      {openDocument && (
        <AboutDocumentModal
          key={openDocument}
          documentType={openDocument}
          onOpenNotices={() => setOpenDocument('notices')}
          onClose={() => setOpenDocument(null)}
        />
      )}
    </div>
  );
}

export default SettingsAboutTab;
