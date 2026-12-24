<script lang="ts">
  import { ShieldAlert } from '@lucide/svelte';
  import { APP_ROUTES } from '../../../lib/routes';
</script>

<section class="rx-card" aria-labelledby="settings-privacy-link-heading">
  <div class="settings-card-header compact">
    <div class="settings-card-title">
      <ShieldAlert size={18} class="settings-card-icon" />
      <div>
        <h2 id="settings-privacy-link-heading">Privacy firewall</h2>
        <p class="rx-muted settings-subtitle">
          Policy, custom rules, test text, and findings now live on the Privacy page.
        </p>
      </div>
    </div>
    <a class="rx-btn secondary" href={APP_ROUTES.privacy}>Open Privacy page</a>
  </div>
</section>
