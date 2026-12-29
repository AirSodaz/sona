import { X } from 'lucide-react';
import type React from 'react';
import { useEffect, useId, useLayoutEffect, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { useAnimatedPresence } from '../hooks/useAnimatedPresence';
import { useEscapeKey } from '../hooks/useEscapeKey';
import { MODAL_BACKDROP_OWNER_ATTR, useModalBackdropOwner } from '../hooks/useModalBackdropOwner';
import { joinClassNames } from '../utils/classNames';
import { getFocusableElements, isTopMostModal } from '../utils/focusUtils';
import { ModalPortal } from './ModalPortal';
import { ModalDragStrip } from './titlebar/ModalDragStrip';
import { IconButton } from './ui/Button';

export interface ModalProps {
  isOpen: boolean;
  onClose: () => void;
  title?: React.ReactNode;
  size?: 'sm' | 'md' | 'lg';
  children: React.ReactNode;
  footer?: React.ReactNode;
  closeOnOverlayClick?: boolean;
  closeOnEsc?: boolean;
  hideCloseButton?: boolean;
  className?: string;
  initialFocusRef?: React.RefObject<HTMLElement | null>;
  autoFocus?: boolean;
  overlayClassName?: string;
  overlayStyle?: React.CSSProperties;
  shellStyle?: React.CSSProperties;
  bodyStyle?: React.CSSProperties;
  role?: 'dialog' | 'alertdialog';
}

export function Modal({
  isOpen,
  onClose,
  title,
  size = 'md',
  children,
  footer,
  closeOnOverlayClick = true,
  closeOnEsc = true,
  hideCloseButton = false,
  className,
  initialFocusRef,
  autoFocus = true,
  overlayClassName,
  overlayStyle,
  shellStyle,
  bodyStyle,
  role = 'dialog',
}: ModalProps): React.JSX.Element | null {
  const { t } = useTranslation();
  const overlayRef = useRef<HTMLDivElement>(null);
  const modalRef = useRef<HTMLDivElement>(null);
  const headerRef = useRef<HTMLDivElement>(null);
  const bodyContentRef = useRef<HTMLDivElement>(null);
  const footerRef = useRef<HTMLDivElement>(null);

  const previousFocusRef = useRef<HTMLElement | null>(null);
  const wasBackdropOwnerRef = useRef(false);
  const { isRendered, isClosing } = useAnimatedPresence(isOpen, 130);
  const generatedTitleId = useId();
  const titleId = title ? `${generatedTitleId}-title` : undefined;

  const hasTitle = Boolean(title);
  const hasFooter = Boolean(footer);

  // Smooth resize logic
  useEffect(() => {
    if (!isOpen) {
      if (modalRef.current) {
        modalRef.current.style.height = '';
      }
      return;
    }

    let cachedPaddingTotal: number | null = null;
    let lastTotalHeight: number | null = null;
    let rafId: number | null = null;

    const measureTotalHeight = (): number | null => {
      if (!modalRef.current) return null;

      // Use offsetHeight so entrance scale transform does not skew the measured height.
      const headerH = (hasTitle && headerRef.current?.offsetHeight) || 0;
      const footerH = (hasFooter && footerRef.current?.offsetHeight) || 0;
      const bodyContentH = bodyContentRef.current?.offsetHeight || 0;

      if (cachedPaddingTotal === null && bodyContentRef.current?.parentElement) {
        const style = window.getComputedStyle(bodyContentRef.current.parentElement);
        cachedPaddingTotal =
          (parseFloat(style.paddingTop) || 0) + (parseFloat(style.paddingBottom) || 0);
      }

      const paddingTotal = cachedPaddingTotal || 0;
      // Add 2px for the top and bottom borders of .shared-modal-shell
      return Math.ceil(headerH + footerH + bodyContentH + paddingTotal + 2);
    };

    const applyHeight = (disableTransition: boolean) => {
      const modalEl = modalRef.current;
      if (!modalEl) return;

      const totalHeight = measureTotalHeight();
      if (totalHeight === null || totalHeight === lastTotalHeight) {
        return;
      }
      lastTotalHeight = totalHeight;

      if (disableTransition) {
        modalEl.style.transition = 'none';
        modalEl.style.height = `${totalHeight}px`;
        // Force reflow so the initial height applies without transition
        void modalEl.offsetHeight;
        modalEl.style.transition = '';
      } else {
        modalEl.style.height = `${totalHeight}px`;
      }
    };

    const scheduleHeightUpdate = () => {
      if (rafId !== null) {
        cancelAnimationFrame(rafId);
      }
      rafId = requestAnimationFrame(() => {
        rafId = null;
        applyHeight(false);
      });
    };

    // Measure synchronously outside the ResizeObserver callback to avoid
    // "ResizeObserver loop completed with undelivered notifications."
    applyHeight(true);

    const observer = new ResizeObserver(scheduleHeightUpdate);

    if (hasTitle && headerRef.current) observer.observe(headerRef.current);
    if (bodyContentRef.current) observer.observe(bodyContentRef.current);
    if (hasFooter && footerRef.current) observer.observe(footerRef.current);

    return () => {
      observer.disconnect();
      if (rafId !== null) {
        cancelAnimationFrame(rafId);
      }
    };
  }, [isOpen, hasTitle, hasFooter]);

  // Focus trap and focus restoration
  useEffect(() => {
    if (isOpen) {
      // Save current active element to restore focus later
      previousFocusRef.current = document.activeElement as HTMLElement;

      let focusTimer: ReturnType<typeof setTimeout> | null = null;

      if (autoFocus) {
        focusTimer = setTimeout(() => {
          if (initialFocusRef?.current) {
            initialFocusRef.current.focus();
            return;
          }

          if (!modalRef.current) return;
          if (
            document.activeElement instanceof HTMLElement &&
            modalRef.current.contains(document.activeElement) &&
            document.activeElement !== modalRef.current
          ) {
            return;
          }
          const focusable = getFocusableElements(modalRef.current);
          const preferredTarget =
            focusable.find((el) => !el.classList.contains('shared-modal-close-btn')) ??
            modalRef.current;
          preferredTarget.focus();
        }, 50);
      }

      return () => {
        if (focusTimer) clearTimeout(focusTimer);
        if (previousFocusRef.current) {
          previousFocusRef.current.focus();
          previousFocusRef.current = null;
        }
      };
    }
  }, [isOpen, autoFocus, initialFocusRef]);

  // Keyboard events (Esc key and Focus Trap Tab key)
  useEscapeKey(
    (event) => {
      event.preventDefault();
      event.stopImmediatePropagation();
      onClose();
    },
    {
      enabled: isOpen && closeOnEsc,
      checkTopMost: true,
      containerRef: modalRef,
    }
  );

  useEffect(() => {
    if (!isOpen) return;

    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented) return;

      const isTopMost = isTopMostModal(modalRef.current);

      // 2. Tab Key Focus Trap
      if (event.key === 'Tab') {
        if (!isTopMost || !modalRef.current) return;

        const focusable = getFocusableElements(modalRef.current);
        if (focusable.length === 0) return;

        const first = focusable[0];
        const last = focusable[focusable.length - 1];

        const isFocusInside = modalRef.current.contains(document.activeElement);

        if (!isFocusInside) {
          event.preventDefault();
          first.focus();
        } else if (event.shiftKey && document.activeElement === first) {
          event.preventDefault();
          last.focus();
        } else if (!event.shiftKey && document.activeElement === last) {
          event.preventDefault();
          first.focus();
        }
      }
    };

    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  }, [isOpen]);

  useLayoutEffect(() => {
    if (!isOpen) return undefined;
    return () => {
      wasBackdropOwnerRef.current = Boolean(
        overlayRef.current?.hasAttribute(MODAL_BACKDROP_OWNER_ATTR)
      );
    };
  }, [isOpen]);

  useModalBackdropOwner(overlayRef, isOpen);

  if (!isRendered) return null;

  const isClosingBackdrop = isClosing && wasBackdropOwnerRef.current;

  const handleOverlayClick = () => {
    if (isOpen && closeOnOverlayClick) {
      onClose();
    }
  };

  const combinedShellStyle: React.CSSProperties = {
    ...shellStyle,
  };

  return (
    <ModalPortal>
      <div
        ref={overlayRef}
        className={joinClassNames('shared-modal-overlay', overlayClassName)}
        style={overlayStyle}
        data-modal-layer="shared-modal"
        data-closing={isClosing ? 'true' : undefined}
        data-closing-backdrop={isClosingBackdrop ? 'true' : undefined}
        aria-hidden={isClosing ? 'true' : undefined}
        onClick={handleOverlayClick}
      >
        <ModalDragStrip
          shellRef={modalRef}
          onBackdropClick={isOpen && closeOnOverlayClick ? onClose : undefined}
          stopClickPropagation
        />
        <div
          ref={modalRef}
          className={joinClassNames(`shared-modal-shell shared-modal-${size}`, className)}
          style={combinedShellStyle}
          data-closing={isClosing ? 'true' : undefined}
          onClick={(e) => e.stopPropagation()}
          role={role}
          aria-modal="true"
          aria-labelledby={titleId}
          tabIndex={-1}
        >
          {/* Header */}
          <div className="shared-modal-header" ref={headerRef}>
            {title &&
              (typeof title === 'string' ? (
                <h3 className="shared-modal-title" id={titleId}>
                  {title}
                </h3>
              ) : (
                <div className="shared-modal-title" id={titleId}>
                  {title}
                </div>
              ))}
            {!hideCloseButton && (
              <IconButton
                tier="ghost"
                size="md"
                className="shared-modal-close-btn"
                icon={<X size={18} />}
                onClick={onClose}
                aria-label={t('common.close', { defaultValue: 'Close' })}
                tooltipPos="bottom-left"
              />
            )}
          </div>

          {/* Body */}
          <div className="shared-modal-body" style={bodyStyle}>
            <div ref={bodyContentRef}>{children}</div>
          </div>

          {/* Footer */}
          {footer && (
            <div className="shared-modal-footer" ref={footerRef}>
              {footer}
            </div>
          )}
        </div>
      </div>
    </ModalPortal>
  );
}
