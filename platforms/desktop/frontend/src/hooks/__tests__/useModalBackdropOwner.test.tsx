import { render } from '@testing-library/react';
import { StrictMode, useRef } from 'react';
import { describe, expect, it } from 'vitest';
import { parseZIndex } from '../../utils/focusUtils';
import {
  MODAL_BACKDROP_OWNER_ATTR,
  MODAL_CLOSING_BACKDROP_ATTR,
  useModalBackdropOwner,
} from '../useModalBackdropOwner';

interface TestOverlayProps {
  id: string;
  isOpen?: boolean;
  className?: string;
  zIndex?: React.CSSProperties['zIndex'];
  hidden?: boolean;
  ariaHidden?: boolean;
  inert?: boolean;
}

function TestOverlay({
  id,
  isOpen = true,
  className = 'shared-modal-overlay',
  zIndex,
  hidden,
  ariaHidden,
  inert,
}: TestOverlayProps) {
  const overlayRef = useRef<HTMLDivElement>(null);
  useModalBackdropOwner(overlayRef, isOpen);

  return (
    <div hidden={hidden} aria-hidden={ariaHidden ? 'true' : undefined} inert={inert || undefined}>
      <div
        ref={overlayRef}
        data-testid={id}
        className={className}
        style={zIndex !== undefined ? { zIndex } : undefined}
      />
    </div>
  );
}

