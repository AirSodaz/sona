import { BrainCircuit, Loader2, RotateCcw, Sparkles } from 'lucide-react';
import type React from 'react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  buildLlmConfig,
  DEFAULT_LLM_TEMPERATURE,
  getProviderDefinition,
  isTranslationOnlyProvider,
  listProviderDefinitions,
} from '../../../services/llm/providers';
import {
  addLlmModel,
  enrichLlmModelMetadata,
  getFeatureModelEntry,
  getProviderLlmModels,
  isProviderModelDiscoveryExpired,
  modelSummaryToMetadata,
  setFeatureModelSelection,
  setFeatureReasoningBudget,
  setFeatureReasoningEnabled,
  setFeatureReasoningLevel,
  setFeatureTemperature,
  syncProviderDiscoveredModels,
} from '../../../services/llm/state';
import { describeLlmModel, listLlmModels } from '../../../services/tauri/llm';
import type { LlmAssistantConfig } from '../../../types/config';
import type {
  LlmFeature,
  LlmModelEntry,
  LlmProvider,
  ReasoningEffortLevel,
} from '../../../types/transcript';
import { Dropdown } from '../../Dropdown';
import { Button } from '../../ui/Button';
import { Slider } from '../../ui/Slider';
import {
  getCurrentLlmSettings,
  getModelPlaceholder,
  isProviderConfiguredForConfig,
} from './helpers';

const AUTO_NMT_LABEL = '本地 NMT 自动匹配 (Auto-Match NMT)';

function isTranslationOnlyModel(modelName: string): boolean {
  const lower = modelName.toLowerCase();
  return (
    lower.includes('index-translate') ||
    lower.includes('hy-mt') ||
    lower.includes('hunyuan-mt') ||
    lower.startsWith('opus-mt-')
  );
}

interface FeatureCardProps {
  stepNumber: number;
  featureId: LlmFeature;
  title: string;
  icon: React.ReactNode;
  config: LlmAssistantConfig;
  applyLlmSettings: (s: LlmAssistantConfig['llmSettings']) => void;
  t: (key: string, options?: Record<string, unknown>) => string;
  isActive?: boolean;
  showHeaderTitle?: boolean;
}

