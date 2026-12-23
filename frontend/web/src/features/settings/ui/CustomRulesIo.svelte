<script lang="ts">
  import { Download, Upload } from '@lucide/svelte';
  import {
    exportRulesFileName,
    exportRulesJson,
    parseRulesImport,
    type PrivacyCustomRule
  } from '../logic/privacy-pure';

  interface Props {
    rules: PrivacyCustomRule[];
    busy: boolean;
    /** Replaces the draft rules. Saving goes through the normal save bar. */
    onimport: (rules: PrivacyCustomRule[]) => void;
  }

  let { rules, busy, onimport }: Props = $props();

  let fileInput = $state<HTMLInputElement>();
  let errors = $state<string[]>([]);
  let notice = $state('');

  function exportRules() {
    const blob = new Blob([exportRulesJson(rules)], { type: 'application/json' });
    const url = URL.createObjectURL(blob);
    const link = document.createElement('a');
    link.href = url;
    link.download = exportRulesFileName();
    link.click();
    URL.revokeObjectURL(url);
  }

  async function importFile(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    errors = [];
    notice = '';
    if (!file) return;
    const result = parseRulesImport(await file.text());
    if (!result.ok) {
      errors = result.errors;
      return;
    }
    onimport(result.rules);
    notice = `Imported ${result.rules.length} ${result.rules.length === 1 ? 'rule' : 'rules'}. Save to keep them.`;
  }
</script>

<div class="rules-io">
  <div class="rx-actions">
    <button
      class="rx-btn secondary small"
      type="button"
      disabled={busy}
      onclick={() => fileInput?.click()}
    >
      <Upload size={14} />
      <span>Import JSON</span>
    </button>
    <button
      class="rx-btn secondary small"
      type="button"
      disabled={busy || rules.length === 0}
      onclick={exportRules}
    >
      <Download size={14} />
      <span>Export JSON</span>
    </button>
    <input
      bind:this={fileInput}
      class="rules-io-file"
      type="file"
      accept="application/json,.json"
      aria-label="Custom rules JSON file"
      data-testid="rules-import-file"
      tabindex="-1"
      onchange={(e) => void importFile(e)}
    />
  </div>
  {#if errors.length > 0}
    <div class="rx-banner error" role="alert" data-testid="rules-import-errors">
      <p class="rules-io-title">Import failed. Nothing was changed.</p>
      <ul>
        {#each errors as message (message)}
          <li>{message}</li>
        {/each}
      </ul>
    </div>
  {:else if notice}
    <p class="rx-muted rules-io-notice" role="status" data-testid="rules-import-notice">{notice}</p>
  {/if}
</div>

<style>
  .rules-io {
    display: grid;
    gap: 0.5rem;
    min-width: 0;
  }

  .rules-io-file {
    display: none;
  }

  .rules-io-title {
    margin: 0 0 0.25rem;
    font-weight: 600;
  }

  .rules-io ul {
    margin: 0;
    padding-left: 1.1rem;
    overflow-wrap: anywhere;
  }

  .rules-io-notice {
    margin: 0;
    font-size: 0.82rem;
  }
</style>
