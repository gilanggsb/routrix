<script lang="ts">
  import type { ComboItem } from '../../../lib/api-client';
  import { buildComboPayload, comboDraftFromModel } from '../logic/models-pure';
  import type { ComboPayload } from '../services/models-api';

  interface Props {
    editing: ComboItem | null;
    busy: boolean;
    onsubmitCombo: (payload: ComboPayload) => Promise<void>;
    oncancel: () => void;
  }

  let { editing, busy, onsubmitCombo, oncancel }: Props = $props();
  let draft = $state(comboDraftFromModel(null));

  $effect(() => {
    draft = comboDraftFromModel(editing);
  });

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    await onsubmitCombo(buildComboPayload(draft));
  }
</script>

<section class="rx-card" aria-labelledby="combo-form-heading">
  <h2 id="combo-form-heading">{editing ? `Edit Combo (${editing.id})` : 'Add Combo'}</h2>
  <form class="rx-form-grid" onsubmit={handleSubmit}>
    <div class="rx-field">
      <label for="combo-id">Combo ID</label>
      <input id="combo-id" type="text" bind:value={draft.id} disabled={editing !== null} required />
    </div>
    <div class="rx-field">
      <label for="combo-name">Combo Name (Model ID)</label>
      <input id="combo-name" type="text" bind:value={draft.name} placeholder="smart-default" required />
    </div>
    <div class="rx-field">
      <label for="combo-kind">Strategy</label>
      <select id="combo-kind" bind:value={draft.kind}>
        <option value="fallback">fallback</option>
        <option value="round-robin">round-robin</option>
      </select>
    </div>
    <div class="rx-field span-all">
      <label for="combo-models">Models (comma-separated in priority order)</label>
      <input id="combo-models" type="text" bind:value={draft.modelsText} required />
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
