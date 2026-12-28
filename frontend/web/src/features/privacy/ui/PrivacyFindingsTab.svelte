<script lang="ts">
  import { onMount } from 'svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import FindingsBars from './FindingsBars.svelte';
  import FindingsRulesCard from './FindingsRulesCard.svelte';
  import FindingsKpis from './FindingsKpis.svelte';
  import FindingsDaily from './FindingsDaily.svelte';
  import FindingsPrefixes from './FindingsPrefixes.svelte';
  import type { RuleShortcutKind } from '../logic/rule-shortcut';
  import {
    FINDINGS_RANGES,
    apiKeyRows,
    categoryRows,
    dailyColumns,
    formatCount,
    isFindingsEmpty,
    ruleRows,
    toSplit,
    type FindingsDays
  } from '../logic/findings';
  import type { CustomRuleDraft } from '../../settings/logic/privacy-rules';
  import type { PrivacyFirewallConfig } from '../../settings/logic/privacy-types';
  import {
    fetchPrivacyFindings,
    type PrivacyFindings
  } from '../../settings/services/privacy-findings-api';

  interface Props {
    /** Called after each load. The page reuses the 7-day result for the Custom rules counts. */
    onloaded: (days: FindingsDays, data: PrivacyFindings | null) => void;
    ongotopolicy: () => void;
    onmakerule: (draft: CustomRuleDraft) => void;
    /** Saved policy. The rule shortcuts read it to show what a rule already does. */
    policy: PrivacyFirewallConfig;
    busy: boolean;
    /** Unsaved edits on other tabs. A shortcut save discards them. */
    unsavedCount: number;
    /** Save one rule shortcut through the normal save flow. */
    onruleshortcut: (ruleId: string, kind: RuleShortcutKind) => Promise<boolean>;
  }

  let {
    onloaded,
    ongotopolicy,
    onmakerule,
    policy,
    busy,
    unsavedCount,
    onruleshortcut
  }: Props = $props();

  let days = $state<FindingsDays>(7);
  let status = $state<'idle' | 'loading' | 'ready' | 'error'>('idle');
  let errorText = $state('');
  let data = $state<PrivacyFindings | null>(null);
  let seq = 0;

  async function load(): Promise<void> {
    const mine = ++seq;
    status = 'loading';
    try {
      const result = await fetchPrivacyFindings(days);
      if (mine !== seq) return;
      if (result.ok) {
        data = result.data;
        status = 'ready';
        onloaded(days, result.data);
      } else {
        errorText = result.error;
        status = 'error';
        onloaded(days, null);
      }
    } catch {
      if (mine !== seq) return;
      errorText = 'Could not load findings.';
      status = 'error';
      onloaded(days, null);
    }
  }

  function selectRange(next: FindingsDays): void {
    if (next === days) return;
    days = next;
    void load();
  }

  onMount(() => {
    void load();
  });

  let totals = $derived(toSplit(data?.totals));
  let empty = $derived(isFindingsEmpty(data?.totals));
  let categories = $derived(categoryRows(data?.byCategory));
  let rules = $derived(ruleRows(data?.topRules));
  let keys = $derived(apiKeyRows(data?.byApiKey));
  let columns = $derived(dailyColumns(data?.daily));
</script>

