import type { DiagnosticsCoreFactsSnapshot, DiagnosticsSnapshot } from '../../types/diagnostics';
import { buildHardwareChecks } from './hardwareChecks';
import { buildInputChecks } from './inputChecks';
import { buildPerformanceMetricCards } from './metricsBuilders';
import { buildModelChecks } from './modelChecks';
import {
  buildHealthSummary,
  buildOverviewCards,
  buildSections,
  collectPinnedIssues,
} from './overviewBuilder';
import { buildRuntimeChecks } from './runtimeChecks';
import type { BuiltChecks, Translate } from './types';

export function buildDiagnosticsSnapshot(
  t: Translate,
  snapshot: DiagnosticsCoreFactsSnapshot
): DiagnosticsSnapshot {
  const checks: BuiltChecks = {
    model: buildModelChecks(t, snapshot),
    input: buildInputChecks(t, snapshot),
    hardware: buildHardwareChecks(t, snapshot),
    runtime: buildRuntimeChecks(t, snapshot),
  };

  const sections = buildSections(t, checks);
  const pinnedIssues = collectPinnedIssues(sections);
  const healthSummary = buildHealthSummary(t, sections, pinnedIssues);
  const overview = buildOverviewCards(t, snapshot, checks);
  const metricCards = buildPerformanceMetricCards(t, snapshot);

  return {
    scannedAt: snapshot.scannedAt,
    healthSummary,
    pinnedIssues,
    overview,
    sections,
    metricCards,
    runtimeEnvironment: snapshot.runtimeEnvironment,
    hardware: snapshot.hardware,
    liveTranscription: snapshot.liveTranscription,
    coreSnapshot: snapshot,
  };
}
