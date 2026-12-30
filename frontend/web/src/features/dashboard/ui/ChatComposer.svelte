<script lang="ts">
  import Button from '../components/Button.svelte';
  import { BarChart3, Send, ShieldCheck, Square } from '@lucide/svelte';
  import { APP_ROUTES } from '../../../lib/routes';

  interface AttachToggle {
    pane: 'A' | 'B';
    suffix: string;
    attached: boolean;
  }

  interface Props {
    value: string;
    /** Global opt-in from Settings. Null until it is loaded. */
    usageAccess: boolean | null;
    usageToggles: AttachToggle[];
    ontoggleusage: (pane: 'A' | 'B') => void;
    privacyAccess: boolean | null;
    privacyToggles: AttachToggle[];
    ontoggleprivacy: (pane: 'A' | 'B') => void;
    disabled?: boolean;
    sending?: boolean;
    onsubmit: () => void | Promise<void>;
    onstop: () => void;
  }

  let {
    value = $bindable(''),
    usageAccess,
    usageToggles,
    ontoggleusage,
    privacyAccess,
    privacyToggles,
    ontoggleprivacy,
    disabled = false,
    sending = false,
    onsubmit,
    onstop
  }: Props = $props();

  function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (!disabled) void onsubmit();
  }

  function handleKeydown(event: KeyboardEvent) {
    if (event.key === 'Enter' && !event.shiftKey && !event.isComposing) {
      event.preventDefault();
      if (!disabled) void onsubmit();
    }
  }
</script>

{#snippet attachControls(
  name: 'Usage' | 'Privacy',
  Icon: typeof BarChart3,
  access: boolean | null,
  toggles: AttachToggle[],
  href: string,
  ontoggle: (pane: 'A' | 'B') => void
)}
  {#if access === true}
    {#each toggles as toggle (toggle.pane)}
      <Button
        size="sm"
        class="usage-toggle"
        aria-pressed={toggle.attached}
        disabled={sending}
        onclick={() => ontoggle(toggle.pane)}
      >
        <Icon size={14} />
        <span>{toggle.attached ? `${name} attached` : `Attach ${name.toLowerCase()}`}{toggle.suffix}</span>
      </Button>
    {/each}
  {:else if access === false}
    <Button size="sm" class="usage-toggle" disabled>
      <Icon size={14} />
      <span>{name} off</span>
    </Button>
    <a class="usage-enable-link" {href}>Turn on in {name}</a>
  {/if}
{/snippet}

<form class="rx-card chat-composer-card" onsubmit={handleSubmit} novalidate>
  {#if usageAccess !== null || privacyAccess !== null}
    <div class="composer-usage">
      {@render attachControls('Usage', BarChart3, usageAccess, usageToggles, APP_ROUTES.usage, ontoggleusage)}
      {@render attachControls('Privacy', ShieldCheck, privacyAccess, privacyToggles, APP_ROUTES.privacy, ontoggleprivacy)}
    </div>
  {/if}
  <div class="composer-row">
    <div class="rx-field composer-field">
      <label for="chat-prompt" class="sr-only">Message</label>
      <textarea
        id="chat-prompt"
        rows="1"
        bind:value
        onkeydown={handleKeydown}
        placeholder="Type a message... (Enter to send, Shift+Enter for new line)"
        {disabled}
      ></textarea>
    </div>
    {#if sending}
      <Button variant="secondary" class="composer-send-btn" type="button" onclick={onstop}>
        <Square size={15} />
        <span>Stop</span>
      </Button>
    {:else}
      <Button class="composer-send-btn" type="submit" {disabled}>
        <Send size={15} />
        <span>Send</span>
      </Button>
    {/if}
  </div>
</form>
