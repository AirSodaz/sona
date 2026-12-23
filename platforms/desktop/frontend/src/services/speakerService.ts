import { getPlatform, type ITransport, type PlatformContext, TauriCommand } from '../platform';
import type { AppConfig, AsrScenario } from '../types/config';
import type {
  SpeakerProcessingConfig,
  SpeakerProfile,
  SpeakerProfileSample,
} from '../types/speaker';
import { normalizeSpeakerProfiles } from '../types/speakerNormalization';
import type { TranscriptSegment } from '../types/transcript';
import {
  getScenarioSpeakerEmbeddingModelPath,
  getScenarioSpeakerSegmentationModelPath,
  type ScenarioModelPathConfig,
} from '../utils/scenarioModels';

export type SpeakerConfigInput = Pick<
  AppConfig,
  'speakerProfiles' | 'speakerDiarizationSensitivity'
> &
  Partial<Pick<AppConfig, 'liveSpeakerDiarizationEnabled' | 'batchSpeakerDiarizationEnabled'>> &
  Partial<ScenarioModelPathConfig>;

export function isScenarioSpeakerDiarizationEnabled(
  config: Partial<
    Pick<AppConfig, 'liveSpeakerDiarizationEnabled' | 'batchSpeakerDiarizationEnabled'>
  >,
  scenario: AsrScenario
): boolean {
  return scenario === 'batch'
    ? Boolean(config.batchSpeakerDiarizationEnabled)
    : Boolean(config.liveSpeakerDiarizationEnabled);
}

export interface SpeakerServicePorts {
  annotateSpeakerSegmentsFromFile: (
    filePath: string,
    segments: TranscriptSegment[],
    speakerProcessing: SpeakerProcessingConfig
  ) => Promise<TranscriptSegment[]>;
  importSpeakerProfileSample: (
    profileId: string,
    sourcePath: string,
    sourceName?: string
  ) => Promise<SpeakerProfileSample>;
  enrollSpeakerProfileSampleFromAudio: (
    profileId: string,
    sourceAudioPath: string,
    startSeconds: number,
    endSeconds: number,
    sampleName?: string
  ) => Promise<SpeakerProfileSample>;
}

export class SpeakerService {
  constructor(private readonly ports: SpeakerServicePorts) {}

  resolveEffectiveProfiles(
    profiles: SpeakerProfile[] | undefined,
    projectId?: string | null
  ): SpeakerProfile[] {
    const normalized = normalizeSpeakerProfiles(profiles);
    return normalized.filter((profile) => {
      if (!profile.enabled) return false;
      const scope = profile.scope ?? 'global';
      if (scope === 'global') return true;
      if (scope === 'project' && projectId) {
        return (profile.projectIds ?? []).includes(projectId);
      }
      return false;
    });
  }

  isConfigured(
    config: SpeakerConfigInput,
    scenario: AsrScenario,
    options?: { requireSegmentation?: boolean }
  ): boolean {
    const embeddingPath = getScenarioSpeakerEmbeddingModelPath(config, scenario);
    if (!embeddingPath) {
      return false;
    }
    if (options?.requireSegmentation !== false && scenario === 'batch') {
      return Boolean(getScenarioSpeakerSegmentationModelPath(config, scenario));
    }
    return true;
  }

