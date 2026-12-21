import { SparklesIcon } from '../../components/Icons';
import type { NotificationEntry } from '../../types/notification';
import type { TaskCenterActionRegistry } from '../useTaskLedgerActions';
import { NOTIFICATION_PINNED_RANK, type TFunction } from './adapterUtils';

/**
 * Produces the "Complete Setup" onboarding reminder entry when the user hasn't
 * finished the first-run wizard and the reminder hasn't been dismissed.
 */
export function adaptOnboardingEntry(
  isOnboardingOpen: boolean,
  shouldShow: boolean,
  t: TFunction,
  actionRegistry: TaskCenterActionRegistry
): NotificationEntry | null {
  if (isOnboardingOpen || !shouldShow) {
    return null;
  }

  const registryActions = actionRegistry.getOnboardingReminderActions();

  return {
    id: 'onboarding',
    source: 'onboarding',
    priority: 'action',
    tone: 'accent',
    icon: <SparklesIcon />,
    title: t('first_run.banner.title'),
    body: t('first_run.banner.body'),
    timestamp: 0,
    pinnedRank: NOTIFICATION_PINNED_RANK.ONBOARDING,
    actions: registryActions.row,
    closeAction: registryActions.close,
    itemClassName: 'notification-center-item-onboarding',
  };
}
