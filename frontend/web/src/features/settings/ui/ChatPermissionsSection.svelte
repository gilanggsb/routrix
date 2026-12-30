<script lang="ts">
  import { isPending, type ActionState } from '../../dashboard/logic/action-runner';

  interface Props {
    chatUsageAccess: boolean;
    chatPrivacyAccess: boolean;
    ui: ActionState;
    /** True while a full-page action (import database, restart, update) runs. */
    exclusive: boolean;
    onsaveusage: (enabled: boolean) => Promise<boolean>;
    onsaveprivacy: (enabled: boolean) => Promise<boolean>;
  }

  let {
    chatUsageAccess,
    chatPrivacyAccess,
    ui,
    exclusive,
    onsaveusage,
    onsaveprivacy
  }: Props = $props();

  const savingUsage = $derived(isPending(ui, 'save:chat-usage'));
  const savingPrivacy = $derived(isPending(ui, 'save:chat-privacy'));

  async function handleUsageChange(event: Event) {
    const select = event.currentTarget as HTMLSelectElement;
    const next = select.value === 'enabled';
    const ok = await onsaveusage(next);
    if (!ok) {
      select.value = chatUsageAccess ? 'enabled' : 'disabled';
    }
  }

  async function handlePrivacyChange(event: Event) {
    const select = event.currentTarget as HTMLSelectElement;
    const next = select.value === 'enabled';
    const ok = await onsaveprivacy(next);
    if (!ok) {
      select.value = chatPrivacyAccess ? 'enabled' : 'disabled';
    }
  }
</script>

<section class="settings-section" aria-labelledby="settings-chat-permissions-heading">
  <h2 id="settings-chat-permissions-heading" class="settings-kicker">Chat Assistant Permissions</h2>

  <div class="settings-row">
    <div class="settings-row-info">
      <label class="settings-row-label" for="chat-usage-access">Allow Playground to read usage</label>
      <p class="settings-row-desc">
        Lets the Chat assistant query usage stats when you attach Usage to a conversation.
      </p>
    </div>
    <div class="settings-ctrl">
      <select
        id="chat-usage-access"
        value={chatUsageAccess ? 'enabled' : 'disabled'}
        onchange={handleUsageChange}
        disabled={exclusive || savingUsage}
      >
        <option value="disabled">Disabled (Default)</option>
        <option value="enabled">Enabled</option>
      </select>
    </div>
  </div>

  <div class="settings-row">
    <div class="settings-row-info">
      <label class="settings-row-label" for="chat-privacy-access">
        Allow Playground to manage privacy
      </label>
      <p class="settings-row-desc">
        Lets the Chat assistant inspect or propose privacy rule changes when you attach Privacy.
      </p>
    </div>
    <div class="settings-ctrl">
      <select
        id="chat-privacy-access"
        value={chatPrivacyAccess ? 'enabled' : 'disabled'}
        onchange={handlePrivacyChange}
        disabled={exclusive || savingPrivacy}
      >
        <option value="disabled">Disabled (Default)</option>
        <option value="enabled">Enabled</option>
      </select>
    </div>
  </div>
</section>
