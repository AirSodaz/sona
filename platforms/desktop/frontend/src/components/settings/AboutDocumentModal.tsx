import { useRef } from 'react';
import { useTranslation } from 'react-i18next';
import license from '../../../../../../LICENSE?raw';
import notices from '../../../../../../THIRD_PARTY_NOTICES.md?raw';
import { Modal } from '../Modal';
import { renderInlineMarkdown } from '../ReleaseNotesContent';
import { Button } from '../ui/Button';
import '../ReleaseNotesModal.css';
import './AboutDocumentModal.css';

export type AboutDocument = 'license' | 'notices';

interface AboutDocumentModalProps {
  documentType: AboutDocument;
  onOpenNotices: () => void;
  onClose: () => void;
}

function tableCells(row: string) {
  return row
    .slice(1, -1)
    .split('|')
    .map((cell) => cell.trim());
}

function NoticesTable({ block }: { block: string }) {
  const [header, , ...rows] = block.split('\n');
  const columns = tableCells(header);
  return (
    <div className="about-notices-table">
      <table>
        <thead>
          <tr>
            {columns.map((column) => (
              <th key={column} scope="col">
                {column}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr key={row}>
              {tableCells(row).map((cell, index) => (
                <td key={columns[index]}>{renderInlineMarkdown(cell, columns[index])}</td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

export function AboutDocumentModal({
  documentType,
  onOpenNotices,
  onClose,
}: AboutDocumentModalProps) {
  const { t } = useTranslation();
  const titleRef = useRef<HTMLSpanElement>(null);
  const isNotices = documentType === 'notices';
  const title = isNotices ? t('settings.about_built_with') : t('settings.about_license');
  // Both bundled files start with the document title, already shown in the modal header.
  const blocks = (isNotices ? notices : license)
    .trim()
    .replace(/\r\n/g, '\n')
    .split(/\n{2,}/)
    .slice(1);

  return (
    <Modal
      isOpen
      onClose={onClose}
      initialFocusRef={titleRef}
      title={
        <span className="release-notes-modal-title" ref={titleRef} tabIndex={-1}>
          {title}
        </span>
      }
      className={isNotices ? 'release-notes-modal about-notices-modal' : 'release-notes-modal'}
      footer={
        <Button tier="primary" onClick={onClose}>
          {t('common.close')}
        </Button>
      }
    >
      <div className="release-notes-content about-document" lang="en">
        {blocks.map((block) => {
          if (block.startsWith('## ')) {
            return (
              <h4 key={block} className="release-notes-heading">
                {block.slice(3)}
              </h4>
            );
          }
          if (block.startsWith('|')) return <NoticesTable key={block} block={block} />;
          if (block === '---') return <hr key={block} />;
          return (
            <p key={block} className="release-notes-paragraph">
              {renderInlineMarkdown(block, 'document', {
                href: 'THIRD_PARTY_NOTICES.md',
                onOpen: onOpenNotices,
              })}
            </p>
          );
        })}
      </div>
    </Modal>
  );
}