  buildProcessingConfig(
    config: SpeakerConfigInput,
    scenario: AsrScenario,
    projectId?: string | null,
    options?: {
      requireSegmentation?: boolean;
      bypassEnabledCheck?: boolean;
      enabledOverride?: boolean;
    }
  ): SpeakerProcessingConfig | null {
    const isEnabled =
      options?.enabledOverride !== undefined
        ? options.enabledOverride
        : options?.bypassEnabledCheck || isScenarioSpeakerDiarizationEnabled(config, scenario);
    if (!isEnabled) {
      return null;
    }
    const embeddingModelPath = getScenarioSpeakerEmbeddingModelPath(config, scenario);
    if (!embeddingModelPath) {
      return null;
    }
    const segmentationModelPath = getScenarioSpeakerSegmentationModelPath(config, scenario);
    if (options?.requireSegmentation !== false && scenario === 'batch' && !segmentationModelPath) {
      return null;
    }

    return {
      speakerSegmentationModelPath: segmentationModelPath || undefined,
      speakerEmbeddingModelPath: embeddingModelPath,
      speakerProfiles: this.resolveEffectiveProfiles(config.speakerProfiles, projectId),
      sensitivity: config.speakerDiarizationSensitivity ?? 'balanced',
    };
  }
  isDiarizationDegraded(
    config: SpeakerConfigInput,
    scenario: AsrScenario,
    options?: { requireSegmentation?: boolean }
  ): boolean {
    if (!isScenarioSpeakerDiarizationEnabled(config, scenario)) {
      return false;
    }
    return !this.isConfigured(config, scenario, options);
  }

  async annotateSegmentsForFile(
    filePath: string,
    segments: TranscriptSegment[],
    config: SpeakerConfigInput,
    scenario: AsrScenario = 'live',
    projectId?: string | null
  ): Promise<TranscriptSegment[]> {
    if (!filePath || segments.length === 0) {
      return segments;
    }

    const speakerProcessing = this.buildProcessingConfig(config, scenario, projectId);
    if (
      !speakerProcessing?.speakerSegmentationModelPath ||
      !speakerProcessing?.speakerEmbeddingModelPath
    ) {
      return segments;
    }
    return this.ports.annotateSpeakerSegmentsFromFile(filePath, segments, speakerProcessing);
  }

  async importProfileSample(
    profileId: string,
    sourcePath: string,
    sourceName?: string
  ): Promise<SpeakerProfileSample> {
    return this.ports.importSpeakerProfileSample(profileId, sourcePath, sourceName);
  }

  async enrollProfileSampleFromAudio(
    profileId: string,
    sourceAudioPath: string,
    startSeconds: number,
    endSeconds: number,
    sampleName?: string
  ): Promise<SpeakerProfileSample> {
    return this.ports.enrollSpeakerProfileSampleFromAudio(
      profileId,
      sourceAudioPath,
      startSeconds,
      endSeconds,
      sampleName
    );
  }
}

export function buildSpeakerServicePortsFromTransport(transport: ITransport): SpeakerServicePorts {
  return {
    annotateSpeakerSegmentsFromFile: (filePath, segments, speakerProcessing) =>
      transport.invoke(TauriCommand.speaker.annotateSegmentsFromFile, {
        filePath,
        segments,
        speakerProcessing,
      }),
    importSpeakerProfileSample: (profileId, sourcePath, sourceName) =>
      transport.invoke(TauriCommand.speaker.importProfileSample, {
        profileId,
        sourcePath,
        sourceName: sourceName || null,
      }),
    enrollSpeakerProfileSampleFromAudio: (
      profileId,
      sourceAudioPath,
      startSeconds,
      endSeconds,
      sampleName
    ) =>
      transport.invoke(TauriCommand.speaker.enrollProfileSampleFromAudio, {
        profileId,
        sourceAudioPath,
        startSeconds,
        endSeconds,
        sampleName: sampleName || null,
      }),
  };
}

export type SpeakerServiceInput = SpeakerServicePorts | PlatformContext | { transport: ITransport };

export function createSpeakerService(input?: SpeakerServiceInput): SpeakerService {
  if (!input) {
    return new SpeakerService(buildSpeakerServicePortsFromTransport(getPlatform().transport));
  }
  if ('transport' in input) {
    return new SpeakerService(buildSpeakerServicePortsFromTransport(input.transport));
  }
  return new SpeakerService(input as SpeakerServicePorts);
}

export const speakerService = createSpeakerService();

export function isDiarizationDegraded(
  config: SpeakerConfigInput,
  scenario: AsrScenario,
  options?: { requireSegmentation?: boolean }
): boolean {
  return speakerService.isDiarizationDegraded(config, scenario, options);
}
