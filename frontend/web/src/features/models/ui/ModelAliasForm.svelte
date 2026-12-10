<script lang="ts">
  import { DEFAULT_ALIAS_TARGET } from '../logic/models-pure';

  interface Props {
    busy: boolean;
    onsubmitAlias: (alias: string, model: string) => Promise<boolean>;
  }

  let { busy, onsubmitAlias }: Props = $props();
  let aliasName = $state('');
  let aliasTarget = $state(DEFAULT_ALIAS_TARGET);

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    const ok = await onsubmitAlias(aliasName.trim(), aliasTarget.trim());
    if (ok) aliasName = '';
  }
</script>

<section class="rx-card" aria-labelledby="alias-form-heading">
  <h2 id="alias-form-heading">Set Model Alias (T0.10 Fixed Order)</h2>
  <form class="rx-form-grid" onsubmit={handleSubmit}>
    <div class="rx-field">
      <label for="alias-name">Alias Name</label>
      <input id="alias-name" type="text" bind:value={aliasName} placeholder="fast" required />
    </div>
    <div class="rx-field">
      <label for="alias-target">Target Model</label>
      <input id="alias-target" type="text" bind:value={aliasTarget} required />
    </div>
    <div class="rx-actions span-all">
      <button class="rx-btn" type="submit" disabled={busy}>Save Alias</button>
    </div>
  </form>
</section>
