import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { AppConfig } from '../../../types/config';
import type { TranscriptSegment } from '../../../types/transcript';
import type { EffectivePipelineSnapshot } from '../../projectPipeline';
import {
  PipelineExecutionEngine,
  type PipelineExecutionEnginePorts,
} from '../pipelineExecutionEngine';

describe('PipelineExecutionEngine', () => {
  let mockPorts: PipelineExecutionEnginePorts;
  let engine: PipelineExecutionEngine;

  const mockSegments: TranscriptSegment[] = [
    { id: 'seg-1', start: 0, end: 5, text: 'Hello world', isFinal: true },
  ];

  const baseConfig: AppConfig = {
    polishPresetId: 'global-polish',
    translationLanguage: 'zh',
    summaryTemplateId: 'global-summary',
  } as unknown as AppConfig;

  beforeEach(() => {
    mockPorts = {
      polishService: {
        polishSegmentsWithConfig: vi.fn().mockImplementation(async (_cfg, _segments, cb) => {
          await cb([{ id: 'seg-1', text: 'Polished text' }]);
        }),
        applyPolishedSegmentsInMemory: vi
          .fn()
          .mockReturnValue([{ id: 'seg-1', start: 0, end: 5, text: 'Polished text' }]),
      } as unknown as PipelineExecutionEnginePorts['polishService'],
      translationService: {
        translateSegmentsWithConfig: vi.fn().mockImplementation(async (_cfg, _segments, cb) => {
          await cb([{ id: 'seg-1', translation: '你好世界' }]);
        }),
        applyTranslationsInMemory: vi
          .fn()
          .mockReturnValue([
            { id: 'seg-1', start: 0, end: 5, text: 'Polished text', translation: '你好世界' },
          ]),
      } as unknown as PipelineExecutionEnginePorts['translationService'],
      summaryService: {
        retrySummaryTranscriptJob: vi.fn().mockResolvedValue(undefined),
        persistSummary: vi.fn().mockResolvedValue(undefined),
      } as unknown as PipelineExecutionEnginePorts['summaryService'],
      exportService: {
        exportTranscriptToDirectory: vi.fn().mockResolvedValue('/path/to/export.txt'),
      } as unknown as PipelineExecutionEnginePorts['exportService'],
      historyService: {
        updateTranscript: vi.fn().mockResolvedValue(undefined),
      } as unknown as PipelineExecutionEnginePorts['historyService'],
      isFeatureLlmConfigComplete: vi.fn().mockReturnValue(true),
    };

    engine = new PipelineExecutionEngine(mockPorts);
  });

  it('runs all enabled pipeline stages with project overrides', async () => {
    const pipeline: EffectivePipelineSnapshot = {
      isProjectPipeline: true,
      enabled: true,
      autoPolish: true,
      polishPresetId: 'custom-preset',
      autoTranslate: true,
      targetLanguage: 'ja',
      autoSummary: true,
      summaryTemplateId: 'custom-template',
      autoExport: true,
      exportDirectory: '/exports',
      exportFormat: 'srt',
      exportFileNamePrefix: 'AUD',
    };

    const onProgress = vi.fn();
    const onSegmentsUpdated = vi.fn();
    const onExportComplete = vi.fn();

    const result = await engine.execute({
      historyId: 'hist-1',
      segments: mockSegments,
      pipeline,
      globalConfig: baseConfig,
      baseFileName: 'meeting',
      onProgress,
      onSegmentsUpdated,
      onExportComplete,
    });

    // Verify polish called with project preset override
    expect(mockPorts.polishService.polishSegmentsWithConfig).toHaveBeenCalledWith(
      expect.objectContaining({ polishPresetId: 'custom-preset' }),
      expect.any(Array),
      expect.any(Function),
      undefined,
      {
        priority: 'normal',
        cancelCheck: undefined,
      }
    );
    expect(mockPorts.historyService.updateTranscript).toHaveBeenCalledWith(
      'hist-1',
      expect.any(Array)
    );

    // Verify translation called with project target language override
    expect(mockPorts.translationService.translateSegmentsWithConfig).toHaveBeenCalledWith(
      expect.objectContaining({ translationLanguage: 'ja' }),
      expect.any(Array),
      expect.any(Function),
      undefined,
      {
        priority: 'normal',
        cancelCheck: undefined,
        postProcessReplacements: undefined,
      }
    );

    // Verify summary called with project template override
    expect(mockPorts.summaryService.retrySummaryTranscriptJob).toHaveBeenCalledWith(
      expect.objectContaining({ templateId: 'custom-template', historyId: 'hist-1' })
    );
    expect(mockPorts.summaryService.persistSummary).toHaveBeenCalledWith('hist-1');

    // Verify export called with project directory, format, and filename
    expect(mockPorts.exportService.exportTranscriptToDirectory).toHaveBeenCalledWith({
      segments: expect.any(Array),
      directory: '/exports',
      baseFileName: 'AUD meeting',
      format: 'srt',
      mode: 'bilingual',
    });
    expect(onExportComplete).toHaveBeenCalledWith('/path/to/export.txt');
    expect(result.exportPath).toBe('/path/to/export.txt');
  });

  it('prefers the explicit exportMode over the pipeline value', async () => {
    const pipeline: EffectivePipelineSnapshot = {
      isProjectPipeline: true,
      enabled: true,
      autoPolish: false,
      autoTranslate: true,
      autoSummary: false,
      autoExport: true,
      exportDirectory: '/exports',
      exportFormat: 'txt',
      exportMode: 'translation',
    };

    await engine.execute({
      historyId: 'hist-1',
      segments: mockSegments,
      pipeline,
      globalConfig: baseConfig,
      exportMode: 'original',
    });

    expect(mockPorts.exportService.exportTranscriptToDirectory).toHaveBeenCalledWith(
      expect.objectContaining({ mode: 'original' })
    );
  });

  it('retranslates polished source, then saves and exports the final translations', async () => {
    const provisional = [
      { ...mockSegments[0], translation: 'Preview' },
      { ...mockSegments[0], id: 'seg-2', text: 'Second line', translation: 'Second preview' },
    ];
    vi.mocked(mockPorts.polishService.applyPolishedSegmentsInMemory).mockImplementation(
      (segments) => segments.map((segment) => ({ ...segment, text: `Polished: ${segment.text}` }))
    );
    const final = [
      { ...provisional[0], text: 'Polished: Hello world', translation: 'Final translation' },
      { ...provisional[1], text: 'Polished: Second line', translation: undefined },
    ];
    vi.mocked(mockPorts.translationService.translateSegmentsWithConfig).mockImplementation(
      async (_config, _segments, onChunk) => {
        const translated = [{ id: 'seg-1', translation: 'Final translation' }];
        await onChunk?.(translated);
        return translated;
      }
    );
    vi.mocked(mockPorts.translationService.applyTranslationsInMemory).mockImplementation(
      (segments, translations) =>
        segments.map((segment) => {
          const translation = translations.find(({ id }) => id === segment.id)?.translation;
          return translation ? { ...segment, translation } : segment;
        })
    );

    const result = await engine.execute({
      historyId: 'hist-1',
      segments: provisional,
      pipeline: {
        isProjectPipeline: true,
        enabled: true,
        autoPolish: true,
        autoTranslate: true,
        autoSummary: false,
        autoExport: true,
        exportDirectory: '/exports',
      },
      globalConfig: baseConfig,
    });

    expect(mockPorts.translationService.translateSegmentsWithConfig).toHaveBeenCalledWith(
      expect.anything(),
      final.map((segment) => ({ ...segment, translation: undefined })),
      expect.any(Function),
      undefined,
      expect.anything()
    );
    expect(result.segments).toEqual(final);
    expect(mockPorts.historyService.updateTranscript).toHaveBeenLastCalledWith('hist-1', final);
    expect(mockPorts.exportService.exportTranscriptToDirectory).toHaveBeenCalledWith(
      expect.objectContaining({ segments: final, mode: 'bilingual' })
    );
  });

  it('overlaps summary and export but joins the summary before surfacing export failure', async () => {
    let release!: () => void;
    const pending = new Promise<void>((resolve) => {
      release = resolve;
    });
    vi.mocked(mockPorts.summaryService.retrySummaryTranscriptJob).mockReturnValueOnce(pending);
    vi.mocked(mockPorts.exportService.exportTranscriptToDirectory).mockRejectedValueOnce(
      new Error('disk full')
    );
    const run = engine.execute({
      historyId: 'hist-concurrent',
      segments: mockSegments,
      globalConfig: baseConfig,
      pipeline: {
        isProjectPipeline: false,
        enabled: true,
        autoPolish: false,
        autoTranslate: false,
        autoSummary: true,
        autoExport: true,
        exportDirectory: '/exports',
      },
    });
    await vi.waitFor(() =>
      expect(mockPorts.exportService.exportTranscriptToDirectory).toHaveBeenCalled()
    );
    expect(mockPorts.summaryService.persistSummary).not.toHaveBeenCalled();
    release();
    await expect(run).rejects.toThrow('disk full');
    expect(mockPorts.summaryService.persistSummary).toHaveBeenCalledOnce();
  });

  it('still exports when the auto-summary stage rejects', async () => {
    vi.mocked(mockPorts.summaryService.retrySummaryTranscriptJob).mockRejectedValueOnce(
      new Error('Summary is disabled.')
    );

    const pipeline: EffectivePipelineSnapshot = {
      isProjectPipeline: true,
      enabled: true,
      autoPolish: false,
      autoTranslate: false,
      autoSummary: true,
      autoExport: true,
      exportDirectory: '/exports',
      exportFormat: 'txt',
    };

    const onExportComplete = vi.fn();
    const onProgress = vi.fn();

    await engine.execute({
      historyId: 'hist-4',
      onProgress,
      segments: mockSegments,
      pipeline,
      globalConfig: baseConfig,
      onExportComplete,
    });

    expect(onProgress.mock.calls.slice(-3)).toEqual([
      ['summarizing', 0],
      ['exporting', 0],
      ['exporting', 100],
    ]);
    expect(mockPorts.summaryService.retrySummaryTranscriptJob).toHaveBeenCalledWith(
      expect.objectContaining({ historyId: 'hist-4', allowWhenSummaryDisabled: true })
    );
    expect(mockPorts.summaryService.persistSummary).not.toHaveBeenCalled();
    expect(mockPorts.exportService.exportTranscriptToDirectory).toHaveBeenCalledWith(
      expect.objectContaining({ directory: '/exports' })
    );
    expect(onExportComplete).toHaveBeenCalledWith('/path/to/export.txt');
  });

  it('falls back to global configs when project overrides are omitted', async () => {
    const pipeline: EffectivePipelineSnapshot = {
      isProjectPipeline: false,
      enabled: false,
      autoPolish: true,
      polishPresetId: undefined,
      autoTranslate: true,
      targetLanguage: undefined,
      autoSummary: true,
      summaryTemplateId: undefined,
      autoExport: false,
    };

    await engine.execute({
      historyId: 'hist-2',
      segments: mockSegments,
      pipeline,
      globalConfig: baseConfig,
    });

    expect(mockPorts.polishService.polishSegmentsWithConfig).toHaveBeenCalledWith(
      expect.objectContaining({ polishPresetId: 'global-polish' }),
      expect.any(Array),
      expect.any(Function),
      undefined,
      {
        priority: 'normal',
        cancelCheck: undefined,
      }
    );
    expect(mockPorts.translationService.translateSegmentsWithConfig).toHaveBeenCalledWith(
      expect.objectContaining({ translationLanguage: 'zh' }),
      expect.any(Array),
      expect.any(Function),
      undefined,
      {
        priority: 'normal',
        cancelCheck: undefined,
        postProcessReplacements: undefined,
      }
    );
    expect(mockPorts.summaryService.retrySummaryTranscriptJob).toHaveBeenCalledWith(
      expect.objectContaining({ templateId: 'global-summary' })
    );
  });

  it('stops and throws when cancellation is requested', async () => {
    const pipeline: EffectivePipelineSnapshot = {
      isProjectPipeline: true,
      enabled: true,
      autoPolish: true,
      autoTranslate: true,
      autoSummary: true,
      autoExport: true,
    };

    let cancel = false;
    await expect(
      engine.execute({
        historyId: 'hist-3',
        segments: mockSegments,
        pipeline,
        globalConfig: baseConfig,
        isCancelRequested: () => {
          cancel = true;
          return cancel;
        },
      })
    ).rejects.toThrow('Pipeline task cancelled.');
  });
  it('applies project-scoped text replacements from dictionaryContent when projectId is provided', async () => {
    const configWithDict = {
      ...baseConfig,
      dictionaryContent: `
- global_term -> GlobalReplacement
projects:
  Alpha (id:proj-1):
    - project_term -> ProjectReplacement
`,
    } as unknown as AppConfig;

    const pipeline: EffectivePipelineSnapshot = {
      isProjectPipeline: true,
      enabled: false,
      autoPolish: false,
      autoTranslate: false,
      autoSummary: false,
      autoExport: false,
    };

    const inputSegments: TranscriptSegment[] = [
      {
        id: 'seg-1',
        start: 0,
        end: 5,
        text: 'This has global_term and project_term.',
        isFinal: true,
      },
    ];

    const result = await engine.execute({
      historyId: 'hist-4',
      projectId: 'proj-1',
      segments: inputSegments,
      pipeline,
      globalConfig: configWithDict,
    });

    expect(result.segments[0].text).toBe('This has GlobalReplacement and ProjectReplacement.');
  });
  it('skips translateSegmentsWithConfig when all segments already have translation', async () => {
    const pipeline: EffectivePipelineSnapshot = {
      isProjectPipeline: false,
      enabled: true,
      autoPolish: false,
      autoTranslate: true,
      targetLanguage: 'zh-CN',
      autoSummary: false,
      autoExport: false,
    };

    const inputSegments: TranscriptSegment[] = [
      { id: 'seg-1', start: 0, end: 5, text: 'Hello', translation: '你好', isFinal: true },
      { id: 'seg-2', start: 5, end: 10, text: 'World', translation: '世界', isFinal: true },
    ];

    const result = await engine.execute({
      historyId: 'hist-skip-translate',
      segments: inputSegments,
      pipeline,
      globalConfig: baseConfig,
    });

    expect(mockPorts.translationService.translateSegmentsWithConfig).not.toHaveBeenCalled();
    expect(result.segments[0].translation).toBe('你好');
    expect(result.segments[1].translation).toBe('世界');
  });

  it.each([false, true])(
    'only retries missing, unedited translations (streamingProcessed=%s)',
    async (streamingProcessed) => {
      const pipeline: EffectivePipelineSnapshot = {
        isProjectPipeline: false,
        enabled: true,
        autoPolish: streamingProcessed,
        autoTranslate: true,
        targetLanguage: 'zh-CN',
        autoSummary: false,
        autoExport: false,
      };

      const inputSegments: TranscriptSegment[] = [
        { id: 'seg-1', start: 0, end: 5, text: 'Hello', translation: '你好', isFinal: true },
        { id: 'seg-2', start: 5, end: 10, text: 'World', isFinal: true },
      ];

      inputSegments.push({ id: 'edited', start: 10, end: 12, text: 'User edit', isFinal: true });
      mockPorts.translationService.translateSegmentsWithConfig = vi
        .fn()
        .mockImplementation(async (_cfg, segments, cb) => {
          await cb(segments.map((s: TranscriptSegment) => ({ id: s.id, translation: '已翻译' })));
        });
      mockPorts.translationService.applyTranslationsInMemory = vi
        .fn()
        .mockImplementation((segs, chunk) => {
          const map = new Map(
            chunk.map((c: { id: string; translation: string }) => [c.id, c.translation])
          );
          return segs.map((s: TranscriptSegment) =>
            map.has(s.id) ? { ...s, translation: map.get(s.id)! } : s
          );
        });

      const result = await engine.execute({
        historyId: 'hist-partial-translate',
        streamingProcessed,
        canRetryTranslation: (segment) => segment.id !== 'edited',
        segments: inputSegments,
        pipeline,
        globalConfig: baseConfig,
      });

      expect(mockPorts.polishService.polishSegmentsWithConfig).not.toHaveBeenCalled();
      expect(mockPorts.translationService.translateSegmentsWithConfig).toHaveBeenCalledWith(
        expect.anything(),
        [expect.objectContaining({ id: 'seg-2' })],
        expect.any(Function),
        undefined,
        {
          priority: 'normal',
          cancelCheck: undefined,
          postProcessReplacements: undefined,
        }
      );
      expect(result.segments[0].translation).toBe('你好');
      expect(result.segments[1].translation).toBe('已翻译');
    }
  );
});