describe('useModalBackdropOwner', () => {
  it('assigns ownership to a single open overlay and removes it on unmount', () => {
    const { getByTestId, unmount } = render(<TestOverlay id="single" />);
    const overlay = getByTestId('single');

    expect(overlay.getAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe('true');

    unmount();
    expect(overlay.hasAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe(false);
  });

  it('hands ownership to the later overlay within the same z-index tier', () => {
    const { getByTestId, rerender } = render(
      <>
        <TestOverlay id="first" className="shared-modal-overlay" />
        <TestOverlay id="second" className="shared-modal-overlay" isOpen={false} />
      </>
    );

    const first = getByTestId('first');
    const second = getByTestId('second');
    expect(first.getAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe('true');
    expect(second.hasAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe(false);

    rerender(
      <>
        <TestOverlay id="first" className="shared-modal-overlay" />
        <TestOverlay id="second" className="shared-modal-overlay" isOpen />
      </>
    );

    expect(first.hasAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe(false);
    expect(second.getAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe('true');
  });

  it('prefers higher z-index even when rendered earlier in DOM', () => {
    const { getByTestId } = render(
      <>
        <TestOverlay id="global-dialog" className="shared-modal-overlay" zIndex={2200} />
        <TestOverlay id="normal-modal" className="shared-modal-overlay" />
      </>
    );

    expect(getByTestId('global-dialog').getAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe('true');
    expect(getByTestId('normal-modal').hasAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe(false);
  });

  it('resolves CSS custom property z-index tokens and puts ErrorDialog above GlobalDialog', () => {
    const { getByTestId } = render(
      <>
        <TestOverlay
          id="error-dialog"
          className="settings-overlay"
          zIndex="var(--z-dialog-error)"
        />
        <TestOverlay id="global-dialog" className="shared-modal-overlay" zIndex="var(--z-dialog)" />
      </>
    );

    expect(getByTestId('error-dialog').getAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe('true');
    expect(getByTestId('global-dialog').hasAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe(false);
  });

  it('handles StrictMode double-mount and repeated isOpen toggling', () => {
    const { getByTestId, rerender } = render(
      <StrictMode>
        <TestOverlay id="base" className="settings-overlay" isOpen />
        <TestOverlay id="child" className="shared-modal-overlay" isOpen />
      </StrictMode>
    );

    expect(getByTestId('child').getAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe('true');
    expect(getByTestId('base').hasAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe(false);

    rerender(
      <StrictMode>
        <TestOverlay id="base" className="settings-overlay" isOpen />
        <TestOverlay id="child" className="shared-modal-overlay" isOpen={false} />
      </StrictMode>
    );

    expect(getByTestId('base').getAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe('true');
    expect(getByTestId('child').hasAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe(false);

    rerender(
      <StrictMode>
        <TestOverlay id="base" className="settings-overlay" isOpen />
        <TestOverlay id="child" className="shared-modal-overlay" isOpen />
      </StrictMode>
    );

    expect(getByTestId('child').getAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe('true');
    expect(getByTestId('base').hasAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe(false);
  });

  it('parses valid integer and var() z-index values strictly', () => {
    expect(parseZIndex('2200')).toBe(2200);
    expect(parseZIndex('-1')).toBe(-1);
    expect(parseZIndex('var( --z-dialog-error )')).toBe(2250);
    expect(parseZIndex('var(--z-unknown, 2150)')).toBe(2150);
    expect(parseZIndex('auto')).toBeNull();
    expect(parseZIndex('2200px')).toBeNull();
    expect(parseZIndex('calc(1000 + 1)')).toBeNull();
  });

  it('restores ownership to the next topmost overlay when the top closes', () => {
    const { getByTestId, rerender } = render(
      <>
        <TestOverlay id="settings" className="settings-overlay" />
        <TestOverlay id="panel" className="panel-modal-overlay" isOpen />
        <TestOverlay id="modal" className="shared-modal-overlay" isOpen />
      </>
    );

    const settings = getByTestId('settings');
    const panel = getByTestId('panel');
    const modal = getByTestId('modal');

    expect(modal.getAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe('true');
    expect(panel.hasAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe(false);
    expect(settings.hasAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe(false);

    rerender(
      <>
        <TestOverlay id="settings" className="settings-overlay" />
        <TestOverlay id="panel" className="panel-modal-overlay" isOpen />
        <TestOverlay id="modal" className="shared-modal-overlay" isOpen={false} />
      </>
    );

    expect(panel.getAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe('true');
    expect(settings.hasAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe(false);
    expect(modal.hasAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe(false);
  });

  it('ignores overlays inside hidden, aria-hidden, or inert subtrees', () => {
    const { getByTestId } = render(
      <>
        <TestOverlay id="visible" className="settings-overlay" />
        <TestOverlay id="hidden" className="shared-modal-overlay" hidden />
        <TestOverlay id="aria-hidden" className="shared-modal-overlay" ariaHidden />
        <TestOverlay id="inert" className="shared-modal-overlay" inert />
      </>
    );

    expect(getByTestId('visible').getAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe('true');
    expect(getByTestId('hidden').hasAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe(false);
    expect(getByTestId('aria-hidden').hasAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe(false);
    expect(getByTestId('inert').hasAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe(false);
  });

  it('sets data-closing-backdrop only when the last active owner exits', () => {
    const { getByTestId, rerender } = render(
      <>
        <TestOverlay id="base" className="panel-modal-overlay" isOpen />
        <TestOverlay id="top" className="shared-modal-overlay" isOpen />
      </>
    );

    const base = getByTestId('base');
    const top = getByTestId('top');

    // Closing top while base stays open must NOT paint closing backdrop on top
    rerender(
      <>
        <TestOverlay id="base" className="panel-modal-overlay" isOpen />
        <TestOverlay id="top" className="shared-modal-overlay" isOpen={false} />
      </>
    );
    expect(base.getAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe('true');
    expect(top.hasAttribute(MODAL_CLOSING_BACKDROP_ATTR)).toBe(false);

    // Closing base (last active owner) sets data-closing-backdrop so its scrim fades out
    rerender(
      <>
        <TestOverlay id="base" className="panel-modal-overlay" isOpen={false} />
        <TestOverlay id="top" className="shared-modal-overlay" isOpen={false} />
      </>
    );
    expect(base.hasAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe(false);
    expect(base.getAttribute(MODAL_CLOSING_BACKDROP_ATTR)).toBe('true');

    // Reopening base clears data-closing-backdrop
    rerender(
      <>
        <TestOverlay id="base" className="panel-modal-overlay" isOpen />
        <TestOverlay id="top" className="shared-modal-overlay" isOpen={false} />
      </>
    );
    expect(base.hasAttribute(MODAL_CLOSING_BACKDROP_ATTR)).toBe(false);
    expect(base.getAttribute(MODAL_BACKDROP_OWNER_ATTR)).toBe('true');
  });
});