<div class="findings">
  <div class="head">
    <div>
      <h2>Findings overview</h2>
      <p class="rx-muted">Counts only. Matched values are never stored.</p>
    </div>
    <div class="seg" role="group" aria-label="Time range">
      {#each FINDINGS_RANGES as range (range)}
        <Button
          variant="ghost"
          class="seg-btn"
          aria-pressed={days === range}
          onclick={() => selectRange(range)}
        >
          {range} days
        </Button>
      {/each}
    </div>
  </div>

  {#if status === 'error'}
    <div class="rx-banner error" role="alert">
      <span>{errorText}</span>
      <Button variant="secondary" size="sm" onclick={() => void load()}>Retry</Button>
    </div>
  {:else if status !== 'ready'}
    <div class="skel" role="status" aria-busy="true" aria-label="Loading findings">
      <i style="width: 30%"></i><i style="width: 90%"></i><i style="width: 62%"></i><i style="width: 48%"></i>
    </div>
  {:else if empty}
    <div class="empty" role="status">
      <h3>No findings in the last {days} days</h3>
      <p>
        Either traffic is clean or the firewall is off. Check the mode on the Policy tab, or try a
        longer range.
      </p>
      <div class="actions">
        <Button variant="secondary" onclick={ongotopolicy}>Go to Policy</Button>
        {#if days !== 90}
          <Button variant="secondary" onclick={() => selectRange(days === 7 ? 30 : 90)}>
            Show {days === 7 ? 30 : 90} days
          </Button>
        {/if}
      </div>
    </div>
  {:else}
    <FindingsKpis {totals} />

    <section class="rx-card" aria-labelledby="findings-daily-heading">
      <h3 id="findings-daily-heading">Findings per day</h3>
      <FindingsDaily {columns} />
    </section>

    <section class="rx-card" aria-labelledby="findings-cat-heading">
      <h3 id="findings-cat-heading">By category</h3>
      <FindingsBars rows={categories} label="Findings per category" />
    </section>

    <div class="two">
      <section class="rx-card" aria-labelledby="findings-rules-heading">
        <h3 id="findings-rules-heading">Top rules <span class="rx-muted">(top 8)</span></h3>
        <FindingsRulesCard
          rows={rules}
          {policy}
          {busy}
          {unsavedCount}
          {onruleshortcut}
        />
      </section>
      <section class="rx-card" aria-labelledby="findings-keys-heading">
        <h3 id="findings-keys-heading">By API key</h3>
        <FindingsBars rows={keys} label="Findings per API key" stacked />
      </section>
    </div>

    <FindingsPrefixes prefixes={data?.heuristicPrefixes ?? []} {onmakerule} />
  {/if}
</div>

<style>
  .findings {
    display: grid;
    gap: 1rem;
    min-width: 0;
  }

  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    justify-content: space-between;
    gap: 0.75rem;
  }

  h2 {
    margin: 0;
    font-size: 1.1rem;
    color: #fff;
  }

  h3 {
    margin: 0 0 0.75rem;
    font-size: 1rem;
    color: #fff;
  }

  .head p {
    margin: 0.2rem 0 0;
  }

  .seg {
    display: inline-flex;
    border: 1px solid var(--rx-border-strong);
    border-radius: 0.5rem;
    overflow: hidden;
  }

  .seg :global(.seg-btn.rx-btn) {
    display: inline-block;
    font: revert;
    border-radius: 0;
    min-height: 2.75rem;
    min-width: 3.5rem;
    padding: 0 0.9rem;
    border: 0;
    background: var(--rx-surface-muted);
    color: var(--rx-text-soft);
    font-weight: 700;
    cursor: pointer;
  }

  .seg :global(.seg-btn.rx-btn + .seg-btn.rx-btn) {
    border-left: 1px solid var(--rx-border-strong);
  }

  .seg :global(.seg-btn.rx-btn[aria-pressed='true']) {
    background: rgba(120, 212, 255, 0.18);
    color: var(--rx-accent);
  }

  .two {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 1.25rem;
  }

  .two > :global(*) {
    min-width: 0;
  }

  .rx-banner.error {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
  }

  .empty {
    display: grid;
    justify-items: center;
    gap: 0.6rem;
    text-align: center;
    padding: 1.75rem 1rem;
    border: 1px dashed var(--rx-border-strong);
    border-radius: 0.7rem;
    background: rgba(7, 16, 29, 0.4);
  }

  .empty h3,
  .empty p {
    margin: 0;
  }

  .empty p {
    max-width: 34rem;
    font-size: 0.88rem;
    color: var(--rx-text-muted);
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 0.5rem;
  }

  .skel {
    display: grid;
    gap: 0.65rem;
  }

  .skel i {
    display: block;
    height: 0.85rem;
    border-radius: 0.3rem;
    background: rgba(41, 65, 95, 0.45);
  }

  @media (max-width: 860px) {
    .two {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
