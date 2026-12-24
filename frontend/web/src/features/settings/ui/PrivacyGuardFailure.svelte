<script lang="ts">
  import type { PrivacyGuardFailure } from '../logic/privacy-pure';

  interface Props {
    value: PrivacyGuardFailure;
    busy: boolean;
    onchange: (value: string) => void;
  }

  let { value, busy, onchange }: Props = $props();
</script>

<div class="rx-card rx-field guard-failure">
  <label for="privacy-guard-failure">If a safety check fails</label>
  <select
    id="privacy-guard-failure"
    {value}
    disabled={busy}
    aria-describedby="privacy-guard-failure-hint"
    onchange={(e) => onchange(e.currentTarget.value)}
  >
    <option value="fail_closed">Fail closed (reject the request)</option>
    <option value="fail_open">Fail open (send the original text)</option>
  </select>
  <span class="rx-field-hint" id="privacy-guard-failure-hint">
    Fail closed is safer. A broken privacy policy still rejects requests either way.
  </span>
  {#if value === 'fail_open'}
    <div class="rx-banner error" role="alert" data-testid="privacy-fail-open-note">
      <strong>Fail open is risky.</strong> If a safety check fails after redaction, the original text goes upstream unchanged.
    </div>
  {/if}
</div>

<style>
  .guard-failure {
    min-width: 0;
  }

  .guard-failure select {
    max-width: 34rem;
  }
</style>
