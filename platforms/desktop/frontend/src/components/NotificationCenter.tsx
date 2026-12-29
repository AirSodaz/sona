import { Bell } from 'lucide-react';
import type React from 'react';
import { useEffect, useId, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { useAnimatedPresence } from '../hooks/useAnimatedPresence';
import { useEscapeKey } from '../hooks/useEscapeKey';
import { getBadgeLabel, useNotificationEntries } from '../hooks/useNotificationEntries';
import { useNotificationPanelStore } from '../stores/notificationPanelStore';
import type { SettingsTab } from '../types/settings';
import { NotificationPanel } from './NotificationPanel';
import { Button } from './ui/Button';

interface NotificationCenterProps {
  onOpenRecoveryCenter: () => void;
  onOpenAutomationSettings: () => void;
  onOpenSettingsTab?: (tab: SettingsTab) => void;
  onOpenModelSettings?: () => void;
  onOpenDiagnostics?: () => void;
}

export function NotificationCenter({
  onOpenRecoveryCenter,
  onOpenAutomationSettings,
  onOpenSettingsTab,
  onOpenModelSettings,
  onOpenDiagnostics,
}: NotificationCenterProps): React.JSX.Element {
  const { t } = useTranslation();
  const containerRef = useRef<HTMLDivElement>(null);
  const panelId = useId();

  const isOpen = useNotificationPanelStore((state) => state.isOpen);
  const { isRendered: isPanelRendered, isClosing: isPanelClosing } = useAnimatedPresence(
    isOpen,
    110
  );
  const focusEntryId = useNotificationPanelStore((state) => state.focusEntryId);
  const toggle = useNotificationPanelStore((state) => state.toggle);
  const close = useNotificationPanelStore((state) => state.close);

  const { entries, grouped, badgeCount, succeededCount, totalClearableCount, handleClear } =
    useNotificationEntries({
      onOpenRecoveryCenter,
      onOpenAutomationSettings,
      onOpenSettingsTab,
      onOpenModelSettings,
      onOpenDiagnostics,
      closePanel: close,
      isPanelOpen: isOpen,
    });

  // Close on outside click
  useEffect(() => {
    if (!isOpen) {
      return undefined;
    }

    const handleMouseDown = (event: MouseEvent) => {
      if (!containerRef.current?.contains(event.target as Node)) {
        close();
      }
    };

    document.addEventListener('mousedown', handleMouseDown);
    return () => {
      document.removeEventListener('mousedown', handleMouseDown);
    };
  }, [isOpen, close]);

  // Close on Escape
  useEscapeKey(
    () => {
      close();
    },
    {
      enabled: isOpen,
      checkTopMost: true,
      containerRef,
    }
  );

  return (
    <div className="notification-center" ref={containerRef}>
      <Button
        tier="ghost"
        size="md"
        className="btn-icon notification-center-trigger"
        onClick={toggle}
        tooltip={t('header.notifications')}
        tooltipPos="bottom-left"
        aria-label={t('header.notifications')}
        aria-haspopup="dialog"
        aria-expanded={isOpen}
        aria-controls={panelId}
      >
        <Bell size={18} />
        {badgeCount > 0 ? (
          <span
            key={getBadgeLabel(badgeCount)}
            className="notification-center-trigger-badge"
            aria-hidden="true"
          >
            {getBadgeLabel(badgeCount)}
          </span>
        ) : null}
      </Button>

      {isPanelRendered ? (
        <NotificationPanel
          panelId={panelId}
          grouped={grouped}
          hasEntries={entries.length > 0}
          succeededCount={succeededCount}
          totalClearableCount={totalClearableCount}
          focusEntryId={focusEntryId}
          onClear={handleClear}
          isClosing={isPanelClosing}
        />
      ) : null}
    </div>
  );
}
