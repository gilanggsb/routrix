<script lang="ts">
  import type { ComboItem } from '../../../lib/api-client';
  import type { ComboPayload } from '../services/models-api';

  interface Props {
    editing: ComboItem | null;
    busy: boolean;
    onsubmitCombo: (payload: ComboPayload) => Promise<void>;
    oncancel: () => void;
  }

  let { editing, busy, onsubmitCombo, oncancel }: Props = $props();
  let comboId = $state('');
  let comboName = $state('');
  let comboKind = $state('fallback');
  let comboModelsText = $state('openai/gpt-4o, claude/claude-sonnet-4-20250514');

  $effect(() => {
    if (editing) {
      comboId = editing.id;
      comboName = editing.name;
      comboKind = editing.kind;
      comboModelsText = editing.models
        .map((m) => (typeof m === 'string' ? m : JSON.stringify(m)))
        .join(', ');
    } else {
      comboId = '';
      comboName = '';
      comboKind = 'fallback';
      comboModelsText = 'openai/gpt-4o, claude/claude-sonnet-4-20250514';
    }
  });

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    const models = comboModelsText
      .split(',')
      .map((s) => s.trim())
      .filter((s) => s.length > 0);
    await onsubmitCombo({
      id: comboId.trim(),
      name: comboName.trim(),
      kind: comboKind,
      models
    });
  }
</script>

<section class="rx-card" aria-labelledby="combo-form-heading">
  <h2 id="combo-form-heading">{editing ? `Edit Combo (${editing.id})` : 'Add Combo'}</h2>
  <form class="rx-form-grid" onsubmit={handleSubmit}>
    <div class="rx-field">
      <label for="combo-id">Combo ID</label>
      <input id="combo-id" type="text" bind:value={comboId} disabled={editing !== null} required />
    </div>
    <div class="rx-field">
      <label for="combo-name">Combo Name (Model ID)</label>
      <input id="combo-name" type="text" bind:value={comboName} placeholder="smart-default" required />
    </div>
    <div class="rx-field">
      <label for="combo-kind">Strategy</label>
      <select id="combo-kind" bind:value={comboKind}>
        <option value="fallback">fallback</option>
        <option value="round-robin">round-robin</option>
      </select>
    </div>
    <div class="rx-field span-all">
      <label for="combo-models">Models (comma-separated in priority order)</label>
      <input id="combo-models" type="text" bind:value={comboModelsText} required />
    </div>
    <div class="rx-actions span-all">
      <button class="rx-btn" type="submit" disabled={busy}>
        {editing ? 'Save Combo' : 'Create Combo'}
      </button>
      {#if editing}
        <button class="rx-btn secondary" type="button" onclick={oncancel}>Cancel</button>
      {/if}
    </div>
  </form>
</section>
