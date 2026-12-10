import type { ApiKeyMeta } from '../../../lib/api-client';
import type { CreateApiKeyPayload } from '../services/keys-api';

export interface ApiKeyDraft {
  id: string;
  name: string;
  plaintextKey: string;
  isActive: boolean;
  accessRestricted: boolean;
  accessAllow: string;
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
