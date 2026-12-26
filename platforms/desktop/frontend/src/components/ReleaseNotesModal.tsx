import { Info, Sparkles } from 'lucide-react';
import type { JSX } from 'react';
import { useTranslation } from 'react-i18next';
import { useAppUpdater } from '../hooks/useAppUpdater';
import { openLatestReleasePage } from '../stores/appUpdaterStore';
import { getAppBuildInfo } from '../utils/channel';
import { formatReleaseDate, resolveReleaseCompareInfo } from '../utils/updateMetadataStorage';
import { ExternalLinkIcon } from './Icons';
import { Modal } from './Modal';
import { ReleaseNotesContent } from './ReleaseNotesContent';
import { Button } from './ui/Button';

import './ReleaseNotesModal.css';

export function ReleaseNotesModal(): JSX.Element | null {
  const { t, i18n } = useTranslation();
  const { status, releaseNotesModal, closeReleaseNotesModal, installUpdate, relaunchToUpdate } =
    useAppUpdater();

  if (!releaseNotesModal) {
    return null;
  }

  const { version, body, date, source, fromCommitSha, fromBuildNumber } = releaseNotesModal;
  const isWhatsNew = source === 'whats-new';
  const buildInfo = getAppBuildInfo();
  const isNightly = buildInfo.channel === 'nightly';
  const formattedDate = formatReleaseDate(date, i18n?.language);

  const compareInfo = resolveReleaseCompareInfo({
    channel: buildInfo.channel,
    targetVersion: version,
    body,
    baselineCommitSha: isWhatsNew ? fromCommitSha : buildInfo.commitSha,
    baselineBuildNumber: isWhatsNew ? fromBuildNumber : buildInfo.buildNumber,
  });

  const title = isWhatsNew
    ? t('settings.update_whats_new_title', {
        version,
        defaultValue: `Updated to v${version}`,
      })
    : t('settings.update_release_notes_modal_title', {
        version,
        defaultValue: `Release notes — v${version}`,
      });

  const metaParts: Array<{ key: string; text: string }> = [];
  if (formattedDate) {
    metaParts.push({ key: 'date', text: formattedDate });
  }
  if (isNightly && !compareInfo.isSkipped && compareInfo.isCompareUrl) {
    metaParts.push({
      key: 'nightly-range',
      text: t('settings.update_nightly_since_previous', {
        defaultValue: 'Changes since the previous nightly',
      }),
    });
  }

  const handlePrimaryAction = () => {
    if (isWhatsNew) {
      closeReleaseNotesModal();
      return;
    }
    if (status === 'downloaded') {
      closeReleaseNotesModal();
      void relaunchToUpdate();
      return;
    }
    if (status === 'available') {
      closeReleaseNotesModal();
      void installUpdate();
      return;
    }
    closeReleaseNotesModal();
  };

  let primaryLabel = t('common.close', { defaultValue: 'Close' });
  if (isWhatsNew) {
    primaryLabel = t('settings.update_whats_new_dismiss', { defaultValue: 'Got it' });
  } else if (status === 'downloaded') {
    primaryLabel = t('settings.update_btn_relaunch');
  } else if (status === 'available') {
    primaryLabel = t('settings.update_btn_install');
  }

  const externalLabel = compareInfo.isCompareUrl
    ? t('settings.update_compare_on_github', { defaultValue: 'Compare changes on GitHub' })
    : t('settings.update_view_release', { defaultValue: 'View release on GitHub' });

  const footer = (
    <div className="release-notes-modal-footer">
      <Button
        tier="ghost"
        size="sm"
        rightIcon={<ExternalLinkIcon />}
        onClick={() => void openLatestReleasePage(version, compareInfo.url)}
      >
        {externalLabel}
      </Button>
      <Button tier="primary" onClick={handlePrimaryAction}>
        {primaryLabel}
      </Button>
    </div>
  );

  return (
    <Modal
      isOpen={true}
      onClose={closeReleaseNotesModal}
      title={
        <div className="release-notes-modal-header">
          {isWhatsNew ? (
            <span className="release-notes-modal-hero-icon" aria-hidden="true">
              <Sparkles size={15} strokeWidth={1.75} />
            </span>
          ) : null}
          <div className="release-notes-modal-title-group">
            <span className="release-notes-modal-title">{title}</span>
            {metaParts.length > 0 ? (
              <div className="release-notes-modal-meta">
                {metaParts.map((part, index) => (
                  <span key={part.key} className="release-notes-modal-meta-item">
                    {index > 0 ? (
                      <span className="release-notes-modal-meta-sep" aria-hidden="true">
                        ·
                      </span>
                    ) : null}
                    <span>{part.text}</span>
                  </span>
                ))}
              </div>
            ) : null}
          </div>
        </div>
      }
      size="md"
      className="release-notes-modal"
      footer={footer}
    >
      {isNightly && compareInfo.isSkipped ? (
        <div className="release-notes-nightly-banner" role="note">
          <Info size={15} className="release-notes-nightly-banner-icon" aria-hidden="true" />
          <div className="release-notes-nightly-banner-body">
            <span>
              {t('settings.update_nightly_skipped_hint', {
                defaultValue:
                  'You may have skipped multiple nightly builds. Notes below only cover changes since the previous nightly.',
              })}
            </span>
            {compareInfo.isCompareUrl ? (
              <button
                type="button"
                className="release-notes-banner-link"
                onClick={() => void openLatestReleasePage(version, compareInfo.url)}
              >
                {t('settings.update_nightly_compare_full', {
                  defaultValue: 'View full comparison',
                })}
              </button>
            ) : null}
          </div>
        </div>
      ) : null}
      <ReleaseNotesContent
        key={`${source}:${version}`}
        body={body}
        emptyText={t('settings.update_release_notes_empty', {
          defaultValue: 'No release notes are available for this version.',
        })}
      />
    </Modal>
  );
}

export default ReleaseNotesModal;
