import type { ApiKeyMeta } from '../../../lib/api-client';
import {
  buildModelPickerCatalog,
  filterModelPickerGroups,
  matchesModelPickerSearch,
  type ModelPickerGroup
} from '../../dashboard/logic/model-picker.ts';
import { generateUniqueEntityId } from '../../providers/logic/providers-pure.ts';
import type { CreateApiKeyPayload } from '../services/keys-api.ts';

export type KeyAccessGroup = ModelPickerGroup;
export const matchesKeyAccessSearch = matchesModelPickerSearch;
export const buildKeyAccessCatalog = buildModelPickerCatalog;
export const filterKeyAccessGroups = filterModelPickerGroups;

export interface ApiKeyDraft {
  id: string;
  name: string;
  plaintextKey: string;
  isActive: boolean;
  accessRestricted: boolean;
  accessAllow: string;
}

/** Generate a unique API key metadata ID. */
export function generateUniqueKeyId(): string {
  return generateUniqueEntityId('key');
}

/** Generate a cryptographically random `sk-...` client API key. */
export function generatePlaintextApiKey(): string {
  const bytes = new Uint8Array(18);
  if (typeof globalThis.crypto?.getRandomValues === 'function') {
    globalThis.crypto.getRandomValues(bytes);
  } else {
    for (let i = 0; i < bytes.length; i += 1) {
      bytes[i] = Math.floor(Math.random() * 256);
    }
  }
  const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
  return `sk-${hex.slice(0, 12)}-${hex.slice(12, 24)}-${hex.slice(24)}`;
}

/** Parse comma-separated or JSON array `accessAllow` string into deduplicated entries. */
export function parseAllowList(accessAllow: string | null | undefined): string[] {
  if (!accessAllow) return [];
  const trimmed = accessAllow.trim();
  if (!trimmed) return [];

  let rawItems: string[] = [];
  if (trimmed.startsWith('[')) {
    try {
      const parsed: unknown = JSON.parse(trimmed);
      if (Array.isArray(parsed)) {
        rawItems = parsed.filter((item): item is string => typeof item === 'string');
      }
    } catch {
      rawItems = trimmed.split(',');
    }
  } else {
    rawItems = trimmed.split(',');
  }

  const seen = new Set<string>();
  const result: string[] = [];
  for (const item of rawItems) {
    const clean = item.trim();
    if (!clean) continue;
    const key = clean.toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    result.push(clean);
  }
  return result;
}

/** Serialize allowed entries back into backend `accessAllow` string (or null when empty). */
export function serializeAllowList(entries: ReadonlyArray<string>): string | null {
  const seen = new Set<string>();
  const clean: string[] = [];
  for (const entry of entries) {
    const trimmed = entry.trim();
    if (!trimmed) continue;
    const key = trimmed.toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    clean.push(trimmed);
  }
  return clean.length > 0 ? clean.join(',') : null;
}

/** Toggle a single entry inside an allow list (case-insensitive). */
export function toggleAllowEntry(entries: ReadonlyArray<string>, target: string): string[] {
  const clean = target.trim();
  if (!clean) return [...entries];
  const lower = clean.toLowerCase();
  const exists = entries.some((entry) => entry.toLowerCase() === lower);
  return exists
    ? entries.filter((entry) => entry.toLowerCase() !== lower)
    : [...entries, clean];
}

/** Format key `createdAt` timestamp for display. */
export function formatKeyCreatedDate(iso: string): string {
  const parsed = new Date(iso);
  if (Number.isNaN(parsed.getTime())) return iso || '-';
  return parsed.toLocaleDateString();
}

/** Build form draft state from existing API key metadata or defaults. */
export function keyDraftFromMeta(editing: ApiKeyMeta | null): ApiKeyDraft {
  if (!editing) {
    return {
      id: '',
      name: '',
      plaintextKey: '',
      isActive: true,
      accessRestricted: false,
      accessAllow: ''
    };
  }
  return {
    id: editing.id,
    name: editing.name,
    plaintextKey: '',
    isActive: editing.isActive,
    accessRestricted: editing.accessRestricted,
    accessAllow: editing.accessAllow ?? ''
  };
}

/** Build trimmed API payload for key creation/metadata update, passing captured plaintext secret explicitly. */
export function buildApiKeyPayload(
  draft: ApiKeyDraft,
  secretPlaintextKey: string
): CreateApiKeyPayload {
  const trimmedAllow = draft.accessAllow.trim();
  return {
    id: draft.id.trim(),
    name: draft.name.trim(),
    plaintextKey: secretPlaintextKey.trim(),
    isActive: draft.isActive,
    accessRestricted: draft.accessRestricted,
    accessAllow: trimmedAllow ? trimmedAllow : null
  };
}
