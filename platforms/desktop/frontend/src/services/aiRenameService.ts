import i18n from '../i18n';
import { useConfigStore } from '../stores/configStore';
import { useHistoryStore } from '../stores/historyStore';
import type { LlmGenerateCommandRequest } from '../types/dashboard';
import type { TranscriptSegment } from '../types/transcript';
import { normalizeError } from '../utils/errorUtils';
import { historyService } from './historyService';
import { getFeatureLlmConfig, isSummaryLlmConfigComplete } from './llm/configUtils';
import { generateLlmText } from './llmOperations';

/**
 * Constructs a prompt for the AI to generate a title based on a transcript snippet.
 */
function buildPrompt(textSnippet: string): string {
  const language = i18n.language.startsWith('zh') ? 'Chinese' : 'English';
  return `You are a helpful assistant that generates short, descriptive, and concise titles for transcriptions.
Based on the following transcript excerpt, generate a title (max 5 words).
The title should be in ${language}.
Do not include quotes, prefixes like "Title:", or any other extra text. Just return the title itself.

Transcript:
${textSnippet}`;
}

/**
 * Generates an AI title based on transcript segments.
 *
 * @param segments The transcript segments to analyze.
 * @returns A promise that resolves to the generated title.
 */
export async function generateAiTitle(
  segments: TranscriptSegment[],
  projectId?: string | null
): Promise<string> {
  const config = useConfigStore.getState().config;
  const summaryEnabled = config.summaryEnabled ?? true;

  if (!summaryEnabled || !isSummaryLlmConfigComplete(config)) {
    throw new Error(
      i18n.t('summary.config_error', { defaultValue: 'LLM is not configured or disabled.' })
    );
  }

  const llmConfig = getFeatureLlmConfig(config, 'summary');
  if (!llmConfig) {
    throw new Error(i18n.t('summary.config_error', { defaultValue: 'LLM is not configured.' }));
  }

  if (!segments || segments.length === 0) {
    throw new Error(i18n.t('history.no_transcript', { defaultValue: 'No transcript available.' }));
  }

  // Extract first 1500 characters from segments
  const textSnippet = segments
    .slice(0, 50)
    .map((s) => s.text)
    .join(' ')
    .slice(0, 1500);
  const prompt = buildPrompt(textSnippet);

  try {
    const title = await generateLlmText({
      config: llmConfig,
      input: prompt,
      source: 'title_generation',
      ...(projectId?.trim() ? { projectId: projectId.trim() } : {}),
    } satisfies LlmGenerateCommandRequest);
    // Basic cleanup: remove surrounding quotes and extra whitespace
    return title.trim().replace(/^["']|["']$/g, '');
  } catch (error) {
    throw Object.assign(new Error(normalizeError(error).message), { cause: error });
  }
}

/**
 * Generates an AI title for a history item by loading its transcript file first.
 *
 * @param historyId The history item ID.
 * @returns A promise that resolves to the generated title.
 */
export async function generateAiTitleForHistoryItem(historyId: string): Promise<string> {
  try {
    const segments = await historyService.loadTranscript(historyId);
    if (!segments) {
      throw new Error(
        i18n.t('history.no_transcript', { defaultValue: 'No transcript available.' })
      );
    }
    const projectId =
      useHistoryStore.getState().items.find((item) => item.id === historyId)?.projectId ?? null;
    return await generateAiTitle(segments, projectId);
  } catch (error) {
    throw Object.assign(new Error(normalizeError(error).message), { cause: error });
  }
}
