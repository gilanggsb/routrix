<script lang="ts">
  import { ChevronDown } from '@lucide/svelte';
  import { PROBE_ACCURACY_SUMMARY } from '../logic/probe-pure';

  const STEPS = [
    {
      title: 'We ask for random numbers',
      detail: 'About 300 numbers, 3 questions at the same time.'
    },
    {
      title: 'We look at its habits',
      detail: 'Each model favors different numbers, like a fingerprint.'
    },
    {
      title: 'We compare with known models',
      detail: 'Clear match: we stop. Not clear: we ask again, up to 3 rounds.'
    }
  ] as const;

  const QUESTIONS = [
    {
      question: 'Does it cost anything?',
      answer: 'Yes. Each check uses tokens, so your provider may charge you.'
    },
    {
      question: 'Can it be wrong?',
      answer:
        'Yes. Only models in the reference list can be recognized. A provider that spots the test questions can still fool the check.'
    },
    {
      question: 'How accurate is it?',
      answer: PROBE_ACCURACY_SUMMARY
    }
  ] as const;
</script>

<div class="probe-how">
  <p class="probe-muted">We check if a model is really the one it says it is.</p>

  <ol class="probe-how-flow">
    {#each STEPS as step}
      <li>
        <div>
          <strong>{step.title}</strong>
          <span class="probe-muted">{step.detail}</span>
        </div>
      </li>
    {/each}
  </ol>

  <div class="probe-how-faq">
    {#each QUESTIONS as item}
      <details class="probe-round">
        <summary>
          <span>{item.question}</span>
          <ChevronDown size={16} class="probe-round-chev" aria-hidden="true" />
        </summary>
        <div class="probe-how-faq-body">
          <p>{item.answer}</p>
        </div>
      </details>
    {/each}
  </div>
</div>
