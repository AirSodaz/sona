import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { defaultSyncScopeConfig } from '../../../../types/sync';
import { SyncScopeMatrix } from '../SyncScopeMatrix';
import { matchedScopeTemplate, SYNC_MODULES, scopeFromTemplate } from '../syncScope';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) => {
      const value = String(options?.defaultValue ?? key);
      return value.replace(/{{(\w+)}}/g, (_match, token: string) => String(options?.[token] ?? ''));
    },
    i18n: { language: 'en' },
  }),
}));

describe('SyncScopeMatrix', () => {
  it('hides retired generalSettings and syncActiveEngineSelections switches and renders 7 modules', () => {
    const scope = defaultSyncScopeConfig('standard');
    const { container } = render(
      <SyncScopeMatrix value={scope} onChange={vi.fn()} collapsibleDetails defaultDetailsOpen />
    );

    expect(SYNC_MODULES).toHaveLength(7);
    expect(container.querySelector('#sync-scope-module-generalSettings')).toBeNull();
    expect(container.querySelector('#sync-scope-module-syncActiveEngineSelections')).toBeNull();
    expect(container.querySelectorAll('[id^="sync-scope-module-"]')).toHaveLength(7);
    expect(screen.getByText(/5\/7 modules · 2\/4 keys/)).toBeDefined();
  });

  it('matches standard/full/privacy templates even when legacy retired flags are true', () => {
    const legacyStandard = {
      ...defaultSyncScopeConfig('standard'),
      generalSettings: true,
      syncActiveEngineSelections: true,
    };
    const legacyFull = {
      ...defaultSyncScopeConfig('full'),
      generalSettings: true,
      syncActiveEngineSelections: true,
    };
    const legacyPrivacy = {
      ...scopeFromTemplate('privacy'),
      generalSettings: true,
      syncActiveEngineSelections: true,
    };

    expect(matchedScopeTemplate(legacyStandard)).toBe('standard');
    expect(matchedScopeTemplate(legacyFull)).toBe('full');
    expect(matchedScopeTemplate(legacyPrivacy)).toBe('privacy');

    const onChange = vi.fn();
    render(
      <SyncScopeMatrix
        value={legacyStandard}
        committedScope={defaultSyncScopeConfig('standard')}
        onChange={onChange}
      />
    );
    expect(screen.getByText('Current')).toBeDefined();

    fireEvent.click(screen.getByRole('button', { name: /Full/i }));
    expect(onChange).toHaveBeenCalledWith(defaultSyncScopeConfig('full'));
  });

  it('does not highlight any preset card as Current when committedScope is a custom scope', () => {
    const customCommitted = {
      ...defaultSyncScopeConfig('standard'),
      mediaServers: true,
    };
    render(
      <SyncScopeMatrix
        value={defaultSyncScopeConfig('full')}
        committedScope={customCommitted}
        committedPreset="standard"
        onChange={vi.fn()}
      />
    );

    expect(screen.queryByText('Current')).toBeNull();
  });
});
