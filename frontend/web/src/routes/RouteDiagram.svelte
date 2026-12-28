<script lang="ts">
  import Button from '../features/dashboard/components/Button.svelte';
  interface TargetNode {
    id: string;
    title: string;
    meta: string;
    tone: 'accent' | 'success' | 'warn' | 'muted';
    active: boolean;
  }

  interface RouteScenario {
    id: 'protocol' | 'fallback' | 'quota';
    label: string;
    badge: string;
    summary: string;
    sourceTitle: string;
    sourceMeta: string;
    hubTitle: string;
    hubMeta: string;
    targets: readonly [TargetNode, TargetNode, TargetNode];
  }

  const TARGET_Y = [56, 150, 244] as const;

  const SCENARIOS: readonly RouteScenario[] = [
    {
      id: 'protocol',
      label: 'Protocol Translation',
      badge: '/v1/messages -> upstream',
      summary:
        'Translates incoming OpenAI, Anthropic, and Responses payloads into the target provider format without changing client SDKs.',
      sourceTitle: 'Client SDK',
      sourceMeta: 'POST /v1/messages',
      hubTitle: 'Routrix Router',
      hubMeta: 'Schema Translator',
      targets: [
        { id: 'openai', title: 'OpenAI', meta: 'Chat / Responses', tone: 'accent', active: true },
        { id: 'anthropic', title: 'Anthropic', meta: 'Messages API', tone: 'success', active: true },
        { id: 'gemini', title: 'Gemini', meta: 'v1beta Stream', tone: 'muted', active: false }
      ]
    },
    {
      id: 'fallback',
      label: 'Combo Fallback',
      badge: 'alias -> failover',
      summary:
        'Routes model aliases across ordered combos and proxy pools, shifting to a healthy fallback node on 429 or upstream errors.',
      sourceTitle: 'Model Alias',
      sourceMeta: 'smart-router',
      hubTitle: 'Routrix Router',
      hubMeta: 'Combo Failover',
      targets: [
        { id: 'primary', title: 'Primary Node', meta: '429 Rate Limited', tone: 'warn', active: false },
        { id: 'fallback', title: 'Fallback Node', meta: '200 Stream OK', tone: 'success', active: true },
        { id: 'proxy', title: 'Proxy Pool', meta: 'Outbound Egress', tone: 'accent', active: true }
      ]
    },
    {
      id: 'quota',
      label: 'Key Quota Guard',
      badge: 'key -> admission',
      summary:
        'Checks model allow-lists, rolling RPM, concurrency leases, and UTC token limits before dispatching any upstream request.',
      sourceTitle: 'API Key',
      sourceMeta: 'Scoped Bearer',
      hubTitle: 'Routrix Guard',
      hubMeta: 'Policy & Quotas',
      targets: [
        { id: 'rpm', title: 'RPM & Lease', meta: 'Within Window', tone: 'success', active: true },
        { id: 'allow', title: 'Allow-List', meta: 'Model Verified', tone: 'accent', active: true },
        { id: 'utc', title: 'UTC Cap', meta: 'Daily / Monthly', tone: 'muted', active: false }
      ]
    }
  ] as const;

  let activeId = $state<RouteScenario['id']>('protocol');
  let activeScenario = $derived(SCENARIOS.find((item) => item.id === activeId) ?? SCENARIOS[0]);
</script>

<section class="route-stage" aria-label="Interactive routing overview">
  <div class="route-stage-top">
    <div class="route-tabs" role="group" aria-label="Routing scenarios">
      {#each SCENARIOS as scenario (scenario.id)}
        <Button
          unstyled
          type="button"
          class={`route-tab${scenario.id === activeId ? ' is-active' : ''}`}
          aria-pressed={scenario.id === activeId}
          onclick={() => (activeId = scenario.id)}
        >
          {scenario.label}
        </Button>
      {/each}
    </div>
    <span class="route-badge">{activeScenario.badge}</span>
  </div>

  {#key activeScenario.id}
    <svg
      class="route-svg"
      viewBox="0 0 560 300"
      role="img"
      aria-label={`Routing diagram for ${activeScenario.label}`}
    >
      <path
        class="route-path is-active"
        d="M 152 150 C 178 150, 186 150, 208 150"
      />

      {#each activeScenario.targets as target, index (target.id)}
        {@const y = TARGET_Y[index]}
        <path
          class="route-path"
          class:is-active={target.active}
          class:is-success={target.tone === 'success'}
          class:is-warn={target.tone === 'warn'}
          d={`M 348 150 C 380 150, 380 ${y}, 408 ${y}`}
        />
      {/each}

      <g class="route-node is-source" transform="translate(14, 114)">
        <rect width="138" height="72" rx="10" />
        <text x="14" y="30" class="route-node-title">{activeScenario.sourceTitle}</text>
        <text x="14" y="51" class="route-node-meta">{activeScenario.sourceMeta}</text>
      </g>

      <g class="route-node is-hub" transform="translate(208, 106)">
        <rect width="140" height="88" rx="12" />
        <text x="16" y="37" class="route-node-title">{activeScenario.hubTitle}</text>
        <text x="16" y="59" class="route-node-meta">{activeScenario.hubMeta}</text>
      </g>

      {#each activeScenario.targets as target, index (target.id)}
        {@const y = TARGET_Y[index]}
        <g
          class={`route-node is-target tone-${target.tone}`}
          class:is-active={target.active}
          transform={`translate(408, ${y - 32})`}
        >
          <rect width="138" height="64" rx="10" />
          <circle cx="122" cy="18" r="4" class="route-node-dot" />
          <text x="14" y="28" class="route-node-title">{target.title}</text>
          <text x="14" y="48" class="route-node-meta">{target.meta}</text>
        </g>
      {/each}
    </svg>
  {/key}

  <p class="route-caption" role="status" aria-live="polite">{activeScenario.summary}</p>
</section>
