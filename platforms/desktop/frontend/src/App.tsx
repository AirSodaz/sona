import type React from 'react';
import { lazy, Suspense, useCallback, useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { CreateWorkspacePanel } from './components/CreateWorkspacePanel';
import { ErrorDialog } from './components/ErrorDialog';
import { FirstRunGuide } from './components/FirstRunGuide';
import { GlobalDialog } from './components/GlobalDialog';
import { SettingsIcon } from './components/Icons';
import { NotificationCenter } from './components/NotificationCenter';
import { ProjectSelectorDropdown } from './components/ProjectSelectorDropdown';
import { ProjectsView } from './components/ProjectsView';
import { SyncHeaderPill } from './components/SyncHeaderPill';
import type { ModelScenario } from './components/settings/SettingsModelsTab';
import { preloadAllSettingsTabs, preloadSettingsTab } from './components/settings/settingsLoaders';
import { TabNavigation } from './components/TabNavigation';
import { TranscriptionOptions } from './components/TranscriptionOptions';
import { WindowControls } from './components/titlebar/WindowControls';
import { WindowResizeHandles } from './components/titlebar/WindowResizeHandles';
import { openWindowSystemMenu } from './components/titlebar/windowSystemMenu';
import { ToolsView } from './components/tools/ToolsView';
import { TranscriptWorkbench } from './components/transcript/TranscriptWorkbench';
import { IconButton } from './components/ui/Button';
import { TranscriptSessionProvider } from './contexts/TranscriptSessionContext';
import { useAgentControlSync } from './hooks/useAgentControlSync';
import { useAppInitialization } from './hooks/useAppInitialization';
import { useAutoSaveTranscript } from './hooks/useAutoSaveTranscript';
import { useAutoUpdateCheck } from './hooks/useAutoUpdateCheck';
import { useCaptionSession } from './hooks/useCaptionSession';
import { useNumberStepperHoverEffect } from './hooks/useNumberStepperHoverEffect';
import { useTranscriptionServiceSync } from './hooks/useTranscriptionServiceSync';
import { useTrayHandling } from './hooks/useTrayHandling';
import { useWindowChromeState } from './hooks/useWindowChromeState';
import { captionWindowService } from './services/captionWindowService';
import { diagnosticsService } from './services/diagnosticsService';
import { buildLlmConfigPatch, createLlmSettings } from './services/llm/state';
import { useAppUpdaterStore } from './stores/appUpdaterStore';
import { useBatchQueueStore } from './stores/batchQueueStore';
import { useConfigStore, useLlmAssistantConfig, useSetConfig } from './stores/configStore';
import { useOnboardingStore } from './stores/onboardingStore';
// import { LiveCaptionOverlay } from './components/LiveCaptionOverlay';
import { useToolsStore } from './stores/toolsStore';
import { useTranscriptRuntimeStore } from './stores/transcriptRuntimeStore';
import { selectCreateBoundSessionId, useTranscriptStore } from './stores/transcriptStore';
import type { SettingsTab } from './types/settings';
import type { ToolId } from './types/tools';
import type { LlmProvider } from './types/transcript';
import { logger } from './utils/logger';
import { getSettingsPerfErrorDetail, markSettingsPerf } from './utils/settingsPerf';

let settingsModulePromise: Promise<typeof import('./components/Settings')> | null = null;

function loadSettingsModule() {
  if (!settingsModulePromise) {
    settingsModulePromise = import('./components/Settings');
  }

  return settingsModulePromise;
}

const SettingsModal = lazy(async () => {
  const module = await loadSettingsModule();
  return { default: module.Settings };
});

const DiagnosticsPanel = lazy(async () => {
  const module = await import('./components/DiagnosticsModal');
  return { default: module.DiagnosticsModal };
});

const RecoveryCenterPanel = lazy(async () => {
  const module = await import('./components/RecoveryCenterModal');
  return { default: module.RecoveryCenterModal };
});

const ReleaseNotesPanel = lazy(async () => {
  const module = await import('./components/ReleaseNotesModal');
  return { default: module.ReleaseNotesModal };
});

const ProviderDetailsPanel = lazy(async () => {
  const module = await import('./components/settings/llm/ProviderDetailsModal');
  return { default: module.ProviderDetailsModal };
});

type ActivePanelModal =
  | { kind: 'diagnostics'; origin: 'settings' | 'standalone' }
  | { kind: 'provider_details'; origin: 'settings'; provider: LlmProvider }
  | null;

function App(): React.JSX.Element | null {
  const [isSettingsOpen, setIsSettingsOpen] = useState(false);
  const [shouldPrewarmSettings, setShouldPrewarmSettings] = useState(false);
  const isReleaseNotesModalOpen = useAppUpdaterStore((state) => state.releaseNotesModal !== null);
  const [isDiagnosticsOpen, setIsDiagnosticsOpen] = useState(false);
  const [diagnosticsReturnPending, setDiagnosticsReturnPending] = useState(false);
  const [diagnosticsScanTrigger, setDiagnosticsScanTrigger] = useState(0);
  const [isRecoveryCenterOpen, setIsRecoveryCenterOpen] = useState(false);
  const [settingsInitialTab, setSettingsInitialTab] = useState<SettingsTab>('general');
  const [settingsInitialModelScenario, setSettingsInitialModelScenario] = useState<
    ModelScenario | undefined
  >(undefined);
  const [settingsSubTabRequestId, setSettingsSubTabRequestId] = useState<number>(0);
  const [activePanelModal, setActivePanelModal] = useState<ActivePanelModal>(null);
  const mode = useTranscriptRuntimeStore((state) => state.mode);
  const setMode = useTranscriptRuntimeStore((state) => state.setMode);
  const isProjectsMode = mode === 'projects';
  const ingestionFocus = useTranscriptRuntimeStore((state) => state.ingestionFocus);
  const isRecording = useTranscriptRuntimeStore((state) => state.isRecording);
  const activeBatchItemId = useBatchQueueStore((state) => state.activeItemId);
  const createBoundSessionId = useTranscriptStore((state) =>
    selectCreateBoundSessionId(state, activeBatchItemId)
  );
  const reopenOnboarding = useOnboardingStore((state) => state.reopen);
  const isOnboardingOpen = useOnboardingStore((state) => state.isOpen);

  const { t } = useTranslation();
  const llmConfig = useLlmAssistantConfig();
  const updateConfig = useSetConfig();
  const windowChrome = useWindowChromeState();
  const hasCustomWindowControls = windowChrome.platform !== 'macos';

  // Run application initialization logic
  const { isLoaded } = useAppInitialization();

  // Initialize auto-save hook
  useAutoSaveTranscript();

  // Run shared updater auto-check once per session when enabled
  useAutoUpdateCheck(isLoaded);

  // Keep TranscriptionService synced and preloaded in background
  useTranscriptionServiceSync();

  // Dedicated background caption session lifecycle and window synchronization
  const isCaptionMode = useTranscriptRuntimeStore((state) => state.isCaptionMode);
  const appConfig = useConfigStore((state) => state.config);
  useCaptionSession(appConfig, isCaptionMode);

  const lockWindow = appConfig.lockWindow ?? false;
  const alwaysOnTop = appConfig.alwaysOnTop ?? true;
  useEffect(() => {
    captionWindowService.setClickThrough(lockWindow).catch(logger.error);
    captionWindowService.setAlwaysOnTop(alwaysOnTop).catch(logger.error);
  }, [lockWindow, alwaysOnTop]);

  useNumberStepperHoverEffect();

  const preloadSettings = useCallback((tab: SettingsTab = 'general') => {
    void preloadSettingsTab(tab);
  }, []);

  const preloadAllSettings = useCallback(() => {
    markSettingsPerf('settings.preload.all.start');
    void loadSettingsModule()
      .then(() => preloadAllSettingsTabs())
      .then(() => {
        markSettingsPerf('settings.preload.all.end');
        markSettingsPerf('settings.prewarm.hidden.request');
        setShouldPrewarmSettings(true);
      })
      .catch((error) => {
        markSettingsPerf('settings.preload.all.fail', getSettingsPerfErrorDetail(error));
      });
  }, []);

  const setPreloadedSettingsInitialTab = useCallback(
    (tab: SettingsTab) => {
      preloadSettings(tab);
      setSettingsInitialTab(tab);
    },
    [preloadSettings]
  );

  // Handle tray events
  useTrayHandling(setIsSettingsOpen, setPreloadedSettingsInitialTab);

  // Synchronize background Agent / MCP lifecycle events
  useAgentControlSync();
  useEffect(() => {
    if (!isLoaded) return;

    preloadAllSettings();
  }, [isLoaded, preloadAllSettings]);

  const openDefaultSettings = () => {
    markSettingsPerf('settings.open.default.click', { tab: 'general', source: 'header' });
    preloadSettings('general');
    setSettingsInitialTab('general');
    setSettingsInitialModelScenario(undefined);
    setIsSettingsOpen(true);
  };

  const openSettingsTab = (tab: SettingsTab, options?: { modelScenario?: ModelScenario }) => {
    markSettingsPerf('settings.open.tab.click', { tab });
    preloadSettings(tab);
    setActivePanelModal((current) => (current?.origin === 'settings' ? null : current));
    setSettingsInitialTab(tab);
    if (tab === 'models' && options?.modelScenario) {
      setSettingsInitialModelScenario(options.modelScenario);
      setSettingsSubTabRequestId((prev) => prev + 1);
    } else {
      setSettingsInitialModelScenario(undefined);
    }
    setIsSettingsOpen(true);
  };

  const openSettingsTabRef = useRef(openSettingsTab);
  openSettingsTabRef.current = openSettingsTab;

  useEffect(() => {
    const handleOpenSettingsTab = (event: Event) => {
      const detail = (event as CustomEvent<{ tab?: SettingsTab; subTab?: string }>).detail;
      const tab = detail?.tab ?? 'models';
      if (tab === 'dashboard') {
        setIsSettingsOpen(false);
        useTranscriptRuntimeStore.getState().setMode('projects');
        queueMicrotask(() => {
          window.dispatchEvent(
            new CustomEvent('sona:open-dashboard', { detail: { tab: 'overview' } })
          );
        });
        return;
      }
      const modelScenario =
        tab === 'models' && (detail?.subTab === 'live' || detail?.subTab === 'batch')
          ? detail.subTab
          : undefined;
      openSettingsTabRef.current(tab, modelScenario ? { modelScenario } : undefined);
    };
    window.addEventListener('sona:open-settings-tab', handleOpenSettingsTab);
    return () => window.removeEventListener('sona:open-settings-tab', handleOpenSettingsTab);
  }, []);

  const openSettingsTabFromDiagnostics = (tab: SettingsTab) => {
    setDiagnosticsReturnPending(true);
    closeDiagnostics();
    openSettingsTab(tab);
  };

  const openDiagnostics = () => {
    const origin = isSettingsOpen ? 'settings' : 'standalone';
    setDiagnosticsReturnPending(false);
    setDiagnosticsScanTrigger((prev) => prev + 1);
    setActivePanelModal({
      kind: 'diagnostics',
      origin,
    });
    if (origin === 'standalone') {
      setIsDiagnosticsOpen(true);
    }
  };

  const returnToDiagnosticsFromSettings = () => {
    setDiagnosticsReturnPending(false);
    setDiagnosticsScanTrigger((prev) => prev + 1);
    setActivePanelModal({
      kind: 'diagnostics',
      origin: 'settings',
    });
  };

  const closeDiagnostics = () => {
    setIsDiagnosticsOpen(false);
    setActivePanelModal((current) => (current?.kind === 'diagnostics' ? null : current));
  };

  const openProviderDetailsFromSettings = (provider?: LlmProvider) => {
    const nextProvider = provider ?? llmConfig.llmSettings?.activeProvider ?? 'open_ai';
    setActivePanelModal({
      kind: 'provider_details',
      origin: 'settings',
      provider: nextProvider,
    });
  };

  const handlePanelBack = () => {
    setActivePanelModal(null);
  };

  const openRecoveryCenter = () => {
    setIsRecoveryCenterOpen(true);
  };

  const openAutomationSettings = () => {
    setIsSettingsOpen(false);
    useToolsStore.getState().setActiveTool('automation');
    setMode('tools');
  };

  const openToolFromDiagnostics = (toolId: ToolId) => {
    setIsSettingsOpen(false);
    setDiagnosticsReturnPending(false);
    setIsDiagnosticsOpen(false);
    setActivePanelModal((current) => (current?.kind === 'diagnostics' ? null : current));
    useToolsStore.getState().setActiveTool(toolId);
    setMode('tools');
  };

  const runFirstRunSetupFromDiagnostics = () => {
    closeDiagnostics();
    reopenOnboarding(diagnosticsService.getResumeOnboardingStep(), 'startup');
  };

  const closeTranscriptSession = () => {
    const activeBatchId = useBatchQueueStore.getState().activeItemId;
    const transcriptState = useTranscriptStore.getState();
    if (
      transcriptState.createBatchAdhocSessionId &&
      createBoundSessionId === transcriptState.createBatchAdhocSessionId
    ) {
      transcriptState.closeBatchAdhocDraft(transcriptState.createBatchAdhocSessionId);
      return;
    }
    if (activeBatchId && createBoundSessionId === activeBatchId) {
      useBatchQueueStore.getState().setActiveItem(null);
      return;
    }
    transcriptState.clearTranscriptSession(createBoundSessionId, { clearAudio: true });
  };

  if (!isLoaded) {
    return null; // Wait for config and onboarding state to load
  }

  const isToolsMode = mode === 'tools';

  const handleHeaderContextMenu = (event: React.MouseEvent<HTMLElement>) => {
    if (windowChrome.platform === 'macos') {
      return;
    }
    const target = event.target as HTMLElement | null;
    if (!target?.hasAttribute('data-tauri-drag-region')) {
      return;
    }
    event.preventDefault();
    openWindowSystemMenu(event.screenX, event.screenY, t, windowChrome.platform);
  };

  const appMainClassName = [
    'app-main',
    isProjectsMode ? 'app-main--projects' : isToolsMode ? 'app-main--tools' : 'app-main--workspace',
  ].join(' ');
  return (
    <div className="app">
      <a href="#main-content" className="skip-link">
        {t('common.skip_to_content')}
      </a>
      {/* Header */}
      <header className="app-header" data-tauri-drag-region onContextMenu={handleHeaderContextMenu}>
        <div className="app-logo" data-tauri-drag-region>
          <img
            src="/sona.svg"
            alt="Sona"
            className="app-logo-img"
            width={28}
            height={28}
            data-tauri-drag-region
          />
          <ProjectSelectorDropdown onOpenProjects={() => setMode('projects')} />
        </div>

        <TabNavigation />

        <div className="header-actions" data-tauri-drag-region>
          <SyncHeaderPill onOpenSyncSettings={() => openSettingsTab('sync')} />
          <NotificationCenter
            onOpenRecoveryCenter={openRecoveryCenter}
            onOpenAutomationSettings={openAutomationSettings}
            onOpenSettingsTab={openSettingsTab}
            onOpenDiagnostics={openDiagnostics}
          />
          <IconButton
            tier="ghost"
            size="md"
            icon={<SettingsIcon />}
            onClick={openDefaultSettings}
            onPointerEnter={() => preloadSettings('general')}
            onFocus={() => preloadSettings('general')}
            tooltipPos="bottom-left"
            aria-label={t('header.settings')}
          />
          {hasCustomWindowControls && (
            <>
              <span className="header-window-divider" aria-hidden="true" />
              <div className="window-controls-spacer" aria-hidden="true" />
            </>
          )}
        </div>
      </header>

      {/* Main Content */}
      <main id="main-content" className={appMainClassName}>
        <div
          id="projects-mode-shell"
          className="projects-mode-shell"
          style={{ display: isProjectsMode ? undefined : 'none' }}
        >
          <ProjectsView isActive={isProjectsMode} />
        </div>
        <div
          id="tools-mode-shell"
          className="tools-mode-shell"
          style={{ display: isToolsMode ? undefined : 'none' }}
        >
          <ToolsView isActive={isToolsMode} />
        </div>
        <div
          id="workspace-mode-shell"
          className="workspace-mode-shell"
          style={{ display: !isProjectsMode && !isToolsMode ? undefined : 'none' }}
        >
          <div className="panel-container">
            {/* Left Panel - Input */}
            <div className="panel panel-left">
              <div className="panel-content">
                <CreateWorkspacePanel />
              </div>
              <div className="panel-footer">
                <TranscriptionOptions
                  surface={ingestionFocus}
                  disabled={ingestionFocus === 'live' && isRecording}
                />
              </div>
            </div>

            {/* Right Panel - Editor */}
            <div className="panel panel-right">
              <TranscriptSessionProvider
                sessionId={createBoundSessionId}
                isActive={!isProjectsMode && !isToolsMode}
              >
                <TranscriptWorkbench
                  onClose={closeTranscriptSession}
                  isActive={!isProjectsMode && !isToolsMode}
                />
              </TranscriptSessionProvider>
            </div>
          </div>
        </div>
      </main>

      {/* Live Caption Overlay - rendered at app level to survive tab switches */}
      {/* {isCaptionMode && isRecording && <LiveCaptionOverlay />} */}

      {/* Settings Modal */}
      {isSettingsOpen || shouldPrewarmSettings ? (
        <Suspense fallback={null}>
          <SettingsModal
            isOpen={isSettingsOpen}
            prewarm={shouldPrewarmSettings && !isSettingsOpen}
            onClose={() => {
              setIsSettingsOpen(false);
              setDiagnosticsReturnPending(false);
              setSettingsInitialModelScenario(undefined);
            }}
            initialTab={isSettingsOpen ? settingsInitialTab : 'general'}
            initialModelScenario={isSettingsOpen ? settingsInitialModelScenario : undefined}
            initialSubTabRequestId={settingsSubTabRequestId}
            onOpenDiagnostics={openDiagnostics}
            onOpenLlmProviderDetails={openProviderDetailsFromSettings}
            showDiagnosticsReturnBar={diagnosticsReturnPending}
            onReturnToDiagnostics={returnToDiagnosticsFromSettings}
            onDismissDiagnosticsReturn={() => setDiagnosticsReturnPending(false)}
          />
        </Suspense>
      ) : null}
      {isDiagnosticsOpen || activePanelModal?.kind === 'diagnostics' ? (
        <Suspense fallback={null}>
          <DiagnosticsPanel
            isOpen={isDiagnosticsOpen || activePanelModal?.kind === 'diagnostics'}
            origin={
              activePanelModal?.kind === 'diagnostics' ? activePanelModal.origin : 'standalone'
            }
            onBack={
              activePanelModal?.kind === 'diagnostics' && activePanelModal.origin === 'settings'
                ? handlePanelBack
                : undefined
            }
            onClose={closeDiagnostics}
            onOpenSettingsTab={openSettingsTabFromDiagnostics}
            onOpenTool={openToolFromDiagnostics}
            onRunFirstRunSetup={runFirstRunSetupFromDiagnostics}
            scanTrigger={diagnosticsScanTrigger}
          />
        </Suspense>
      ) : null}
      {activePanelModal?.kind === 'provider_details' ? (
        <Suspense fallback={null}>
          <ProviderDetailsPanel
            provider={activePanelModal.provider}
            config={llmConfig}
            isOpen={true}
            origin="settings"
            onBack={handlePanelBack}
            onClose={() => setActivePanelModal(null)}
            applyLlmSettings={(nextLlmSettings) => {
              updateConfig(buildLlmConfigPatch(nextLlmSettings ?? createLlmSettings()));
            }}
            t={(key) => t(key)}
          />
        </Suspense>
      ) : null}
      {isRecoveryCenterOpen ? (
        <Suspense fallback={null}>
          <RecoveryCenterPanel
            isOpen={isRecoveryCenterOpen}
            onClose={() => setIsRecoveryCenterOpen(false)}
          />
        </Suspense>
      ) : null}
      {isReleaseNotesModalOpen && !isOnboardingOpen ? (
        <Suspense fallback={null}>
          <ReleaseNotesPanel />
        </Suspense>
      ) : null}
      <GlobalDialog />
      <ErrorDialog />
      <FirstRunGuide />
      <WindowControls
        platform={windowChrome.platform}
        isMaximized={windowChrome.isMaximized}
        isFullscreen={windowChrome.isFullscreen}
        minimizeHovered={windowChrome.minimizeHovered}
        minimizePressed={windowChrome.minimizePressed}
        maximizeHovered={windowChrome.maximizeHovered}
        maximizePressed={windowChrome.maximizePressed}
        closeHovered={windowChrome.closeHovered}
        closePressed={windowChrome.closePressed}
      />
      <WindowResizeHandles
        visible={
          windowChrome.platform === 'linux' &&
          !windowChrome.isMaximized &&
          !windowChrome.isFullscreen
        }
      />
    </div>
  );
}

export default App;
