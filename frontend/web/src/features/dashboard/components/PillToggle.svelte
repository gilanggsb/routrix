<script lang="ts">
  import Button from './Button.svelte';
  interface Props {
    checked: boolean;
    disabled?: boolean;
    label: string;
    ontoggle: (next: boolean) => void;
  }

  let { checked, disabled = false, label, ontoggle }: Props = $props();

  function handleClick(event: MouseEvent) {
    event.preventDefault();
    event.stopPropagation();
    if (!disabled) ontoggle(!checked);
  }
</script>

<Button
  unstyled
  type="button"
  role="switch"
  aria-checked={checked}
  aria-label={label}
  title={label}
  class={`rx-pill-toggle${checked ? ' checked' : ''}`}
  {disabled}
  onclick={handleClick}
>
  <span class="rx-pill-thumb"></span>
</Button>
