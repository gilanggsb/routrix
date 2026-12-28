<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import type { PricingSnapshot } from '../services/usage-api';
  import { buildPricingEntries, parsePricingDraft } from '../logic/usage-pure';

  interface Props {
    pricing: PricingSnapshot;
    loading: boolean;
    busy: boolean;
    onsaveRate: (model: string, rate: { input: number; output: number }) => Promise<boolean>;
    onresetRate: (model: string) => Promise<void>;
  }

  let { pricing, loading, busy, onsaveRate, onresetRate }: Props = $props();
  let model = $state('');
  let inputRate = $state('0.15');
  let outputRate = $state('0.60');
  let formError = $state('');

  let entries = $derived(buildPricingEntries(pricing.rates, pricing.overrides));

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    formError = '';
    const parsed = parsePricingDraft(model, inputRate, outputRate);
    if (!parsed) {
      formError = 'Enter a model name and non-negative input/output rates ($ per 1M tokens).';
      return;
    }
    const ok = await onsaveRate(parsed.model, { input: parsed.input, output: parsed.output });
    if (ok) {
      model = '';
    }
  }
</script>

<section class="rx-card" aria-labelledby="pricing-heading">
  <h2 id="pricing-heading">Model Pricing ($ per 1M tokens)</h2>
  <form class="rx-form-grid" onsubmit={handleSubmit} novalidate>
    <div class="rx-field">
      <label for="pricing-model">Model / Provider Key</label>
      <input
        id="pricing-model"
        type="text"
        bind:value={model}
        placeholder="e.g. openai/gpt-4o-mini"
        disabled={busy}
      />
    </div>
    <div class="rx-field">
      <label for="pricing-input">Input ($ / 1M)</label>
      <input id="pricing-input" type="number" step="0.0001" min="0" bind:value={inputRate} disabled={busy} />
    </div>
    <div class="rx-field">
      <label for="pricing-output">Output ($ / 1M)</label>
      <input id="pricing-output" type="number" step="0.0001" min="0" bind:value={outputRate} disabled={busy} />
    </div>
    <div class="rx-actions span-all">
      <Button type="submit" disabled={busy}>Save Rate</Button>
    </div>
  </form>

  {#if formError}
    <div class="rx-banner error" role="alert">{formError}</div>
  {/if}

  {#if loading}
    <p class="rx-muted">Loading pricing table…</p>
  {:else if entries.length === 0}
    <p class="rx-muted">No pricing rates configured.</p>
  {:else}
    <div class="rx-table-wrap">
      <table class="rx-table">
        <thead>
          <tr>
            <th>Model</th>
            <th>Input ($ / 1M)</th>
            <th>Output ($ / 1M)</th>
            <th>Source</th>
            <th>Actions</th>
          </tr>
        </thead>
        <tbody>
          {#each entries as entry (entry.model)}
            <tr>
              <td class="rx-mono">{entry.model}</td>
              <td class="rx-mono">{entry.input.toFixed(4)}</td>
              <td class="rx-mono">{entry.output.toFixed(4)}</td>
              <td>
                <span class="rx-badge" class:ok={entry.overridden}>
                  {entry.overridden ? 'override' : 'default'}
                </span>
              </td>
              <td>
                {#if entry.overridden}
                  <Button
                    variant="secondary"
                    size="sm"
                    type="button"
                    disabled={busy}
                    onclick={() => void onresetRate(entry.model)}
                  >
                    Reset
                  </Button>
                {:else}
                  <Button
                    variant="secondary"
                    size="sm"
                    type="button"
                    disabled={busy}
                    onclick={() => {
                      model = entry.model;
                      inputRate = String(entry.input);
                      outputRate = String(entry.output);
                    }}
                  >
                    Edit
                  </Button>
                {/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
</section>
