<script lang="ts">
  import { privacyPresetLabel, type PrivacyPresetState } from '../logic/privacy-pure';

  interface Props {
    state: PrivacyPresetState;
  }

  let { state }: Props = $props();
</script>

<div class="security-flags" aria-label="Privacy firewall status">
  <span
    class="rx-badge privacy-mode-badge"
    class:privacy-mode-info={state !== 'off' && state !== 'block'}
    class:privacy-mode-danger={state === 'block'}
  >
    <span>Mode: {privacyPresetLabel(state)}</span>
  </span>
</div>

<style>
  .privacy-mode-info {
    background: rgba(120, 212, 255, 0.14);
    color: var(--rx-accent);
  }

  .privacy-mode-danger {
    background: var(--rx-danger-bg);
    color: var(--rx-danger);
  }
</style>
