<script lang="ts">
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

<button
  type="button"
  role="switch"
  aria-checked={checked}
  aria-label={label}
  title={label}
  class="rx-pill-toggle"
  class:checked
  {disabled}
  onclick={handleClick}
>
  <span class="rx-pill-thumb"></span>
</button>
