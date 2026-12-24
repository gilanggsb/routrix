<script lang="ts">
  import { privacyModeLabel, type PrivacyMode } from '../logic/privacy-pure';

  interface Props {
    mode: PrivacyMode;
  }

  let { mode }: Props = $props();
</script>

<div class="security-flags" aria-label="Privacy firewall status">
  <span
    class="rx-badge privacy-mode-badge"
    class:privacy-mode-info={mode === 'log_only' || mode === 'redact'}
    class:privacy-mode-danger={mode === 'block'}
  >
    <span>Mode: {privacyModeLabel(mode)}</span>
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
