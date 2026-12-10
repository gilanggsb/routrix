<script lang="ts">
  import type { ApiKeyMeta } from '../../../lib/api-client';
  import type { CreateApiKeyPayload } from '../services/keys-api';

  interface Props {
    editing: ApiKeyMeta | null;
    busy: boolean;
    onsubmitKey: (payload: CreateApiKeyPayload) => Promise<void>;
    oncancel: () => void;
  }

  let { editing, busy, onsubmitKey, oncancel }: Props = $props();

  let keyId = $state('');
  let keyName = $state('');
  let plaintextKey = $state('');
  let isActive = $state(true);
  let accessRestricted = $state(false);
  let accessAllow = $state('');

  $effect(() => {
    if (editing) {
      keyId = editing.id;
      keyName = editing.name;
      plaintextKey = '';
      isActive = editing.isActive;
      accessRestricted = editing.accessRestricted;
      accessAllow = editing.accessAllow ?? '';
    } else {
      keyId = '';
      keyName = '';
      plaintextKey = '';
      isActive = true;
      accessRestricted = false;
      accessAllow = '';
    }
  });

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    const secret = plaintextKey.trim();
    plaintextKey = '';
    const trimmedAllow = accessAllow.trim();

    await onsubmitKey({
      id: keyId.trim(),
      name: keyName.trim(),
      plaintextKey: secret,
      isActive,
      accessRestricted,
      accessAllow: trimmedAllow ? trimmedAllow : null
    });
  }
</script>

<section class="rx-card" aria-labelledby="key-form-heading">
  <h2 id="key-form-heading">{editing ? `Edit API Key (${editing.id})` : 'Create API Key'}</h2>
  <form class="rx-form-grid" onsubmit={handleSubmit}>
    <div class="rx-field">
      <label for="key-id">Key ID</label>
      <input id="key-id" type="text" bind:value={keyId} disabled={editing !== null} required />
    </div>
    <div class="rx-field">
      <label for="key-name">Key Name</label>
      <input id="key-name" type="text" bind:value={keyName} required />
    </div>
    {#if editing === null}
      <div class="rx-field span-all">
        <label for="key-secret">Plaintext API Key (submitted once, encrypted with AES-GCM)</label>
        <input id="key-secret" type="password" bind:value={plaintextKey} required />
      </div>
    {/if}
    <label class="rx-check">
      <input type="checkbox" bind:checked={isActive} />
      <span>Key active</span>
    </label>
    <label class="rx-check">
      <input type="checkbox" bind:checked={accessRestricted} />
      <span>Restrict allowed models</span>
    </label>
    <div class="rx-field span-all">
      <label for="key-allow">Allowed Model Patterns (comma-separated or JSON array, e.g. openai/*,fast)</label>
      <input id="key-allow" type="text" bind:value={accessAllow} placeholder="openai/*,claude/*" />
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
