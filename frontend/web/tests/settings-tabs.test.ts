import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

import {
  DEFAULT_SETTINGS_TAB,
  SETTINGS_TABS,
  computeDirtyTabs,
  nextSettingsTab,
  parseSettingsTab,
  settingsTabQuery,
  type SettingsDraftBundle
} from '../src/features/settings/logic/settings-tabs.ts';

describe('settings-tabs', () => {
  it('parses known ?tab= values and falls back to general for unknown or empty', () => {
    assert.equal(parseSettingsTab(''), DEFAULT_SETTINGS_TAB);
    assert.equal(parseSettingsTab('?tab=general'), 'general');
    assert.equal(parseSettingsTab('?tab=data'), 'data');
    assert.equal(parseSettingsTab('?tab=security'), 'security');
    assert.equal(parseSettingsTab('?tab=foo'), 'general');
  });

  it('builds tab query string cleanly', () => {
    assert.equal(settingsTabQuery('general'), '');
    assert.equal(settingsTabQuery('data'), '?tab=data');
    assert.equal(settingsTabQuery('security'), '?tab=security');
  });

  it('navigates tabs with ArrowLeft, ArrowRight, Home, and End', () => {
    assert.equal(SETTINGS_TABS.length, 3);
    assert.equal(nextSettingsTab('general', 'ArrowRight'), 'data');
    assert.equal(nextSettingsTab('security', 'ArrowRight'), 'general');
    assert.equal(nextSettingsTab('general', 'ArrowLeft'), 'security');
    assert.equal(nextSettingsTab('data', 'Home'), 'general');
    assert.equal(nextSettingsTab('general', 'End'), 'security');
    assert.equal(nextSettingsTab('general', 'Enter'), null);
  });

  it('tracks dirty state per tab and clears when draft matches saved', () => {
    const saved: SettingsDraftBundle = {
      config: {
        fallbackStrategy: 'fallback',
        upstreamHandshakeTimeoutSecs: 60,
        upstreamIdleTimeoutSecs: 120
      },
      monitoring: { flushMinutes: 5, retentionHours: 24 },
      pricing: { pricingSyncEnabled: true, pricingSyncIntervalHours: 24 }
    };
    assert.deepEqual(computeDirtyTabs(saved, structuredClone(saved)), {
      general: false,
      data: false,
      security: false
    });

    const dirtyGeneral = structuredClone(saved);
    dirtyGeneral.config.upstreamHandshakeTimeoutSecs = 120;
    assert.deepEqual(computeDirtyTabs(saved, dirtyGeneral), {
      general: true,
      data: false,
      security: false
    });

    const dirtyData = structuredClone(saved);
    dirtyData.monitoring.flushMinutes = 15;
    assert.deepEqual(computeDirtyTabs(saved, dirtyData), {
      general: false,
      data: true,
      security: false
    });
  });
});
