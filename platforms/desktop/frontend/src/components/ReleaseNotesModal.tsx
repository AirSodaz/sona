import type { JSX } from 'react';
import { useTranslation } from 'react-i18next';
import { useAppUpdater } from '../hooks/useAppUpdater';
import { openLatestReleasePage } from '../stores/appUpdaterStore';
import { formatChannelBadgeLabel, getAppBuildInfo } from '../utils/channel';
import { formatReleaseDate } from '../utils/updateMetadataStorage';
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

  const { version, body, date, source } = releaseNotesModal;
  const isWhatsNew = source === 'whats-new';
  const buildInfo = getAppBuildInfo();
  const formattedDate = formatReleaseDate(date, i18n?.language);
  const channelLabel =
    buildInfo.channel !== 'stable' ? formatChannelBadgeLabel(buildInfo.channel) : null;

  const title = isWhatsNew
    ? t('settings.update_whats_new_title', {
        version,
        defaultValue: `Updated to v${version}`,
      })
    : t('settings.update_release_notes_modal_title', {
        version,
        defaultValue: `Release notes — v${version}`,
      });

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

  const footer = (
    <div className="release-notes-modal-footer">
      <Button
        tier="ghost"
        size="sm"
        rightIcon={<ExternalLinkIcon />}
        onClick={() => void openLatestReleasePage(version)}
      >
        {t('settings.update_view_release', { defaultValue: 'View release on GitHub' })}
      </Button>
      <Button tier="primary" size="sm" onClick={handlePrimaryAction}>
        {primaryLabel}
      </Button>
    </div>
  );

  return (
    <Modal
      isOpen={true}
      onClose={closeReleaseNotesModal}
      title={
        <div className="release-notes-modal-title-group">
          <span className="release-notes-modal-title">{title}</span>
          {formattedDate || channelLabel ? (
            <div className="release-notes-modal-meta">
              {formattedDate ? <span>{formattedDate}</span> : null}
              {formattedDate && channelLabel ? <span aria-hidden="true">·</span> : null}
              {channelLabel ? <span>{channelLabel}</span> : null}
            </div>
          ) : null}
        </div>
      }
      size="md"
      className="release-notes-modal"
      footer={footer}
    >
      <div className="release-notes-modal-scroll">
        <ReleaseNotesContent
          body={body}
          emptyText={t('settings.update_release_notes_empty', {
            defaultValue: 'No release notes are available for this version.',
          })}
        />
      </div>
    </Modal>
  );
}

export default ReleaseNotesModal;
