export type PrivacyTabId = 'policy' | 'rules' | 'findings';

export interface PrivacyTab {
  id: PrivacyTabId;
  label: string;
}

export const PRIVACY_TABS: ReadonlyArray<PrivacyTab> = [
  { id: 'policy', label: 'Policy' },
  { id: 'rules', label: 'Rules' },
  { id: 'findings', label: 'Findings' }
];

export const DEFAULT_PRIVACY_TAB: PrivacyTabId = 'policy';

/** Read a tab id from a URL hash such as "#rules". Unknown values fall back to Policy. */
export function parsePrivacyTabHash(hash: string): PrivacyTabId {
  const id = hash.replace(/^#/, '');
  return PRIVACY_TABS.find((tab) => tab.id === id)?.id ?? DEFAULT_PRIVACY_TAB;
}

/** The old "#test" link opens the Policy tab with the Try it drawer open. */
export function isPrivacyTryHash(hash: string): boolean {
  return hash.replace(/^#/, '') === 'test';
}

export function privacyTabHash(id: PrivacyTabId): string {
  return `#${id}`;
}

/** Next tab for arrow, Home, and End keys. Returns null for other keys. */
export function nextPrivacyTab(current: PrivacyTabId, key: string): PrivacyTabId | null {
  const index = PRIVACY_TABS.findIndex((tab) => tab.id === current);
  const last = PRIVACY_TABS.length - 1;
  if (key === 'ArrowRight') return PRIVACY_TABS[index >= last ? 0 : index + 1].id;
  if (key === 'ArrowLeft') return PRIVACY_TABS[index <= 0 ? last : index - 1].id;
  if (key === 'Home') return PRIVACY_TABS[0].id;
  if (key === 'End') return PRIVACY_TABS[last].id;
  return null;
}
