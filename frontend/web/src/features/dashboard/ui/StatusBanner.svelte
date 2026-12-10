<script lang="ts">
  interface Props {
    errorMsg?: string;
    notice?: string;
  }

  let { errorMsg = '', notice = '' }: Props = $props();
</script>

{#if errorMsg}
  <div class="rx-banner error" role="alert">{errorMsg}</div>
{/if}
{#if notice}
  <div class="rx-banner success" role="status">{notice}</div>
{/if}
