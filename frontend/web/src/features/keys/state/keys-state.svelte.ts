import type { ApiKeyMeta } from '../../../lib/api-client';
import { createActionState, isPending } from '../../dashboard/logic/action-runner';
import {
  defaultPrivacyFirewall,
  type PrivacyFirewallConfig
} from '../../settings/logic/privacy-pure';
import {
  buildKeyAccessCatalog,
  CREATE_KEY_KEY,
  createGeneratedKeyAction,
  deleteKeyAction,
  keyActionKey,
  parseAllowList,
  serializeAllowList,
  toggleAllowEntry,
  updateKeyLimitsAction,
  updateKeyMetadataAction,
  type KeyAccessGroup
} from '../logic/keys';
import {
  fetchKeyAccessCatalog,
  listApiKeys,
  fetchGlobalPrivacyPolicy,
  type ApiKeyUpdatePayload
} from '../services/keys-api';

/** Reactive state and CRUD actions for API keys, access allow-lists, and usage limits. */
export class KeysState {
  apiKeys = $state<ApiKeyMeta[]>([]);
  loading = $state(true);
  ui = $state(createActionState());

  showCreateModal = $state(false);
  createdPlaintextKey = $state<string | null>(null);

  accessPickerKeyId = $state<string | null>(null);
  accessCatalogGroups = $state<KeyAccessGroup[]>([]);
  loadingCatalog = $state(false);
  limitsModalKeyId = $state<string | null>(null);
  globalPrivacy = $state<PrivacyFirewallConfig>(defaultPrivacyFirewall());

  accessPickerKey = $derived(
    this.accessPickerKeyId
      ? (this.apiKeys.find((k) => k.id === this.accessPickerKeyId) ?? null)
      : null
  );

  limitsModalKey = $derived(
    this.limitsModalKeyId
      ? (this.apiKeys.find((k) => k.id === this.limitsModalKeyId) ?? null)
      : null
  );

  /** The Create modal saves. Locks that dialog's close and Create only. */
  creating = $derived(isPending(this.ui, CREATE_KEY_KEY));

  /** The open limits modal saves. Locks that dialog's close only. */
  limitsSaving = $derived(
    this.limitsModalKeyId ? isPending(this.ui, keyActionKey(this.limitsModalKeyId, 'limits')) : false
  );

  loadKeys = async (): Promise<void> => {
    this.loading = true;
    const res = await listApiKeys();
    this.loading = false;
    this.apiKeys = res.apiKeys;
    if (res.error) this.ui.errorMsg = res.error;
  };

  createKey = async (name: string): Promise<boolean> => {
    return createGeneratedKeyAction(this.ui, name, async (plaintextKey) => {
      this.showCreateModal = false;
      this.createdPlaintextKey = plaintextKey;
      await this.loadKeys();
    });
  };

  deleteKey = async (id: string): Promise<void> => {
    await deleteKeyAction(this.ui, id, async () => {
      if (this.accessPickerKeyId === id) this.accessPickerKeyId = null;
      if (this.limitsModalKeyId === id) this.limitsModalKeyId = null;
      await this.loadKeys();
    });
  };

  /** Load the global privacy policy first, so the modal opens with it. */
  openLimits = async (key: ApiKeyMeta): Promise<void> => {
    this.globalPrivacy = await fetchGlobalPrivacyPolicy();
    this.limitsModalKeyId = key.id;
  };

  saveLimits = async (key: ApiKeyMeta, payload: ApiKeyUpdatePayload): Promise<string | null> => {
    return updateKeyLimitsAction(this.ui, key, payload, async () => {
      this.limitsModalKeyId = null;
      await this.loadKeys();
    });
  };

  toggleActive = async (key: ApiKeyMeta, nextActive: boolean): Promise<void> => {
    await updateKeyMetadataAction(this.ui, key, { isActive: nextActive }, this.loadKeys, 'active');
  };

  toggleRestrict = async (key: ApiKeyMeta, nextRestricted: boolean): Promise<void> => {
    await updateKeyMetadataAction(this.ui, key, { accessRestricted: nextRestricted }, this.loadKeys, 'restrict');
  };

  openAccessPicker = async (key: ApiKeyMeta): Promise<void> => {
    this.accessPickerKeyId = key.id;
    this.loadingCatalog = true;
    const catalog = await fetchKeyAccessCatalog();
    this.loadingCatalog = false;
    if (catalog.error) this.ui.errorMsg = catalog.error;
    this.accessCatalogGroups = buildKeyAccessCatalog(catalog);
  };

  private async saveAllowList(key: ApiKeyMeta, next: string[]): Promise<void> {
    await updateKeyMetadataAction(
      this.ui,
      key,
      { accessRestricted: true, accessAllow: serializeAllowList(next) },
      this.loadKeys,
      'allow'
    );
  }

  toggleAllowEntry = async (entry: string): Promise<void> => {
    if (!this.accessPickerKey) return;
    const current = parseAllowList(this.accessPickerKey.accessAllow);
    await this.saveAllowList(this.accessPickerKey, toggleAllowEntry(current, entry));
  };

  removeAllowEntry = async (key: ApiKeyMeta, entry: string): Promise<void> => {
    const current = parseAllowList(key.accessAllow);
    const next = current.filter((item) => item.toLowerCase() !== entry.toLowerCase());
    await this.saveAllowList(key, next);
  };

  selectBatch = async (entries: string[]): Promise<void> => {
    if (!this.accessPickerKey) return;
    const next = [...parseAllowList(this.accessPickerKey.accessAllow)];
    for (const entry of entries) {
      if (!next.some((item) => item.toLowerCase() === entry.toLowerCase())) {
        next.push(entry);
      }
    }
    await this.saveAllowList(this.accessPickerKey, next);
  };

  deselectBatch = async (entries: string[]): Promise<void> => {
    if (!this.accessPickerKey) return;
    const removeSet = new Set(entries.map((e) => e.toLowerCase()));
    const current = parseAllowList(this.accessPickerKey.accessAllow);
    const next = current.filter((item) => !removeSet.has(item.toLowerCase()));
    await this.saveAllowList(this.accessPickerKey, next);
  };
}
