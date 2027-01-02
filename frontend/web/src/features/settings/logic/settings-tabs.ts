import type {
  PricingSyncFormValues,
  ProbeModelFormValues,
  SettingsFormValues
} from './settings-pure';
import type { MonitoringRetentionValues } from './monitoring-retention-pure';

export type SettingsTab = 'general' | 'data' | 'security';

export interface SettingsTabMeta {
  id: SettingsTab;
  label: string;
}

export const SETTINGS_TABS: ReadonlyArray<SettingsTabMeta> = [
  { id: 'general', label: 'General' },
  { id: 'data', label: 'Data & Sync' },
  { id: 'security', label: 'Security & System' }
];

export const DEFAULT_SETTINGS_TAB: SettingsTab = 'general';

/** Parse `?tab=` from location search; unknown values fall back to `general`. */
export function parseSettingsTab(search: string): SettingsTab {
  const params = new URLSearchParams(search);
  const raw = params.get('tab');
  return SETTINGS_TABS.find((t) => t.id === raw)?.id ?? DEFAULT_SETTINGS_TAB;
}

/** Build query string for a Settings tab (`''` for default `general`). */
export function settingsTabQuery(tab: SettingsTab): string {
  return tab === DEFAULT_SETTINGS_TAB ? '' : `?tab=${tab}`;
}

/** Keyboard navigation across Settings tabs (`ArrowLeft`, `ArrowRight`, `Home`, `End`). */
export function nextSettingsTab(current: SettingsTab, key: string): SettingsTab | null {
  const index = SETTINGS_TABS.findIndex((t) => t.id === current);
  const last = SETTINGS_TABS.length - 1;
  if (key === 'ArrowRight') return SETTINGS_TABS[index >= last ? 0 : index + 1].id;
  if (key === 'ArrowLeft') return SETTINGS_TABS[index <= 0 ? last : index - 1].id;
  if (key === 'Home') return SETTINGS_TABS[0].id;
  if (key === 'End') return SETTINGS_TABS[last].id;
  return null;
}

export interface SettingsDraftBundle {
  config: SettingsFormValues;
  monitoring: MonitoringRetentionValues;
  pricing: PricingSyncFormValues;
  probe?: ProbeModelFormValues;
}

export function computeDirtyTabs(
  saved: SettingsDraftBundle,
  draft: SettingsDraftBundle
): Record<SettingsTab, boolean> {
  const generalDirty =
    draft.config.fallbackStrategy !== saved.config.fallbackStrategy ||
    draft.config.upstreamHandshakeTimeoutSecs !== saved.config.upstreamHandshakeTimeoutSecs ||
    draft.config.upstreamIdleTimeoutSecs !== saved.config.upstreamIdleTimeoutSecs;
  const monitoringDirty =
    draft.monitoring.flushMinutes !== saved.monitoring.flushMinutes ||
    draft.monitoring.retentionHours !== saved.monitoring.retentionHours;
  const pricingDirty =
    draft.pricing.pricingSyncEnabled !== saved.pricing.pricingSyncEnabled ||
    draft.pricing.pricingSyncIntervalHours !== saved.pricing.pricingSyncIntervalHours;
  const probeDirty = Boolean(
    saved.probe &&
      draft.probe &&
      (draft.probe.enabled !== saved.probe.enabled ||
        draft.probe.dailyCheck !== saved.probe.dailyCheck ||
        draft.probe.source !== saved.probe.source ||
        draft.probe.customSourceUrl !== saved.probe.customSourceUrl ||
        draft.probe.localDir !== saved.probe.localDir)
  );

  return {
    general: generalDirty,
    data: monitoringDirty || pricingDirty || probeDirty,
    security: false
  };
}