export function FeatureCard({
  stepNumber,
  featureId,
  title,
  icon,
  config,
  applyLlmSettings,
  t,
  isActive = true,
  showHeaderTitle = true,
}: FeatureCardProps) {
  const currentLlmState = getCurrentLlmSettings(config);
  const latestLlmStateRef = useRef(currentLlmState);
  const isMountedRef = useRef(true);
  useEffect(() => {
    latestLlmStateRef.current = currentLlmState;
  });
  const applyTrackedLlmSettings = useCallback(
    (nextSettings: LlmAssistantConfig['llmSettings']) => {
      if (nextSettings) {
        latestLlmStateRef.current = nextSettings;
      }
      applyLlmSettings(nextSettings);
    },
    [applyLlmSettings]
  );
  useEffect(() => {
    isMountedRef.current = true;
    return () => {
      isMountedRef.current = false;
    };
  }, []);
  const modelEntry = getFeatureModelEntry(config, featureId);
  const configuredProvider = useMemo(() => {
    if (featureId === 'translation') {
      return 'google_translate_free' as LlmProvider;
    }

    const active = currentLlmState.activeProvider;
    if (
      !isTranslationOnlyProvider(active, currentLlmState.customProviders) &&
      isProviderConfiguredForConfig(config, active, currentLlmState.providers[active])
    ) {
      return active;
    }

    const definitions = listProviderDefinitions(currentLlmState.customProviders);
    return (
      definitions.find(
        (definition) =>
          definition.category !== 'translation' &&
          isProviderConfiguredForConfig(
            config,
            definition.id,
            currentLlmState.providers[definition.id]
          )
      )?.id ?? 'open_ai'
    );
  }, [
    config,
    currentLlmState.activeProvider,
    currentLlmState.customProviders,
    currentLlmState.providers,
    featureId,
  ]);
  const selectedProvider = useMemo(() => {
    const raw = modelEntry?.provider || configuredProvider;
    if (
      featureId !== 'translation' &&
      isTranslationOnlyProvider(raw, currentLlmState.customProviders)
    ) {
      return isTranslationOnlyProvider(configuredProvider, currentLlmState.customProviders)
        ? 'open_ai'
        : configuredProvider;
    }
    return raw;
  }, [configuredProvider, currentLlmState.customProviders, featureId, modelEntry?.provider]);
  const isAutoNmtSelected =
    featureId === 'translation' &&
    modelEntry?.provider === 'local' &&
    (modelEntry.model === 'auto' || modelEntry.model === AUTO_NMT_LABEL);
  const selectedModel = isAutoNmtSelected ? AUTO_NMT_LABEL : modelEntry?.model || '';
  const temperature =
    featureId === 'polish'
      ? (currentLlmState.selections.polishTemperature ?? DEFAULT_LLM_TEMPERATURE)
      : featureId === 'translation'
        ? (currentLlmState.selections.translationTemperature ?? DEFAULT_LLM_TEMPERATURE)
        : (currentLlmState.selections.summaryTemperature ?? DEFAULT_LLM_TEMPERATURE);

  const reasoningEnabled =
    featureId === 'polish'
      ? !!currentLlmState.selections.polishReasoningEnabled
      : featureId === 'translation'
        ? !!currentLlmState.selections.translationReasoningEnabled
        : !!currentLlmState.selections.summaryReasoningEnabled;

  const reasoningLevel =
    featureId === 'polish'
      ? (currentLlmState.selections.polishReasoningLevel ?? 'medium')
      : featureId === 'translation'
        ? (currentLlmState.selections.translationReasoningLevel ?? 'medium')
        : (currentLlmState.selections.summaryReasoningLevel ?? 'medium');

  const reasoningBudget =
    featureId === 'polish'
      ? currentLlmState.selections.polishReasoningBudget
      : featureId === 'translation'
        ? currentLlmState.selections.translationReasoningBudget
        : currentLlmState.selections.summaryReasoningBudget;
  const reasoningMode = modelEntry?.metadata?.reasoningMode;
  const modelEntryId = modelEntry?.id;
  const modelEntryHasReasoning = modelEntry?.metadata?.reasoningMode !== undefined;
  const modelEntryHasTemp = modelEntry?.metadata?.supportsTemperature !== undefined;

  useEffect(() => {
    if (isAutoNmtSelected || modelEntry?.model?.startsWith('opus-mt-')) return;
    if (!modelEntryId || !selectedModel || !selectedProvider) return;
    if (isTranslationOnlyProvider(selectedProvider, latestLlmStateRef.current.customProviders)) {
      return;
    }
    if (modelEntryHasReasoning && modelEntryHasTemp) {
      return;
    }

    const providerSetting =
      latestLlmStateRef.current.providers[selectedProvider] ??
      (selectedProvider === 'local' ? { apiHost: '', apiKey: '' } : undefined);
    if (!providerSetting) return;

    void describeLlmModel({
      ...buildLlmConfig(
        selectedProvider,
        providerSetting,
        latestLlmStateRef.current.customProviders
      ),
      model: selectedModel,
    })
      .then((summary) => {
        if (!isMountedRef.current || !summary || summary.model !== selectedModel) {
          return;
        }
        const metadata = modelSummaryToMetadata(summary);
        if (Object.keys(metadata).length === 0) {
          return;
        }
        const latestState = latestLlmStateRef.current;
        const enrichedState = enrichLlmModelMetadata(latestState, modelEntryId, metadata);
        if (enrichedState !== latestState) {
          applyTrackedLlmSettings(enrichedState);
        }
      })
      .catch(() => {});
  }, [
    applyTrackedLlmSettings,
    isAutoNmtSelected,
    modelEntry?.model,
    modelEntryHasReasoning,
    modelEntryHasTemp,
    modelEntryId,
    selectedModel,
    selectedProvider,
  ]);

  const supportsReasoning = useMemo(() => {
    const modelName = (modelEntry?.model || '').toLowerCase();
    if (!modelName?.trim()) {
      return false;
    }
    if (typeof modelEntry?.metadata?.supportsReasoning === 'boolean') {
      return modelEntry.metadata.supportsReasoning;
    }
    const core = (modelName.split('/').pop() || modelName).replace(/\./g, '-');
    return (
      core.startsWith('o1') ||
      core.startsWith('o3') ||
      core.startsWith('o4') ||
      core.startsWith('gpt-5') ||
      core.startsWith('gpt-6') ||
      core.includes('deepseek-reasoner') ||
      core.includes('deepseek-r1') ||
      core.includes('claude-3-7') ||
      core.includes('claude-opus-5') ||
      core.includes('claude-5') ||
      core.includes('claude-sonnet-5') ||
      core.includes('claude-fable-5') ||
      core.includes('claude-sonnet-4') ||
      core.includes('claude-opus-4') ||
      core.includes('claude-4') ||
      core.includes('gemini-2-5') ||
      core.includes('gemini-3') ||
      core.includes('gemma-4') ||
      core.includes('qwq') ||
      core.includes('qwen3') ||
      core.includes('qwen-3') ||
      core.includes('minicpm5') ||
      core.includes('thinking') ||
      core.includes('reasoner')
    );
  }, [modelEntry]);

  const supportedLevels = useMemo((): ReasoningEffortLevel[] => {
    const parseLevel = (item: unknown): ReasoningEffortLevel | null => {
      let raw: unknown = item;
      if (typeof item === 'object' && item !== null && 'mode' in item) {
        raw = item.mode;
      }
      return raw === 'minimal' ||
        raw === 'low' ||
        raw === 'medium' ||
        raw === 'high' ||
        raw === 'xhigh' ||
        raw === 'max'
        ? raw
        : null;
    };

    if (reasoningMode && 'type' in reasoningMode) {
      if (
        (reasoningMode.type === 'effort' || reasoningMode.type === 'hybrid') &&
        Array.isArray(reasoningMode.supported_levels)
      ) {
        const levels = reasoningMode.supported_levels
          .map(parseLevel)
          .filter((lvl): lvl is ReasoningEffortLevel => lvl !== null);
        if (levels.length > 0) {
          return levels;
        }
      }
    }

    if (
      Array.isArray(modelEntry?.metadata?.supportedThinkingLevels) &&
      modelEntry.metadata.supportedThinkingLevels.length > 0
    ) {
      const levels = modelEntry.metadata.supportedThinkingLevels
        .map(parseLevel)
        .filter((lvl): lvl is ReasoningEffortLevel => lvl !== null);
      if (levels.length > 0) {
        return levels;
      }
    }

    const modelName = (modelEntry?.model || '').toLowerCase();
    const core = (modelName.split('/').pop() || modelName).replace(/\./g, '-');
    if (
      core.includes('claude-opus-5') ||
      core.includes('claude-5') ||
      core.includes('claude-sonnet-5') ||
      core.includes('claude-fable-5') ||
      core.includes('claude-sonnet-4-6') ||
      core.includes('claude-opus-4-6') ||
      core.includes('qwen3') ||
      core.includes('qwen-3')
    ) {
      return ['low', 'medium', 'high', 'xhigh', 'max'];
    }
    if (
      core.includes('claude-3-7') ||
      core.includes('claude-sonnet-4-5') ||
      core.includes('claude-opus-4-5') ||
      core.includes('gemini-2-5') ||
      core.includes('gemini-3')
    ) {
      return ['minimal', 'low', 'medium', 'high', 'xhigh', 'max'];
    }
    if (core.startsWith('o1') || core.startsWith('o3') || core.startsWith('o4')) {
      return ['low', 'medium', 'high'];
    }
    return ['low', 'medium', 'high', 'xhigh', 'max'];
  }, [modelEntry, reasoningMode]);

  const supportsTemperatureForModel = (
    provider: LlmProvider,
    model: string,
    metadata?: LlmModelEntry['metadata']
  ) => {
    if (!model?.trim()) {
      return false;
    }
    const explicit = metadata?.supportsTemperature;
    if (typeof explicit === 'boolean') {
      return explicit;
    }
    if (isTranslationOnlyProvider(provider, currentLlmState.customProviders)) {
      return false;
    }
    if (provider === 'local' && featureId === 'translation') {
      const trimmed = model.trim();
      if (
        trimmed === 'auto' ||
        trimmed === AUTO_NMT_LABEL ||
        trimmed.toLowerCase().startsWith('opus-mt-')
      ) {
        return false;
      }
    }
    const normalizedModel = model.toLowerCase();
    const core = (normalizedModel.split('/').pop() || normalizedModel).replace(/\./g, '-');
    return !(
      core.startsWith('o1') ||
      core.startsWith('o3') ||
      core.startsWith('o4') ||
      core.startsWith('gpt-5') ||
      core.startsWith('gpt-6') ||
      core.includes('deepseek-reasoner') ||
      core.includes('deepseek-r1') ||
      core.includes('claude-opus-5') ||
      core.includes('claude-5') ||
      core.includes('claude-sonnet-5') ||
      core.includes('claude-fable-5') ||
      core.includes('claude-sonnet-4-6') ||
      core.includes('claude-opus-4-6') ||
      core.includes('claude-3-7') ||
      core.includes('claude-4-5') ||
      core.includes('qwq') ||
      core.includes('reasoner')
    );
  };
  const handleReasoningEnabledChange = (enabled: boolean) => {
    applyTrackedLlmSettings(
      setFeatureReasoningEnabled(latestLlmStateRef.current, featureId, enabled)
    );
  };

  const handleReasoningLevelChange = (level: string) => {
    applyTrackedLlmSettings(
      setFeatureReasoningLevel(latestLlmStateRef.current, featureId, level as ReasoningEffortLevel)
    );
  };

  const handleReasoningBudgetChange = (budget: number | undefined) => {
    applyTrackedLlmSettings(
      setFeatureReasoningBudget(latestLlmStateRef.current, featureId, budget)
    );
  };

  const [localProvider, setLocalProvider] = useState<LlmProvider>(selectedProvider);
  const [localModelName, setLocalModelName] = useState<string>(selectedModel);
  const [modelCandidates, setModelCandidates] = useState<string[]>([]);
  const [isLoadingCandidates, setIsLoadingCandidates] = useState(false);
  const [hasLoadedCandidates, setHasLoadedCandidates] = useState(false);
  const [isCandidateMenuOpen, setIsCandidateMenuOpen] = useState(false);
  const [highlightedCandidateIndex, setHighlightedCandidateIndex] = useState(-1);
  const candidateContainerRef = useRef<HTMLDivElement>(null);
  const lastFetchedProviderRef = useRef<LlmProvider | null>(null);
  const localProviderDefinition = useMemo(
    () => getProviderDefinition(localProvider, currentLlmState.customProviders),
    [currentLlmState.customProviders, localProvider]
  );
  const supportsTemperature = supportsTemperatureForModel(
    localProvider,
    localProvider === selectedProvider ? localModelName || selectedModel : localModelName,
    localProvider === selectedProvider ? modelEntry?.metadata : undefined
  );

  const providerOptions = useMemo(() => {
    const filtered = listProviderDefinitions(currentLlmState.customProviders).filter((p) => {
      // Dedicated translation providers only support translation feature
      if (p.category === 'translation' && featureId !== 'translation') {
        return false;
      }

      if (p.id === selectedProvider) return true;

      const setting = currentLlmState.providers[p.id as LlmProvider];
      return isProviderConfiguredForConfig(config, p.id as LlmProvider, setting);
    });

    return filtered.map((p) => ({
      value: p.id,
      label: t(p.labelKey, { defaultValue: p.labelDefault }),
    }));
  }, [
    config,
    featureId,
    currentLlmState.customProviders,
    currentLlmState.providers,
    selectedProvider,
    t,
  ]);

  const persistedProviderModels = useMemo(
    () => getProviderLlmModels(currentLlmState, localProvider),
    [currentLlmState, localProvider]
  );

  const filteredCandidates = useMemo(() => {
    const query = localModelName.trim().toLowerCase();
    if (!query) return modelCandidates;
    return modelCandidates.filter((c) => c.toLowerCase().includes(query));
  }, [modelCandidates, localModelName]);

  const fetchModelCandidates = useCallback(
    async (provider: LlmProvider) => {
      // Dedicated translation providers only support translation feature
      if (
        isTranslationOnlyProvider(provider, latestLlmStateRef.current.customProviders) &&
        featureId !== 'translation'
      ) {
        setModelCandidates([]);
        setIsLoadingCandidates(false);
        setHasLoadedCandidates(true);
        return;
      }

      const latestLlmState = latestLlmStateRef.current;
      const setting =
        latestLlmState.providers[provider] ??
        (provider === 'local' ? { apiHost: '', apiKey: '' } : undefined);
      if (
        !getProviderDefinition(provider, latestLlmState.customProviders).supportsModelListing ||
        !setting
      ) {
        setModelCandidates([]);
        setIsLoadingCandidates(false);
        setHasLoadedCandidates(true);
        return;
      }
      setIsLoadingCandidates(true);
      try {
        const strategy = getProviderDefinition(provider, latestLlmState.customProviders).strategy;
        const fetchedAt = new Date().toISOString();
        const result = await listLlmModels({
          provider,
          strategy,
          baseUrl: setting.apiHost,
          apiKey: setting.apiKey,
        });
        let models = Array.isArray(result)
          ? result
              .map((entry) => (typeof entry === 'string' ? entry : entry.model))
              .filter(
                (entry): entry is string => typeof entry === 'string' && entry.trim().length > 0
              )
          : [];
        if (provider === 'local') {
          if (featureId === 'polish' || featureId === 'summary') {
            models = models.filter((m) => !isTranslationOnlyModel(m));
          }
          if (featureId === 'translation') {
            models = [AUTO_NMT_LABEL, ...models];
          }
        }
        setModelCandidates(models);
        if (provider !== 'local') {
          applyTrackedLlmSettings(
            syncProviderDiscoveredModels(latestLlmStateRef.current, provider, result, fetchedAt)
          );
        }
      } catch {
        const latestLlmState = latestLlmStateRef.current;
        const persistedModels = getProviderLlmModels(latestLlmState, provider);
        let models = persistedModels.map((entry) => entry.model);
        if (provider === 'local') {
          if (featureId === 'polish' || featureId === 'summary') {
            models = models.filter((m) => !isTranslationOnlyModel(m));
          }
          if (featureId === 'translation') {
            models = [AUTO_NMT_LABEL, ...models];
          }
        }
        setModelCandidates(models);
      } finally {
        setIsLoadingCandidates(false);
        setHasLoadedCandidates(true);
      }
    },
    [applyTrackedLlmSettings, featureId]
  );

  useEffect(() => {
    if (!isActive) {
      return;
    }

    if (
      localProvider !== 'local' &&
      persistedProviderModels.length > 0 &&
      !isProviderModelDiscoveryExpired(currentLlmState, localProvider)
    ) {
      setModelCandidates(persistedProviderModels.map((entry) => entry.model));
      setIsLoadingCandidates(false);
      setHasLoadedCandidates(true);
      return;
    }

    if (lastFetchedProviderRef.current === localProvider) {
      return;
    }
    lastFetchedProviderRef.current = localProvider;

    void fetchModelCandidates(localProvider);
  }, [currentLlmState, fetchModelCandidates, isActive, localProvider, persistedProviderModels]);

  useEffect(() => {
    if (
      featureId !== 'translation' &&
      isTranslationOnlyProvider(localProvider, currentLlmState.customProviders)
    ) {
      setLocalProvider(selectedProvider);
    }
  }, [currentLlmState.customProviders, featureId, localProvider, selectedProvider]);

  useEffect(() => {
    if (
      featureId !== 'translation' &&
      modelEntry?.provider &&
      isTranslationOnlyProvider(modelEntry.provider, currentLlmState.customProviders)
    ) {
      applyTrackedLlmSettings(
        setFeatureModelSelection(latestLlmStateRef.current, featureId, undefined)
      );
    }
  }, [applyTrackedLlmSettings, currentLlmState.customProviders, featureId, modelEntry?.provider]);

  useEffect(() => {
    if (localProvider === 'local' && hasLoadedCandidates && !isLoadingCandidates) {
      const isAutoNmt =
        featureId === 'translation' &&
        (modelEntry?.model === 'auto' ||
          modelEntry?.model === AUTO_NMT_LABEL ||
          modelEntry?.model?.startsWith('opus-mt-'));
      if (
        modelEntry?.provider === 'local' &&
        modelEntry.model &&
        !isAutoNmt &&
        !modelCandidates.includes(modelEntry.model)
      ) {
        applyTrackedLlmSettings(
          setFeatureModelSelection(latestLlmStateRef.current, featureId, undefined)
        );
      }
      if (
        localModelName &&
        !(
          featureId === 'translation' &&
          (localModelName === AUTO_NMT_LABEL ||
            localModelName === 'auto' ||
            localModelName.startsWith('opus-mt-'))
        ) &&
        !modelCandidates.includes(localModelName)
      ) {
        setLocalModelName('');
      }
    }
  }, [
    applyTrackedLlmSettings,
    featureId,
    hasLoadedCandidates,
    isLoadingCandidates,
    localModelName,
    localProvider,
    modelCandidates,
    modelEntry?.model,
    modelEntry?.provider,
  ]);

  const commitModelChange = (providerToSave: LlmProvider, modelToSave: string) => {
    const trimmedModel = modelToSave.trim();
    if (!trimmedModel) {
      return;
    }
    // Dedicated translation providers only support translation feature
    if (
      isTranslationOnlyProvider(providerToSave, latestLlmStateRef.current.customProviders) &&
      featureId !== 'translation'
    ) {
      return;
    }
    const isAutoNmt =
      providerToSave === 'local' &&
      featureId === 'translation' &&
      (trimmedModel === AUTO_NMT_LABEL ||
        trimmedModel === 'auto' ||
        trimmedModel.startsWith('opus-mt-'));

    if (providerToSave === 'local' && !isAutoNmt && !modelCandidates.includes(trimmedModel)) {
      return;
    }
    const modelToPersist = trimmedModel === AUTO_NMT_LABEL ? 'auto' : trimmedModel;
    const latestLlmState = latestLlmStateRef.current;
    let nextState = addLlmModel(latestLlmState, {
      provider: providerToSave,
      model: modelToPersist,
    });
    const entryId = nextState.modelOrder.find((id) => {
      const existing = nextState.models[id];
      return existing?.provider === providerToSave && existing.model === modelToPersist;
    });

    if (!entryId) {
      return;
    }
    nextState = setFeatureModelSelection(nextState, featureId, entryId);
    applyTrackedLlmSettings(nextState);

    const providerSetting =
      nextState.providers[providerToSave] ??
      (providerToSave === 'local' ? { apiHost: '', apiKey: '' } : undefined);
    if (
      !providerSetting ||
      isAutoNmt ||
      isTranslationOnlyProvider(providerToSave, nextState.customProviders)
    ) {
      return;
    }

    void describeLlmModel({
      ...buildLlmConfig(providerToSave, providerSetting, nextState.customProviders),
      model: trimmedModel,
    })
      .then((summary) => {
        if (!isMountedRef.current || !summary || summary.model !== trimmedModel) {
          return;
        }
        const metadata = modelSummaryToMetadata(summary);
        if (Object.keys(metadata).length === 0) {
          return;
        }
        const latestState = latestLlmStateRef.current;
        const enrichedState = enrichLlmModelMetadata(latestState, entryId, metadata);
        if (enrichedState === latestState) {
          return;
        }
        applyTrackedLlmSettings(enrichedState);
      })
      .catch(() => {
        // Catalog enrichment is best-effort and must not block a manual model.
      });
  };

  const handleProviderChange = (newProvider: string) => {
    const p = newProvider as LlmProvider;
    const isTranslationOnly = isTranslationOnlyProvider(
      p,
      latestLlmStateRef.current.customProviders
    );
    if (featureId !== 'translation' && isTranslationOnly) {
      return;
    }
    setLocalProvider(p);
    setHasLoadedCandidates(false);
    lastFetchedProviderRef.current = null;
    if (featureId === 'translation' && isTranslationOnly) {
      setLocalModelName('default');
      commitModelChange(p, 'default');
    } else if (featureId === 'translation' && p === 'local') {
      setLocalModelName(AUTO_NMT_LABEL);
      commitModelChange(p, AUTO_NMT_LABEL);
    } else {
      setLocalModelName('');
    }
  };

  const handleModelSelect = (candidate: string) => {
    setLocalModelName(candidate);
    setIsCandidateMenuOpen(false);
    commitModelChange(localProvider, candidate);
  };

  const handleInputBlur = (e: React.FocusEvent) => {
    if (!candidateContainerRef.current?.contains(e.relatedTarget as Node)) {
      setIsCandidateMenuOpen(false);
      if (localProvider === 'local') {
        const isAutoNmt =
          featureId === 'translation' &&
          (localModelName === AUTO_NMT_LABEL ||
            localModelName === 'auto' ||
            localModelName.startsWith('opus-mt-'));
        if (!isAutoNmt && !modelCandidates.includes(localModelName)) {
          setLocalModelName(modelCandidates.includes(selectedModel) ? selectedModel : '');
          return;
        }
      }
      if (localModelName !== selectedModel) {
        commitModelChange(localProvider, localModelName);
      }
    }
  };

  const handleKeyDown = (event: React.KeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'ArrowDown') {
      if (!isCandidateMenuOpen && filteredCandidates.length > 0) {
        event.preventDefault();
        setIsCandidateMenuOpen(true);
        setHighlightedCandidateIndex(0);
        return;
      }
      if (filteredCandidates.length > 0) {
        event.preventDefault();
        setHighlightedCandidateIndex((prev) => (prev + 1) % filteredCandidates.length);
      }
      return;
    }
    if (event.key === 'ArrowUp' && isCandidateMenuOpen && filteredCandidates.length > 0) {
      event.preventDefault();
      setHighlightedCandidateIndex((prev) =>
        prev <= 0 ? filteredCandidates.length - 1 : prev - 1
      );
      return;
    }
    if (event.key === 'Escape' || event.key === 'Tab') {
      setIsCandidateMenuOpen(false);
      setHighlightedCandidateIndex(-1);
      return;
    }
    if (event.key === 'Enter') {
      event.preventDefault();
      if (
        isCandidateMenuOpen &&
        highlightedCandidateIndex >= 0 &&
        filteredCandidates[highlightedCandidateIndex]
      ) {
        handleModelSelect(filteredCandidates[highlightedCandidateIndex]);
        return;
      }
      setIsCandidateMenuOpen(false);
      if (localProvider === 'local') {
        const isAutoNmt =
          featureId === 'translation' &&
          (localModelName === AUTO_NMT_LABEL ||
            localModelName === 'auto' ||
            localModelName.startsWith('opus-mt-'));
        if (!isAutoNmt && !modelCandidates.includes(localModelName)) {
          setLocalModelName(modelCandidates.includes(selectedModel) ? selectedModel : '');
          return;
        }
      }
      commitModelChange(localProvider, localModelName);
    }
  };
  const handleTempChange = (val: number) => {
    applyTrackedLlmSettings(setFeatureTemperature(latestLlmStateRef.current, featureId, val));
  };

  const temperatureLabelId = `feature-temperature-label-${featureId}`;

  return (
    <div className="feature-card" data-feature-id={featureId}>
      {showHeaderTitle && (
        <div className="feature-card-header">
          <div className="feature-card-title-group">
            <span className="feature-card-step">{String(stepNumber).padStart(2, '0')}</span>
            <span className="feature-card-icon">{icon}</span>
            <span className="feature-card-title-text">{title}</span>
          </div>
        </div>
      )}

      <div className="feature-card-content">
        <div className="feature-card-row feature-card-row-primary">
          <div className="feature-field">
            <label className="settings-label">{t('settings.llm.credential_provider')}</label>
            <Dropdown
              id={`provider-${featureId}`}
              value={localProvider}
              onChange={handleProviderChange}
              options={providerOptions}
              style={{ width: '100%' }}
            />
          </div>

          {localProviderDefinition.supportsModelListing ? (
            <div ref={candidateContainerRef} className="feature-field model-combobox-wrapper">
              <label className="settings-label" htmlFor={`feature-model-${featureId}`}>
                {t('settings.llm.model_library')}
              </label>
              <div className="dropdown-container" style={{ margin: 0 }}>
                <input
                  id={`feature-model-${featureId}`}
                  type="text"
                  className="settings-input"
                  value={localModelName}
                  onChange={(e) => setLocalModelName(e.target.value)}
                  onFocus={() => setIsCandidateMenuOpen(true)}
                  onBlur={handleInputBlur}
                  onKeyDown={handleKeyDown}
                  placeholder={
                    localProvider === 'local' &&
                    modelCandidates.length === 0 &&
                    !isLoadingCandidates
                      ? t('settings.llm.no_local_models_available', {
                          defaultValue: 'No local models downloaded (download below first)',
                        })
                      : getModelPlaceholder(localProvider)
                  }
                  disabled={
                    localProvider === 'local' &&
                    modelCandidates.length === 0 &&
                    !isLoadingCandidates
                  }
                />
                {isLoadingCandidates && (
                  <div className="settings-hint feature-card-loading-indicator">
                    <Loader2
                      size={16}
                      className="animate-spin"
                      style={{ color: 'var(--color-primary)' }}
                    />
                  </div>
                )}
                {isCandidateMenuOpen && filteredCandidates.length > 0 && (
                  <div
                    className="dropdown-menu"
                    style={{ zIndex: 10, position: 'absolute', width: '100%' }}
                  >
                    {filteredCandidates.slice(0, 8).map((candidate, index) => (
                      <button
                        key={candidate}
                        type="button"
                        className={`dropdown-item ${index === highlightedCandidateIndex ? 'selected' : ''}`}
                        onMouseDown={(e) => e.preventDefault()}
                        onMouseEnter={() => setHighlightedCandidateIndex(index)}
                        onClick={() => handleModelSelect(candidate)}
                      >
                        {candidate}
                      </button>
                    ))}
                  </div>
                )}
              </div>
            </div>
          ) : (
            <div className="feature-field model-combobox-wrapper">
              <label className="settings-label" htmlFor={`feature-model-${featureId}`}>
                {t('settings.llm.model_library')}
              </label>
              <input
                id={`feature-model-${featureId}`}
                type="text"
                className="settings-input feature-model-unsupported-input"
                value={t('settings.llm.model_selection_unsupported', {
                  defaultValue: 'Model selection unsupported',
                })}
                disabled
                readOnly
              />
            </div>
          )}
        </div>

        {!isTranslationOnlyProvider(localProvider, currentLlmState.customProviders) &&
          supportsReasoning && (
            <div className="feature-card-row feature-card-row-reasoning">
              <div className="feature-reasoning-header">
                <div className="feature-reasoning-label-group">
                  <div className="feature-reasoning-title-line">
                    <BrainCircuit size={16} className="feature-reasoning-icon" />
                    <span className="feature-reasoning-title">
                      {t('settings.llm.reasoning_mode')}
                    </span>
                  </div>
                  <span className="feature-reasoning-hint">
                    {t('settings.llm.reasoning_mode_hint', {
                      defaultValue:
                        'Enable chain-of-thought deep reasoning for complex logic and multi-step tasks',
                    })}
                  </span>
                </div>
                <div className="feature-field-toggle">
                  <label
                    className="settings-toggle-label feature-switch-label"
                    htmlFor={`feature-reasoning-toggle-${featureId}`}
                  >
                    <input
                      id={`feature-reasoning-toggle-${featureId}`}
                      type="checkbox"
                      role="switch"
                      aria-checked={reasoningEnabled}
                      checked={reasoningEnabled}
                      onChange={(e) => handleReasoningEnabledChange(e.target.checked)}
                    />
                    <span className="feature-switch-track">
                      <span className="feature-switch-thumb" />
                    </span>
                  </label>
                </div>
              </div>

              {reasoningEnabled && (
                <div className="feature-reasoning-panel">
                  {reasoningMode?.type === 'none' ? (
                    <div className="feature-builtin-reasoning-callout">
                      <Sparkles size={14} className="feature-builtin-icon" />
                      <span>
                        {t('settings.llm.builtin_reasoning', {
                          defaultValue: 'Built-in deep thinking (no configuration required)',
                        })}
                      </span>
                    </div>
                  ) : reasoningMode?.type === 'budget' ? (
                    <div className="feature-reasoning-budget-section">
                      <div className="feature-reasoning-sublabel-group">
                        <label
                          className="settings-label"
                          htmlFor={`feature-reasoning-budget-${featureId}`}
                        >
                          {t('settings.llm.reasoning_budget', {
                            defaultValue: 'Thinking Token Budget',
                          })}
                        </label>
                        <span className="feature-field-subhint">
                          {t('settings.llm.reasoning_budget_hint', {
                            defaultValue: 'Maximum tokens allowed per thinking step',
                          })}
                        </span>
                      </div>
                      <div className="feature-token-input-wrapper">
                        <input
                          id={`feature-reasoning-budget-${featureId}`}
                          type="number"
                          className="settings-input feature-token-input"
                          min={reasoningMode.min_budget}
                          max={reasoningMode.max_budget}
                          step={1024}
                          value={reasoningBudget ?? reasoningMode.default_budget}
                          onChange={(e) => {
                            const val = parseInt(e.target.value, 10);
                            if (!Number.isNaN(val) && val > 0) {
                              handleReasoningBudgetChange(val);
                            }
                          }}
                        />
                        <span className="feature-token-unit">Tokens</span>
                      </div>
                    </div>
                  ) : (
                    <div className="feature-reasoning-level-section">
                      <div className="feature-reasoning-sublabel-group">
                        <label
                          className="settings-label"
                          htmlFor={`feature-reasoning-level-${featureId}`}
                        >
                          {t('settings.llm.reasoning_level')}
                        </label>
                        <span className="feature-field-subhint">
                          {t('settings.llm.reasoning_level_hint', {
                            defaultValue:
                              'Adjust reasoning depth and detail of the thinking process',
                          })}
                        </span>
                      </div>
                      <div className="feature-reasoning-level-controls">
                        <div
                          className="feature-segmented-pills"
                          role="radiogroup"
                          aria-label={t('settings.llm.reasoning_level')}
                        >
                          {supportedLevels.map((lvl) => {
                            const isSelected =
                              (supportedLevels.includes(reasoningLevel as ReasoningEffortLevel)
                                ? reasoningLevel
                                : (supportedLevels[1] ?? supportedLevels[0] ?? 'medium')) === lvl;
                            return (
                              <button
                                key={lvl}
                                type="button"
                                role="radio"
                                aria-checked={isSelected}
                                className={`feature-segmented-pill${isSelected ? ' is-active' : ''}`}
                                onClick={() => handleReasoningLevelChange(lvl)}
                              >
                                {t(`settings.llm.reasoning_level_${lvl}`, { defaultValue: lvl })}
                              </button>
                            );
                          })}
                        </div>
                        <div className="feature-field reasoning-level-wrapper visually-hidden">
                          <Dropdown
                            id={`feature-reasoning-level-${featureId}`}
                            value={
                              supportedLevels.includes(reasoningLevel as ReasoningEffortLevel)
                                ? reasoningLevel
                                : (supportedLevels[1] ?? supportedLevels[0] ?? 'medium')
                            }
                            onChange={(val) => handleReasoningLevelChange(val)}
                            options={supportedLevels.map((lvl) => ({
                              value: lvl,
                              label: t(`settings.llm.reasoning_level_${lvl}`, {
                                defaultValue: lvl,
                              }),
                            }))}
                            style={{ width: '100%' }}
                          />
                        </div>
                      </div>
                    </div>
                  )}
                </div>
              )}
            </div>
          )}

        {supportsTemperature && (
          <div className="feature-card-row feature-card-row-secondary">
            <div className="feature-temperature-row">
              <div className="feature-temperature-label-col">
                <span className="feature-temperature-label" id={temperatureLabelId}>
                  {t('settings.llm.temperature')}
                </span>
                <span className="feature-temperature-subhint">
                  {t('settings.llm.temperature_hint', {
                    defaultValue:
                      'Controls randomness: lower values are focused and deterministic, higher values are more creative',
                  })}
                </span>
              </div>
              <div className="feature-temperature-controls">
                {Math.abs(temperature - 1.0) > 0.001 && (
                  <Button
                    tier="secondary"
                    size="xs"
                    leftIcon={<RotateCcw size={12} />}
                    className="feature-temperature-reset-btn"
                    onClick={() => handleTempChange(1.0)}
                    tooltip={t('settings.llm.reset_temperature', {
                      defaultValue: 'Reset to default 1.0',
                    })}
                    tooltipPos="top"
                    aria-label={t('settings.llm.reset_temperature', {
                      defaultValue: 'Reset to default 1.0',
                    })}
                  >
                    1.0
                  </Button>
                )}
                <Slider
                  id={`feature-temp-slider-${featureId}`}
                  size="sm"
                  className="feature-temperature-slider"
                  min={0}
                  max={2}
                  step={0.05}
                  value={temperature}
                  onChange={(e) => handleTempChange(parseFloat(e.target.value))}
                  aria-label={`${title} ${t('settings.llm.temperature')}`}
                />
                <input
                  id={`feature-temp-${featureId}`}
                  type="number"
                  className="settings-input feature-temperature-number"
                  min={0}
                  max={2}
                  step={0.05}
                  value={temperature}
                  onChange={(e) => {
                    const val = parseFloat(e.target.value);
                    if (!Number.isNaN(val) && val >= 0 && val <= 2) handleTempChange(val);
                  }}
                  aria-label={`${title} ${t('settings.llm.temperature')}`}
                />
              </div>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
