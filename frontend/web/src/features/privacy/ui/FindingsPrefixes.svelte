<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import {
    draftRuleFromPrefix,
    formatCount,
    relativeTime
  } from '../logic/findings';
  import type { CustomRuleDraft } from '../../settings/logic/privacy-rules';
  import type { PrivacyHeuristicPrefix } from '../../settings/services/privacy-findings-api';

  interface Props {
    prefixes: PrivacyHeuristicPrefix[];
    onmakerule: (draft: CustomRuleDraft) => void;
  }

  let { prefixes, onmakerule }: Props = $props();

  function make(prefix: string): void {
    const draft = draftRuleFromPrefix(prefix);
    if (draft) onmakerule(draft);
  }
</script>

<section class="rx-card prefixes" aria-labelledby="findings-prefixes-heading">
  <h2 id="findings-prefixes-heading">Heuristic prefixes</h2>
  <p class="rx-muted">
    Unknown secret-like strings grouped by their first characters. Turn frequent ones into custom rules.
  </p>
  {#if prefixes.length === 0}
    <p class="rx-muted">No unknown secret-like strings in this range.</p>
  {:else}
    <div class="rx-table-wrap">
      <table class="rx-table">
        <thead>
          <tr>
            <th>Prefix</th>
            <th>Count</th>
            <th class="seen">Last seen</th>
            <th><span class="sr">Action</span></th>
          </tr>
        </thead>
        <tbody>
          {#each prefixes as item (item.prefix)}
            <tr>
              <td class="rx-mono wrap">{item.prefix}</td>
              <td class="rx-mono">{formatCount(item.count)}</td>
              <td class="seen">{relativeTime(item.lastSeenAt)}</td>
              <td>
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={!draftRuleFromPrefix(item.prefix)}
                  aria-label="Make custom rule from prefix {item.prefix}"
                  onclick={() => make(item.prefix)}
                >
                  Make custom rule
                </Button>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
  <p class="rx-field-hint">Only the prefix is stored, never the value.</p>
</section>

<style>
  .prefixes {
    min-width: 0;
  }

  .prefixes h2 {
    margin: 0 0 0.25rem;
  }

  .wrap {
    overflow-wrap: anywhere;
  }

  .sr {
    position: absolute;
    left: -9999px;
  }

  @media (max-width: 640px) {
    .seen {
      display: none;
    }
  }
</style>
