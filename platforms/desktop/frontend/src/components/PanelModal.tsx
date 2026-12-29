import { ArrowLeft, X } from 'lucide-react';
import React from 'react';
import { useTranslation } from 'react-i18next';
import { useAnimatedPresence } from '../hooks/useAnimatedPresence';
import { useFocusTrap } from '../hooks/useFocusTrap';
import { MODAL_BACKDROP_OWNER_ATTR, useModalBackdropOwner } from '../hooks/useModalBackdropOwner';
import { joinClassNames } from '../utils/classNames';
import { ModalPortal } from './ModalPortal';
import { ModalDragStrip } from './titlebar/ModalDragStrip';
import { IconButton } from './ui/Button';

import './PanelModal.css';

type PanelModalSize = 'default' | 'settings';
type PanelModalOrigin = 'standalone' | 'settings';

interface PanelModalProps {
  isOpen: boolean;
  onClose: () => void;
  ariaLabel?: string;
  ariaLabelledby?: string;
  size?: PanelModalSize;
  origin?: PanelModalOrigin;
  onBack?: () => void;
  backLabel?: string;
  closeLabel?: string;
  className?: string;
  overlayClassName?: string;
  headerClassName?: string;
  headerCopyClassName?: string;
  headerControlsClassName?: string;
  toolbarClassName?: string;
  badgeClassName?: string;
  metaClassName?: string;
  contentClassName?: string;
  hideHeader?: boolean;
  hideCloseButton?: boolean;
  headerLeading?: React.ReactNode;
  badge?: React.ReactNode;
  title: React.ReactNode;
  description?: React.ReactNode;
  headerActions?: React.ReactNode;
  meta?: React.ReactNode;
  errorBanner?: React.ReactNode;
  children: React.ReactNode;
  shellRef?: React.Ref<HTMLDivElement>;
}

export function PanelModal({
  isOpen,
  onClose,
  ariaLabel,
  ariaLabelledby,
  size = 'default',
  origin = 'standalone',
  onBack,
  backLabel,
  closeLabel,
  className,
  overlayClassName,
  headerClassName,
  headerCopyClassName,
  headerControlsClassName,
  toolbarClassName,
  badgeClassName,
  metaClassName,
  contentClassName,
  hideHeader = false,
  hideCloseButton = false,
  headerLeading,
  badge,
  title,
  description,
  headerActions,
  meta,
  errorBanner,
  children,
  shellRef,
}: PanelModalProps): React.JSX.Element | null {
  const { t } = useTranslation();
  const resolvedBackLabel = backLabel ?? t('common.back', { defaultValue: 'Back' });
  const resolvedCloseLabel = closeLabel ?? t('common.close', { defaultValue: 'Close' });

  const overlayRef = React.useRef<HTMLDivElement>(null);
  const internalRef = React.useRef<HTMLDivElement>(null);
  const wasBackdropOwnerRef = React.useRef(false);
  const { isRendered, isClosing } = useAnimatedPresence(isOpen, 130);

  React.useImperativeHandle(shellRef, () => internalRef.current as HTMLDivElement);

  useFocusTrap(isOpen, onClose, internalRef);
  React.useLayoutEffect(() => {
    if (!isOpen) return undefined;
    return () => {
      wasBackdropOwnerRef.current = Boolean(
        overlayRef.current?.hasAttribute(MODAL_BACKDROP_OWNER_ATTR)
      );
    };
  }, [isOpen]);
  useModalBackdropOwner(overlayRef, isOpen);

  if (!isRendered) {
    return null;
  }

  const isClosingBackdrop = isClosing && wasBackdropOwnerRef.current;

  return (
    <ModalPortal>
      <div
        ref={overlayRef}
        className={joinClassNames(
          'panel-modal-overlay',
          `panel-modal-origin-${origin}`,
          overlayClassName
        )}
        data-closing={isClosing ? 'true' : undefined}
        data-closing-backdrop={isClosingBackdrop ? 'true' : undefined}
        aria-hidden={isClosing ? 'true' : undefined}
        onClick={isOpen ? onClose : undefined}
      >
        <ModalDragStrip
          shellRef={internalRef}
          onBackdropClick={isOpen ? onClose : undefined}
          stopClickPropagation
        />
        <div
          ref={internalRef}
          className={joinClassNames('panel-modal-shell', `panel-modal-size-${size}`, className)}
          data-closing={isClosing ? 'true' : undefined}
          onClick={(event) => event.stopPropagation()}
          role="dialog"
          aria-modal="true"
          aria-label={ariaLabel}
          aria-labelledby={ariaLabelledby}
          tabIndex={-1}
        >
          {!hideHeader && (
            <div className={joinClassNames('panel-modal-header', headerClassName)}>
              <div className="panel-modal-top-row">
                <div className="panel-modal-top-leading">
                  <div className="panel-modal-header-leading">
                    {origin === 'settings' && onBack ? (
                      <IconButton
                        tier="ghost"
                        size="md"
                        className="panel-modal-back"
                        icon={<ArrowLeft size={16} />}
                        onClick={onBack}
                        aria-label={resolvedBackLabel}
                        tooltipPos="bottom"
                      />
                    ) : null}
                    {headerLeading}
                  </div>
                  {badge ? (
                    <div className={joinClassNames('panel-modal-badge', badgeClassName)}>
                      {badge}
                    </div>
                  ) : null}
                </div>
                <div
                  className={joinClassNames('panel-modal-header-controls', headerControlsClassName)}
                >
                  {headerActions ? (
                    <div className={joinClassNames('panel-modal-toolbar', toolbarClassName)}>
                      {headerActions}
                    </div>
                  ) : null}
                </div>
                {!hideCloseButton && (
                  <div className="panel-modal-close-slot">
                    <IconButton
                      tier="ghost"
                      size="md"
                      className="panel-modal-close"
                      icon={<X size={18} />}
                      onClick={onClose}
                      aria-label={resolvedCloseLabel}
                      tooltipPos="bottom-left"
                    />
                  </div>
                )}
              </div>
              <div className={joinClassNames('panel-modal-header-copy', headerCopyClassName)}>
                {typeof title === 'string' ? <h2 id={ariaLabelledby}>{title}</h2> : title}
                {description ? <p>{description}</p> : null}
              </div>
            </div>
          )}

          {meta ? (
            <div className={joinClassNames('panel-modal-meta-row', metaClassName)}>{meta}</div>
          ) : null}

          {errorBanner}

          <div className={joinClassNames('panel-modal-content', contentClassName)}>{children}</div>
        </div>
      </div>
    </ModalPortal>
  );
}
