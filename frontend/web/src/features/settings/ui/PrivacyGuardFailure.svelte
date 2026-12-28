<script lang="ts">
  import type { PrivacyGuardFailure } from '../logic/privacy-pure';

  interface Props {
    value: PrivacyGuardFailure;
    busy: boolean;
    onchange: (value: string) => void;
  }

  let { value, busy, onchange }: Props = $props();
</script>

<div class="rx-field guard-failure">
  <label for="privacy-guard-failure">
    <b>If checking fails</b>
    <span class="rx-field-hint">(rare: a check crashes or times out)</span>
  </label>
  <select
    id="privacy-guard-failure"
    {value}
    disabled={busy}
    aria-describedby="privacy-guard-failure-hint"
    onchange={(e) => onchange(e.currentTarget.value)}
  >
    <option value="fail_closed">Stop the request (safer)</option>
    <option value="fail_open">Send it anyway (riskier)</option>
  </select>
  <span class="rx-field-hint" id="privacy-guard-failure-hint">
    Stopping is safer. A broken privacy policy still rejects requests either way.
  </span>
  {#if value === 'fail_open'}
    <div class="rx-banner error" role="alert" data-testid="privacy-fail-open-note">
      <strong>Sending it anyway is risky.</strong> If a safety check fails after redaction, the original text goes upstream unchanged.
    </div>
  {/if}
</div>

<style>
  .guard-failure {
    display: grid;
    gap: 0.4rem;
    min-width: 0;
  }

  .guard-failure label {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem 0.5rem;
    align-items: baseline;
  }

  .guard-failure select {
    max-width: 34rem;
  }
</style>
