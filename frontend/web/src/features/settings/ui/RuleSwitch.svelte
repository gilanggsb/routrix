<script lang="ts">
  interface Props {
    checked: boolean;
    disabled: boolean;
    label: string;
    onchange: (checked: boolean) => void;
  }

  let { checked, disabled, label, onchange }: Props = $props();
</script>

<label class="switch">
  <input
    type="checkbox"
    {checked}
    {disabled}
    aria-label={label}
    onchange={(e) => onchange(e.currentTarget.checked)}
  />
</label>

<style>
  .switch {
    display: inline-flex;
    align-items: center;
    min-height: 2.75rem;
    cursor: pointer;
  }

  .switch input {
    appearance: none;
    position: relative;
    width: 2.4rem;
    height: 1.35rem;
    margin: 0;
    border: 1px solid var(--rx-border-strong);
    border-radius: 999px;
    background: var(--rx-input-bg);
    cursor: pointer;
    transition: background-color 150ms ease;
  }

  .switch input::after {
    content: '';
    position: absolute;
    top: 0.15rem;
    left: 0.15rem;
    width: 0.95rem;
    height: 0.95rem;
    border-radius: 50%;
    background: var(--rx-text-soft);
    transition: transform 150ms ease;
  }

  .switch input:checked {
    background: var(--rx-accent);
    border-color: var(--rx-accent);
  }

  .switch input:checked::after {
    transform: translateX(1.05rem);
    background: var(--rx-accent-ink);
  }

  .switch input:focus-visible {
    outline: 2px solid var(--rx-accent);
    outline-offset: 2px;
  }

  .switch input:disabled {
    opacity: 0.55;
    cursor: wait;
  }
</style>
