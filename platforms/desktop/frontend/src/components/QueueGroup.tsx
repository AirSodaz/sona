import type React from 'react';
import { useEffect, useState } from 'react';
import { useAnimatedPresence } from '../hooks/useAnimatedPresence';
import { ChevronRightIcon } from './Icons';
export interface QueueGroupProps {
  title: string;
  count: number;
  statusVariant?: 'processing' | 'pending' | 'complete' | 'failed' | 'emby';
  defaultExpanded?: boolean;
  action?: React.ReactNode;
  icon?: React.ReactNode;
  children: React.ReactNode;
}

/**
 * Collapsible section grouping queue items by processing status.
 */
export function QueueGroup({
  title,
  count,
  statusVariant = 'pending',
  defaultExpanded = true,
  action,
  icon,
  children,
}: QueueGroupProps): React.JSX.Element | null {
  const [isExpanded, setIsExpanded] = useState(defaultExpanded);
  const [hasUserToggled, setHasUserToggled] = useState(false);
  const { isRendered: isContentRendered, isClosing: isContentClosing } = useAnimatedPresence(
    isExpanded,
    180
  );

  useEffect(() => {
    if (!hasUserToggled) {
      setIsExpanded(defaultExpanded);
    }
  }, [defaultExpanded, hasUserToggled]);

  if (count === 0) return null;

  return (
    <div className={`queue-group queue-group-${statusVariant}`} role="group" aria-label={title}>
      <div className="queue-group-header">
        <button
          type="button"
          className="queue-group-expand-btn"
          onClick={() => {
            setHasUserToggled(true);
            setIsExpanded((prev) => !prev);
          }}
          aria-expanded={isExpanded}
        >
          <span
            className={`queue-group-chevron${isExpanded ? ' is-expanded' : ''}`}
            aria-hidden="true"
          >
            <ChevronRightIcon width={12} height={12} />
          </span>
          {icon && (
            <span
              className="queue-group-icon"
              aria-hidden="true"
              style={{ display: 'inline-flex', alignItems: 'center' }}
            >
              {icon}
            </span>
          )}
          <span className="queue-group-title">{title}</span>
          <span className="queue-group-badge">{count}</span>
        </button>

        {action && <div className="queue-group-action">{action}</div>}
      </div>

      {isContentRendered ? (
        <div
          className="sona-collapsible"
          data-open={isExpanded && !isContentClosing ? 'true' : 'false'}
          aria-hidden={isContentClosing || undefined}
          inert={isContentClosing || undefined}
        >
          <div className="sona-collapsible-inner">
            <div className="queue-group-items">{children}</div>
          </div>
        </div>
      ) : null}
    </div>
  );
}
