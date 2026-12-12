import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import type { TFunction } from 'i18next';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createReactI18nextMock } from '../../__tests__/testUtils/i18n';
import { useDialogStore } from '../../stores/dialogStore';
import type { BatchQueueItem } from '../../types/batchQueue';
import { QueueItem } from '../QueueItem';

vi.mock('react-i18next', () => createReactI18nextMock());

describe('QueueItem', () => {
  const defaultT = (key: string, options?: any) => {
    if (key === 'batch.cancel_confirm_message') {
      return `Stop ${options?.filename} (${options?.progress}%)?`;
    }
    if (key === 'common.delete_item' && options?.item) {
      return `Delete ${options.item}`;
    }
    return key;
  };
  const createItem = (overrides?: Partial<BatchQueueItem>): BatchQueueItem => ({
    id: 'item-1',
    filename: 'audio.mp3',
    filePath: '/path/audio.mp3',
    status: 'pending',
    progress: 0,
    segments: [],
    projectId: null,
    ...overrides,
  });

  beforeEach(() => {
    vi.clearAllMocks();
    useDialogStore.setState({
      isOpen: false,
      options: null,
      resolveRef: null,
    });
  });

  it('removes non-processing item immediately without confirmation', () => {
    const onRemove = vi.fn();
    const confirmSpy = vi.spyOn(useDialogStore.getState(), 'confirm');
    const item = createItem({ status: 'pending' });

    render(
      <QueueItem
        item={item}
        isActive={false}
        onActivate={vi.fn()}
        onRemove={onRemove}
        t={defaultT as any}
      />
    );

    const removeBtn = screen.getByRole('button', { name: 'Delete audio.mp3' });
    fireEvent.click(removeBtn);

    expect(confirmSpy).not.toHaveBeenCalled();
    expect(onRemove).toHaveBeenCalledWith('item-1');
  });

  it('prompts confirmation when removing a processing item and aborts if declined', async () => {
    const onRemove = vi.fn();
    const confirmSpy = vi.spyOn(useDialogStore.getState(), 'confirm').mockResolvedValue(false);
    const item = createItem({
      status: 'processing',
      progress: 68.4,
    });

    render(
      <QueueItem
        item={item}
        isActive={false}
        onActivate={vi.fn()}
        onRemove={onRemove}
        t={defaultT as any}
      />
    );

    const removeBtn = screen.getByRole('button', { name: 'Delete audio.mp3' });
    fireEvent.click(removeBtn);

    expect(confirmSpy).toHaveBeenCalledWith(
      'Stop audio.mp3 (68%)?',
      expect.objectContaining({
        title: 'batch.cancel_confirm_title',
        variant: 'warning',
        confirmLabel: 'batch.stop_transcription',
        cancelLabel: 'batch.continue_transcribing',
      })
    );
    expect(onRemove).not.toHaveBeenCalled();
  });

  it('prompts confirmation when removing a processing item and proceeds if confirmed', async () => {
    const onRemove = vi.fn();
    const confirmSpy = vi.spyOn(useDialogStore.getState(), 'confirm').mockResolvedValue(true);
    const item = createItem({
      status: 'processing',
      progress: 25,
    });

    render(
      <QueueItem
        item={item}
        isActive={false}
        onActivate={vi.fn()}
        onRemove={onRemove}
        t={defaultT as any}
      />
    );

    const removeBtn = screen.getByRole('button', { name: 'Delete audio.mp3' });
    fireEvent.click(removeBtn);

    expect(confirmSpy).toHaveBeenCalled();
    await waitFor(() => {
      expect(onRemove).toHaveBeenCalledWith('item-1');
    });
  });

  it('calls onActivate when clicking the item', () => {
    const onActivate = vi.fn();
    const item = createItem({ status: 'complete' });

    render(
      <QueueItem
        item={item}
        isActive={false}
        onActivate={onActivate}
        onRemove={vi.fn()}
        t={defaultT as any}
      />
    );

    fireEvent.click(screen.getByRole('listitem'));
    expect(onActivate).toHaveBeenCalledWith('item-1');
  });

  it('calls onRetry when clicking retry button on failed item', () => {
    const onRetry = vi.fn();
    const item = createItem({ status: 'error', errorMessage: 'Network timeout' });

    render(
      <QueueItem
        item={item}
        isActive={false}
        onActivate={vi.fn()}
        onRemove={vi.fn()}
        onRetry={onRetry}
        t={defaultT as any}
      />
    );
    const retryBtn = screen.getByRole('button', { name: 'batch.retry' });
    fireEvent.focus(retryBtn);
    expect(screen.getByRole('tooltip').textContent).toBe('batch.retry');
    expect(retryBtn.querySelector('.queue-item-retry-text')).toBeNull();
    fireEvent.click(retryBtn);
    expect(onRetry).toHaveBeenCalledWith('item-1');
  });
  it('renders transcode failed summary and project-unified tooltip for video format error', () => {
    const rawError =
      'Failed to decode audio file clip.mp4: built-in decoder cannot process this file and FFmpeg is not installed. Please install FFmpeg or use a supported format.';
    const item = createItem({
      status: 'error',
      filename: 'clip.mp4',
      errorMessage: rawError,
    });

    render(
      <QueueItem
        item={item}
        isActive={false}
        onActivate={vi.fn()}
        onRemove={vi.fn()}
        t={defaultT as any}
      />
    );

    expect(screen.getByText('batch.transcode_failed')).toBeDefined();
    const errorEl = screen
      .getByText('batch.transcode_failed')
      .closest('.queue-item-error') as HTMLElement;
    expect(errorEl).not.toBeNull();
    expect(errorEl.getAttribute('tabindex')).toBe('0');
    expect(errorEl.getAttribute('role')).toBe('note');
    expect(errorEl.getAttribute('aria-label')).toBe(rawError);
    expect(errorEl.getAttribute('title')).toBeNull();
    fireEvent.focus(errorEl);
    expect(screen.getByRole('tooltip').textContent).toBe(rawError);
    expect(screen.getByRole('tooltip').getAttribute('data-placement')).toBe('bottom');
    expect(screen.queryByText('batch.suggest_ffmpeg')).toBeNull();
  });
  it('renders raw error and project-unified tooltip when failed item has a decode/transcode error', () => {
    const item = createItem({
      status: 'error',
      filename: 'audio.wav',
      errorMessage: 'Audio decode error: corrupted stream',
    });

    render(
      <QueueItem
        item={item}
        isActive={false}
        onActivate={vi.fn()}
        onRemove={vi.fn()}
        t={defaultT as any}
      />
    );

    expect(screen.getByText('Audio decode error: corrupted stream')).toBeDefined();
    const errorEl = screen
      .getByText('Audio decode error: corrupted stream')
      .closest('.queue-item-error') as HTMLElement;
    fireEvent.focus(errorEl);
    expect(screen.getByRole('tooltip').textContent).toBe('Audio decode error: corrupted stream');
    expect(screen.getByRole('tooltip').getAttribute('data-placement')).toBe('bottom');
    expect(screen.queryByText('batch.suggest_ffmpeg')).toBeNull();
  });
  it('renders raw error and project-unified tooltip when error is unrelated', () => {
    const item = createItem({
      status: 'error',
      filename: 'audio.wav',
      errorMessage: 'Network timeout',
    });

    render(
      <QueueItem
        item={item}
        isActive={false}
        onActivate={vi.fn()}
        onRemove={vi.fn()}
        t={defaultT as any}
      />
    );

    expect(screen.getByText('Network timeout')).toBeDefined();
    const errorEl = screen.getByText('Network timeout').closest('.queue-item-error') as HTMLElement;
    fireEvent.focus(errorEl);
    expect(screen.getByRole('tooltip').textContent).toBe('Network timeout');
    expect(screen.getByRole('tooltip').getAttribute('data-placement')).toBe('bottom');
    expect(screen.queryByText('batch.suggest_ffmpeg')).toBeNull();
  });

  it('renders both Emby and Network Stream badges for Emby item', () => {
    const item = createItem({
      sourceType: 'url_stream',
      streamUrl: 'http://localhost:8096/Videos/123/stream',
      embyContext: {
        serverId: 'srv-1',
        serverUrl: 'http://localhost:8096',
        itemId: '123',
        itemName: 'Emby Ep 1',
        audioStreamIndex: 1,
        subtitleMode: 'bilingual',
        targetLanguage: 'zh-CN',
      },
    });

    render(
      <QueueItem
        item={item}
        isActive={false}
        onActivate={vi.fn()}
        onRemove={vi.fn()}
        t={defaultT as unknown as TFunction}
      />
    );

    expect(screen.getByText('Emby')).toBeDefined();
    expect(screen.getByText('batch.stream_badge')).toBeDefined();
  });

  it('suppresses finish and save button for Emby items during processing', () => {
    const item = createItem({
      status: 'processing',
      sourceType: 'url_stream',
      activeInstanceId: 'inst-1',
      embyContext: {
        serverId: 'srv-1',
        serverUrl: 'http://localhost:8096',
        itemId: '123',
        itemName: 'Emby Ep 1',
        audioStreamIndex: 1,
        subtitleMode: 'bilingual',
        targetLanguage: 'zh-CN',
      },
    });

    const { container } = render(
      <QueueItem
        item={item}
        isActive={false}
        onActivate={vi.fn()}
        onRemove={vi.fn()}
        t={defaultT as unknown as TFunction}
      />
    );

    expect(container.querySelector('.queue-item-finish-save')).toBeNull();
  });

  it('renders pulling audio indicator when Emby item is processing without filePath', () => {
    const item = createItem({
      status: 'processing',
      filePath: '',
      embyContext: {
        serverId: 'srv-1',
        serverUrl: 'http://localhost:8096',
        itemId: '123',
        itemName: 'Emby Ep 1',
        audioStreamIndex: 1,
        subtitleMode: 'bilingual',
        targetLanguage: 'zh-CN',
      },
    });

    render(
      <QueueItem
        item={item}
        isActive={false}
        onActivate={vi.fn()}
        onRemove={vi.fn()}
        t={defaultT as unknown as TFunction}
      />
    );
    const pullingEl = screen.getByText('emby.pulling_audio');
    expect(pullingEl).toBeDefined();
    expect(pullingEl.style.whiteSpace).toBe('nowrap');
    expect(pullingEl.style.flexShrink).toBe('0');
  });

  it('renders upload failed error and retry upload tooltip when errorStage is upload', () => {
    const item = createItem({
      status: 'error',
      errorStage: 'upload',
      errorMessage: 'Network timeout during Emby upload',
      embyContext: {
        serverId: 'srv-1',
        serverUrl: 'http://localhost:8096',
        itemId: '123',
        itemName: 'Emby Ep 1',
        audioStreamIndex: 1,
        subtitleMode: 'bilingual',
        targetLanguage: 'zh-CN',
      },
    });

    render(
      <QueueItem
        item={item}
        isActive={false}
        onActivate={vi.fn()}
        onRemove={vi.fn()}
        onRetry={vi.fn()}
        t={defaultT as unknown as TFunction}
      />
    );

    expect(screen.getByText('batch.media_server_upload_failed')).toBeDefined();
    const retryBtn = screen.getByRole('button', { name: 'batch.retry_upload_only' });
    fireEvent.focus(retryBtn);
    expect(screen.getByRole('tooltip').textContent).toBe('batch.retry_upload_only');
  });

  it('calls onRetry with item id when clicking retry_upload_only button on item with upload errorStage', () => {
    const onRetry = vi.fn();
    const item = createItem({
      id: '123',
      status: 'error',
      errorStage: 'upload',
      errorMessage: 'Network timeout during Emby upload',
      embyContext: {
        serverId: 'srv-1',
        serverUrl: 'http://localhost:8096',
        itemId: 'emby-123',
        itemName: 'Emby Ep 1',
        audioStreamIndex: 1,
        subtitleMode: 'bilingual',
        targetLanguage: 'zh-CN',
      },
    });

    render(
      <QueueItem
        item={item}
        isActive={false}
        onActivate={vi.fn()}
        onRemove={vi.fn()}
        onRetry={onRetry}
        t={defaultT as unknown as TFunction}
      />
    );

    const retryBtn = screen.getByRole('button', { name: 'batch.retry_upload_only' });
    fireEvent.click(retryBtn);

    expect(onRetry).toHaveBeenCalledWith('123');
  });

  it('renders progress percentage for streamed Emby items instead of pulling audio message', () => {
    const item = createItem({
      status: 'processing',
      progress: 42,
      filePath: '',
      sourceType: 'url_stream',
      streamUrl: 'http://localhost:8096/Videos/item-1/stream.mkv?api_key=secret-token-123',
      embyContext: {
        serverId: 'srv-1',
        serverUrl: 'http://localhost:8096',
        itemId: 'item-1',
        itemName: 'Streamed Movie',
        audioStreamIndex: 1,
        subtitleMode: 'pure_translation',
        targetLanguage: 'zh-CN',
      },
    });

    render(
      <QueueItem
        item={item}
        isActive={false}
        onActivate={vi.fn()}
        onRemove={vi.fn()}
        t={defaultT as unknown as TFunction}
      />
    );

    expect(screen.getByText('42%')).toBeDefined();
    expect(screen.queryByText('emby.pulling_audio')).toBeNull();

    const streamBadge = document.querySelector('.queue-item-stream-badge');
    expect(streamBadge).not.toBeNull();
    expect(streamBadge?.getAttribute('title')).toBeNull();
    if (streamBadge) {
      fireEvent.focus(streamBadge);
      expect(screen.getByRole('tooltip').textContent).toBe(
        'http://localhost:8096/Videos/item-1/stream.mkv?api_key=***'
      );
      fireEvent.blur(streamBadge);
    }
  });
  it('shows the retained audio warning when a completed item is updated', () => {
    const item = createItem({ status: 'complete' });
    const props = {
      isActive: false,
      onActivate: vi.fn(),
      onRemove: vi.fn(),
      t: defaultT as TFunction,
    };
    const { rerender } = render(<QueueItem {...props} item={item} />);
    expect(screen.queryByRole('status')).toBeNull();
    rerender(<QueueItem {...props} item={{ ...item, audioSaveError: 'Disk full' }} />);
    expect(screen.getByRole('status').textContent).toBe('batch.audio_save_failed');
  });
});
