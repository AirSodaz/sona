import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { useDialogStore } from '../../stores/dialogStore';
import { useErrorDialogStore } from '../../stores/errorDialogStore';
import { ErrorDialog } from '../ErrorDialog';
import { GlobalDialog } from '../GlobalDialog';

vi.mock('react-i18next', async (importOriginal) => {
  const actual = await importOriginal<typeof import('react-i18next')>();

  return {
    ...actual,
    useTranslation: () => ({
      t: (key: string, options?: Record<string, unknown>) => String(options?.defaultValue ?? key),
    }),
  };
});

describe('ErrorDialog', () => {
  beforeEach(() => {
    useDialogStore.setState({
      isOpen: false,
      options: null,
      resolveRef: null,
    });
    useErrorDialogStore.setState({
      isOpen: false,
      options: null,
      resolveRef: null,
    });
  });

  it('renders details and closes with Escape', async () => {
    const resolveRef = vi.fn();
    useErrorDialogStore.setState({
      isOpen: true,
      options: {
        title: 'Error',
        message: 'Update failed.',
        details: 'network timeout',
        primaryLabel: 'OK',
        hasPrimaryAction: false,
      },
      resolveRef,
    });

    render(<ErrorDialog />);

    const alertDialog = screen.getByRole('alertdialog');
    expect(alertDialog.parentElement?.getAttribute('data-modal-backdrop-owner')).toBe('true');
    screen.getByText('Update failed.');
    screen.getByText('network timeout');

    fireEvent.keyDown(window, { key: 'Escape' });

    expect(useErrorDialogStore.getState().isOpen).toBe(false);
  });

  it('focuses cancel first for actionable errors', async () => {
    useErrorDialogStore.setState({
      isOpen: true,
      options: {
        title: 'Error',
        message: 'Update failed.',
        details: 'network timeout',
        primaryLabel: 'Download Manually',
        cancelLabel: 'Cancel',
        hasPrimaryAction: true,
      },
      resolveRef: vi.fn(),
    });

    render(<ErrorDialog />);

    await waitFor(() =>
      expect((document.activeElement as HTMLElement | null)?.textContent).toBe('Cancel')
    );
  });

  it('resolves the primary action for actionable errors', () => {
    useErrorDialogStore.setState({
      isOpen: true,
      options: {
        title: 'Error',
        message: 'Update failed.',
        details: 'network timeout',
        primaryLabel: 'Download Manually',
        cancelLabel: 'Cancel',
        hasPrimaryAction: true,
      },
      resolveRef: vi.fn(),
    });

    render(<ErrorDialog />);

    fireEvent.click(screen.getByText('Download Manually'));

    expect(useErrorDialogStore.getState().isOpen).toBe(false);
  });

  it('closes ErrorDialog instead of GlobalDialog on Escape when both are open', () => {
    useDialogStore.setState({
      isOpen: true,
      options: {
        message: 'Confirm action',
        type: 'alert',
      },
      resolveRef: vi.fn(),
    });
    useErrorDialogStore.setState({
      isOpen: true,
      options: {
        title: 'Error',
        message: 'Operation failed.',
        primaryLabel: 'OK',
        hasPrimaryAction: false,
      },
      resolveRef: vi.fn(),
    });

    render(
      <>
        <ErrorDialog />
        <GlobalDialog />
      </>
    );

    const [errorDialog, globalDialog] = screen.getAllByRole('alertdialog');
    expect(errorDialog.parentElement?.getAttribute('data-modal-backdrop-owner')).toBe('true');
    expect(globalDialog.parentElement?.hasAttribute('data-modal-backdrop-owner')).toBe(false);

    fireEvent.keyDown(window, { key: 'Escape' });

    expect(useErrorDialogStore.getState().isOpen).toBe(false);
    expect(useDialogStore.getState().isOpen).toBe(true);
    expect(globalDialog.parentElement?.getAttribute('data-modal-backdrop-owner')).toBe('true');
  });
});
