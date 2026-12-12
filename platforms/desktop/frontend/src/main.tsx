import React from 'react';
import ReactDOM from 'react-dom/client';
import './i18n';
import './styles/index.css';
import { ContextMenuProvider } from './components/context-menu/ContextMenuProvider';
import { ErrorBoundary } from './components/ErrorBoundary';
import { logger } from './utils/logger';

// Global error handlers — log unhandled errors for diagnostics
window.addEventListener('unhandledrejection', (event) => {
  logger.error('[Global] Unhandled promise rejection:', event.reason);
});
window.addEventListener('error', (event) => {
  logger.error('[Global] Uncaught error:', event.error);
});

const isCaptionWindow = window.location.search.includes('window=caption');
const isVoiceTypingWindow = window.location.search.includes('window=voice-typing');
const RootComponent = isVoiceTypingWindow
  ? React.lazy(() =>
      import('./components/VoiceTypingOverlay').then(({ VoiceTypingOverlay }) => ({
        default: VoiceTypingOverlay,
      }))
    )
  : isCaptionWindow
    ? React.lazy(() =>
        import('./components/CaptionWindow').then(({ CaptionWindow }) => ({
          default: CaptionWindow,
        }))
      )
    : React.lazy(() => import('./App'));

async function start() {
  if (import.meta.env.DEV) {
    await import('./exposeDevTools');
  }

  ReactDOM.createRoot(document.getElementById('root') as HTMLElement).render(
    <React.StrictMode>
      <ErrorBoundary>
        <ContextMenuProvider>
          <React.Suspense fallback={null}>
            <RootComponent />
          </React.Suspense>
        </ContextMenuProvider>
      </ErrorBoundary>
    </React.StrictMode>
  );
}

void start();
