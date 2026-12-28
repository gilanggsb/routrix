<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import { ScanSearch, WandSparkles } from '@lucide/svelte';
  import { scanPrivacyText } from '../services/settings-api';
  import {
    buildHighlightSegments,
    canDraftFromFinding,
    draftRuleFromFinding,
    ruleSourceLabel,
    SCAN_PARTIAL_MESSAGE,
    type CustomRuleDraft,
    type PrivacyCustomRule,
    type PrivacyScanFinding
  } from '../logic/privacy-pure';

  interface Props {
    /** Draft rules, so a rule can be tried before it is saved. */
    rules: PrivacyCustomRule[];
    /** Opens the custom rule dialog with a rule drafted from a finding. */
    onmakerule: (draft: CustomRuleDraft) => void;
  }

  let { rules, onmakerule }: Props = $props();

  let input = $state('');
  let scanning = $state(false);
  let error = $state('');
  // The scanned text is kept apart from the input, so offsets always match what was scanned.
  let scannedText = $state('');
  let findings = $state<PrivacyScanFinding[]>([]);
  let hasResult = $state(false);
  let nerPartial = $state(false);

  let segments = $derived(buildHighlightSegments(scannedText, findings));

  function makeRule(finding: PrivacyScanFinding) {
    const drafted = draftRuleFromFinding(scannedText, finding);
    if (drafted) onmakerule(drafted);
  }

  async function runScan() {
    if (scanning) return;
    scanning = true;
    error = '';
    const snapshot = input;
    const result = await scanPrivacyText(snapshot, rules);
    scanning = false;
    if (!result.ok) {
      error = result.error;
      hasResult = false;
      return;
    }
    scannedText = snapshot;
    findings = result.data.findings;
    nerPartial = result.data.nerPartial;
    hasResult = true;
  }
</script>

<div class="test-text" data-testid="privacy-test-text">
  <div class="rx-field">
    <label for="privacy-test-input">Test text</label>
    <textarea
      id="privacy-test-input"
      rows="4"
      spellcheck="false"
      placeholder="Paste sample text to see what the firewall finds"
      bind:value={input}
    ></textarea>
    <span class="rx-field-hint">
      Sent to the server for this scan only. It is not stored or logged. Uses your unsaved rules.
    </span>
  </div>

  <div class="rx-actions">
    <Button
      variant="secondary"
      icon={ScanSearch}
      loading={scanning}
      loadingLabel="Scanning..."
      onclick={() => void runScan()}
    >
      Scan text
    </Button>
  </div>

  {#if scanning}
    <p class="rx-muted test-text-count" role="status" data-testid="privacy-test-scanning">
      Scanning. The model can take a few seconds.
    </p>
  {/if}

  {#if error}
    <div class="rx-banner error" role="alert" data-testid="privacy-test-error">{error}</div>
  {/if}

  {#if hasResult}
    <div class="test-text-result" role="status" aria-live="polite">
      {#if nerPartial}
        <div class="rx-banner" data-testid="privacy-test-partial">{SCAN_PARTIAL_MESSAGE}</div>
      {/if}
      <p class="rx-muted test-text-count">
        {findings.length}
        {findings.length === 1 ? 'finding' : 'findings'}
      </p>
      <pre class="test-text-output" data-testid="privacy-test-output">{#each segments as segment}{#if segment.finding}<mark
              class="hit"
              data-category={segment.finding.category}
              data-action={segment.finding.action}
              title={`${segment.finding.category} · ${ruleSourceLabel(segment.finding.ruleId)} · ${segment.finding.action}`}
              >{segment.text}</mark
            >{:else}{segment.text}{/if}{/each}</pre>
      {#if findings.length > 0}
        <ul class="test-text-legend">
          {#each findings as finding}
            <li>
              <span class="rx-badge">{finding.category}</span>
              <code data-testid="privacy-finding-source">{ruleSourceLabel(finding.ruleId)}</code>
              <span class="rx-field-hint">{finding.action}</span>
              {#if canDraftFromFinding(finding) && draftRuleFromFinding(scannedText, finding)}
                <Button
                  variant="secondary"
                  size="sm"
                  icon={WandSparkles}
                  aria-label={`Make custom rule from ${ruleSourceLabel(finding.ruleId)} finding`}
                  onclick={() => makeRule(finding)}
                >
                  Make custom rule
                </Button>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  {/if}
</div>

<style>
  .test-text {
    display: grid;
    gap: 0.75rem;
    min-width: 0;
  }

  .test-text-result {
    display: grid;
    gap: 0.6rem;
    min-width: 0;
  }

  .test-text-count {
    margin: 0;
    font-size: 0.82rem;
  }

  .test-text-output {
    margin: 0;
    padding: 0.65rem 0.75rem;
    border: 1px solid var(--rx-border);
    border-radius: 0.5rem;
    background: var(--rx-input-bg);
    color: var(--rx-text);
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 0.85rem;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    max-height: 16rem;
    overflow: auto;
  }

  .hit {
    border-radius: 0.2rem;
    padding: 0 0.1rem;
    color: var(--rx-accent);
    background: rgba(120, 212, 255, 0.14);
  }

  .hit[data-action='block'] {
    color: var(--rx-danger);
    background: var(--rx-danger-bg);
  }

  .hit[data-action='log_only'] {
    color: var(--rx-success);
    background: var(--rx-success-bg);
  }

  .test-text-legend {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1rem;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .test-text-legend li {
    display: inline-flex;
    gap: 0.4rem;
    align-items: center;
    min-width: 0;
    overflow-wrap: anywhere;
  }
</style>
