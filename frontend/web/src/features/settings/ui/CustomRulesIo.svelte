<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import MoreMenu from '../../privacy/ui/MoreMenu.svelte';
  import type { Snippet } from 'svelte';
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
    /** Problems of the last import. The editor shows them under the card heading. */
    errors?: string[];
    /** Result of the last good import. */
    notice?: string;
    /** Buttons before the Import/Export menu, such as Add rule. */
    children?: Snippet;
  }

  let {
    rules,
    busy,
    onimport,
    errors = $bindable([]),
    notice = $bindable(''),
    children
  }: Props = $props();

  let fileInput = $state<HTMLInputElement>();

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

<div class="rx-actions">
  {@render children?.()}
  <MoreMenu label="Import or export custom rules" disabled={busy} look="boxed">
    {#snippet children(close)}
      <Button unstyled class="menu-item" role="menuitem" icon={Upload} size="sm" onclick={() => { close(); fileInput?.click(); }}>
        Import JSON
      </Button>
      <Button
        unstyled
        class="menu-item"
        role="menuitem"
        icon={Download}
        size="sm"
        disabled={rules.length === 0}
        onclick={() => { close(); exportRules(); }}
      >
        Export JSON
      </Button>
    {/snippet}
  </MoreMenu>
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

<style>
  .rules-io-file {
    display: none;
  }
</style>
