<script lang="ts">
  import { beforeNavigate, goto } from '$app/navigation';
  import Button from '../../dashboard/components/Button.svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';

  interface Props {
    /** True while there are unsaved changes. */
    dirty: boolean;
  }

  let { dirty }: Props = $props();

  let target = $state<URL | null>(null);
  // Set while "Leave" navigates, so the guard lets that navigation through.
  let leaving = false;

  // The browser asks before a reload or a closed tab. Registered only while dirty.
  $effect(() => {
    if (!dirty) return;
    const warn = (event: BeforeUnloadEvent) => {
      event.preventDefault();
    };
    window.addEventListener('beforeunload', warn);
    return () => window.removeEventListener('beforeunload', warn);
  });

  // A link to another page asks first. Moving between the tabs keeps the same path.
  beforeNavigate((navigation) => {
    const to = navigation.to?.url;
    if (!dirty || leaving || navigation.willUnload || !to) return;
    if (to.pathname === window.location.pathname) return;
    navigation.cancel();
    target = to;
  });

  function stay(): void {
    target = null;
  }

  function leave(): void {
    const to = target;
    target = null;
    if (!to) return;
    leaving = true;
    void goto(to).finally(() => {
      leaving = false;
    });
  }
</script>

<ModalDialog open={target !== null} title="Leave without saving?" size="md" onclose={stay}>
  <div class="settings-modal-form">
    <p class="leave-copy">You have unsaved privacy changes. If you leave now, they are lost.</p>
    <div class="rx-actions rx-modal-actions">
      <Button variant="secondary" onclick={stay}>Stay</Button>
      <Button variant="danger" onclick={leave}>Leave without saving</Button>
    </div>
  </div>
</ModalDialog>

<style>
  .leave-copy {
    margin: 0;
    font-size: 0.92rem;
    line-height: 1.55;
    color: var(--rx-text-soft);
  }
</style>
