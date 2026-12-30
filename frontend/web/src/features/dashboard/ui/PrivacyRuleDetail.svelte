<script lang="ts">
  import type { PrivacyRule } from '../logic/chat-privacy-pure';

  let { rule }: { rule: PrivacyRule } = $props();

  const yesNo = (value: boolean) => (value ? 'yes' : 'no');
</script>

<div class="privacy-rule">
  <p>Category: <code>{rule.category}</code>. The action follows this category.</p>
  <p>
    Keywords:
    {#each rule.keywords as keyword, index}{index ? ', ' : ''}<code>{keyword}</code>{/each}
  </p>
  <p>Regex: <code class="privacy-regex">{rule.regex}</code></p>
  {#if rule.samples.length}
    <table class="privacy-samples">
      <thead>
        <tr>
          <th scope="col">Text</th>
          <th scope="col">Should match</th>
          <th scope="col">Matched</th>
        </tr>
      </thead>
      <tbody>
        {#each rule.samples as sample}
          <tr>
            <td class="privacy-sample-text">{sample.text}</td>
            <td>{yesNo(sample.expected)}</td>
            <td>{yesNo(sample.matched)}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
</div>
