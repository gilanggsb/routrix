<script lang="ts">
  import type { ApiKeyMeta } from '../../../lib/api-client';
  import { buildApiKeyPayload, keyDraftFromMeta } from '../logic/keys-pure';
  import type { CreateApiKeyPayload } from '../services/keys-api';

  interface Props {
    editing: ApiKeyMeta | null;
    busy: boolean;
    onsubmitKey: (payload: CreateApiKeyPayload) => Promise<void>;
    oncancel: () => void;
  }

  let { editing, busy, onsubmitKey, oncancel }: Props = $props();
  let draft = $state(keyDraftFromMeta(null));

  $effect(() => {
    draft = keyDraftFromMeta(editing);
  });

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    const secret = draft.plaintextKey;
    draft.plaintextKey = '';
    await onsubmitKey(buildApiKeyPayload(draft, secret));
  }
</script>

<section class="rx-card" aria-labelledby="key-form-heading">
  <h2 id="key-form-heading">{editing ? `Edit API Key (${editing.id})` : 'Create API Key'}</h2>
  <form class="rx-form-grid" onsubmit={handleSubmit}>
    <div class="rx-field">
      <label for="key-id">Key ID</label>
      <input id="key-id" type="text" bind:value={draft.id} disabled={editing !== null} required />
    </div>
    <div class="rx-field">
      <label for="key-name">Key Name</label>
      <input id="key-name" type="text" bind:value={draft.name} required />
    </div>
    {#if editing === null}
      <div class="rx-field span-all">
        <label for="key-secret">Plaintext API Key (submitted once, encrypted with AES-GCM)</label>
        <input id="key-secret" type="password" bind:value={draft.plaintextKey} required />
      </div>
    {/if}
    <label class="rx-check">
      <input type="checkbox" bind:checked={draft.isActive} />
      <span>Key active</span>
    </label>
    <label class="rx-check">
      <input type="checkbox" bind:checked={draft.accessRestricted} />
      <span>Restrict allowed models</span>
    </label>
    <div class="rx-field span-all">
      <label for="key-allow">Allowed Model Patterns (comma-separated or JSON array, e.g. openai/*,fast)</label>
      <input id="key-allow" type="text" bind:value={draft.accessAllow} placeholder="openai/*,claude/*" />
    </div>
    <div class="rx-actions span-all">
      <button class="rx-btn" type="submit" disabled={busy}>
        {editing ? 'Save Key Metadata' : 'Create Key'}
      </button>
      {#if editing}
        <button class="rx-btn secondary" type="button" onclick={oncancel}>Cancel</button>
      {/if}
    </div>
  </form>
</section>
