<script lang="ts">
  import { ShieldAlert } from '@lucide/svelte';
  import { privacyModeLabel, type PrivacyMode } from '../logic/privacy-pure';

  interface Props {
    mode: PrivacyMode;
  }

  let { mode }: Props = $props();
</script>

<div class="settings-card-header">
  <div class="settings-card-title">
    <ShieldAlert size={18} class="settings-card-icon" />
    <div>
      <h2 id="privacy-firewall-heading">Privacy Firewall</h2>
      <p class="rx-muted settings-subtitle">
        Detect secrets and personal data in prompts without storing matched values.
      </p>
    </div>
  </div>

  <div class="security-flags" aria-label="Privacy firewall status">
    <span
      class="rx-badge privacy-mode-badge"
      class:privacy-mode-info={mode === 'log_only' || mode === 'redact'}
      class:privacy-mode-danger={mode === 'block'}
    >
      <span>Mode: {privacyModeLabel(mode)}</span>
    </span>
  </div>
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
