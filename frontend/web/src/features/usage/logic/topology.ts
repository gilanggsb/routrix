export interface TopologyProviderInput {
  id: string;
  provider: string;
  name: string;
}

export interface ActiveRequestSnapshot {
  provider: string;
  model: string;
  requestedModel?: string | null;
  startedAt: number;
}

export interface RecentRequestSnapshot {
  timestamp: string;
  provider: string | null;
  model: string | null;
  requestedModel?: string | null;
  promptTokens: number;
  completionTokens: number;
  cachedTokens: number;
  status: number;
}

export interface UsageLiveSnapshot {
  activeRequests: ActiveRequestSnapshot[];
  recentRequests: RecentRequestSnapshot[];
  lastProvider: string | null;
  errorProvider: string | null;
}

export interface TopologyNodeLayout {
  id: string;
  provider: string;
  label: string;
  shortCode: string;
  color: string;
  x: number;
  y: number;
  width: number;
  height: number;
  active: boolean;
  last: boolean;
  error: boolean;
}

export interface TopologyEdgeLayout {
  id: string;
  provider: string;
  path: string;
  state: 'active' | 'last' | 'error' | 'idle';
  color: string;
}

export interface TopologyLayout {
  hub: {
    x: number;
    y: number;
    width: number;
    height: number;
    activeCount: number;
  };
  nodes: TopologyNodeLayout[];
  edges: TopologyEdgeLayout[];
  bounds: { minX: number; minY: number; width: number; height: number };
}

const PROVIDER_PALETTE: Record<string, { color: string; shortCode: string; label?: string }> = {
  openai: { color: 'var(--rx-success)', shortCode: 'OP', label: 'OpenAI' },
  codex: { color: 'var(--rx-accent)', shortCode: 'CX', label: 'Codex' },
  claude: { color: 'var(--rx-warning)', shortCode: 'AN', label: 'Claude' },
  anthropic: { color: 'var(--rx-warning)', shortCode: 'AN', label: 'Anthropic' },
  gemini: { color: 'var(--rx-accent)', shortCode: 'GM', label: 'Gemini' },
  deepseek: { color: 'var(--rx-purple)', shortCode: 'DS', label: 'DeepSeek' },
  openrouter: { color: 'var(--rx-purple)', shortCode: 'OR', label: 'OpenRouter' },
  groq: { color: 'var(--rx-warning)', shortCode: 'GQ', label: 'Groq' },
  ollama: { color: 'var(--rx-slate-bar)', shortCode: 'OL', label: 'Ollama' }
};

export function providerVisual(providerId: string): { color: string; shortCode: string; label?: string } {
  const lower = providerId.trim().toLowerCase();
  if (PROVIDER_PALETTE[lower]) return PROVIDER_PALETTE[lower];
  for (const [key, entry] of Object.entries(PROVIDER_PALETTE)) {
    if (lower.startsWith(`${key}-`) || lower.includes(key)) {
      return { color: entry.color, shortCode: entry.shortCode };
    }
  }
  const clean = providerId.replace(/[^a-zA-Z0-9]/g, '').toUpperCase();
  return { color: 'var(--rx-accent)', shortCode: (clean.slice(0, 2) || 'PR') };
}

export function deduplicateTopologyProviders(
  connections: Array<{ provider?: unknown; name?: unknown; isActive?: unknown }>,
  nodes: Array<{ id?: unknown; name?: unknown }> = []
): TopologyProviderInput[] {
  const nodeNameById = new Map<string, string>();
  for (const node of nodes) {
    if (typeof node.id === 'string' && typeof node.name === 'string' && node.name.trim()) {
      nodeNameById.set(node.id, node.name.trim());
    }
  }
  const seen = new Set<string>();
  const out: TopologyProviderInput[] = [];
  for (const conn of connections) {
    if (conn.isActive === false) continue;
    if (typeof conn.provider !== 'string' || !conn.provider.trim()) continue;
    const provider = conn.provider.trim();
    const key = provider.toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    const visual = providerVisual(provider);
    const connName = typeof conn.name === 'string' && conn.name.trim() ? conn.name.trim() : '';
    const nodeName = nodeNameById.get(provider) ?? '';
    const label = nodeName || connName || visual.label || provider;
    out.push({ id: `provider-${key}`, provider, name: label });
  }
  return out;
}

function cubicEdgePath(
  sx: number,
  sy: number,
  tx: number,
  ty: number,
  side: 'top' | 'bottom' | 'left' | 'right'
): string {
  const dx = tx - sx;
  const dy = ty - sy;
  const curvature = 0.45;
  let c1x = sx;
  let c1y = sy;
  let c2x = tx;
  let c2y = ty;
  if (side === 'top' || side === 'bottom') {
    c1y = sy + dy * curvature;
    c2y = ty - dy * curvature;
  } else {
    c1x = sx + dx * curvature;
    c2x = tx - dx * curvature;
  }
  return `M ${sx.toFixed(1)} ${sy.toFixed(1)} C ${c1x.toFixed(1)} ${c1y.toFixed(1)}, ${c2x.toFixed(1)} ${c2y.toFixed(1)}, ${tx.toFixed(1)} ${ty.toFixed(1)}`;
}

export function buildTopologyLayout(
  providers: TopologyProviderInput[],
  activeProviders: Set<string>,
  lastProvider: string | null,
  errorProvider: string | null
): TopologyLayout {
  const hubW = 136;
  const hubH = 44;
  const nodeW = 176;
  const nodeH = 44;
  const count = providers.length;
  const hub = { x: -hubW / 2, y: -hubH / 2, width: hubW, height: hubH, activeCount: activeProviders.size };

  if (count === 0) {
    return {
      hub,
      nodes: [],
      edges: [],
      bounds: { minX: -220, minY: -140, width: 440, height: 280 }
    };
  }

  const minRx = ((nodeW + 28) * count) / (2 * Math.PI);
  const rx = Math.max(250, minRx);
  const ry = Math.max(155, rx * 0.56);
  const lastKey = lastProvider?.trim().toLowerCase() ?? '';
  const errorKey = errorProvider?.trim().toLowerCase() ?? '';

  const nodes: TopologyNodeLayout[] = [];
  const edges: TopologyEdgeLayout[] = [];

  providers.forEach((p, index) => {
    const key = p.provider.toLowerCase();
    const active = activeProviders.has(key);
    const last = !active && key === lastKey;
    const error = !active && key === errorKey;
    const visual = providerVisual(p.provider);
    const angle = -Math.PI / 2 + (2 * Math.PI * index) / count;
    const cx = rx * Math.cos(angle);
    const cy = ry * Math.sin(angle);
    const x = cx - nodeW / 2;
    const y = cy - nodeH / 2;

    let side: 'top' | 'bottom' | 'left' | 'right';
    let sx = 0;
    let sy = 0;
    let tx = cx;
    let ty = cy;
    if (Math.abs(angle + Math.PI / 2) < Math.PI / 4 || Math.abs(angle - 1.5 * Math.PI) < Math.PI / 4) {
      side = 'top';
      sy = -hubH / 2;
      ty = y + nodeH;
    } else if (Math.abs(angle - Math.PI / 2) < Math.PI / 4) {
      side = 'bottom';
      sy = hubH / 2;
      ty = y;
    } else if (cx >= 0) {
      side = 'right';
      sx = hubW / 2;
      tx = x;
    } else {
      side = 'left';
      sx = -hubW / 2;
      tx = x + nodeW;
    }

    nodes.push({
      id: p.id,
      provider: p.provider,
      label: p.name,
      shortCode: visual.shortCode,
      color: visual.color,
      x,
      y,
      width: nodeW,
      height: nodeH,
      active,
      last,
      error
    });

    const state: TopologyEdgeLayout['state'] = active ? 'active' : error ? 'error' : last ? 'last' : 'idle';
    edges.push({
      id: `edge-${p.id}`,
      provider: p.provider,
      path: cubicEdgePath(sx, sy, tx, ty, side),
      state,
      color: state === 'active' ? 'var(--rx-accent)' : state === 'error' ? 'var(--rx-danger)' : state === 'last' ? 'var(--rx-warning)' : 'var(--rx-border)'
    });
  });

  const padX = nodeW / 2 + 48;
  const padY = nodeH / 2 + 48;
  return {
    hub,
    nodes,
    edges,
    bounds: {
      minX: -(rx + padX),
      minY: -(ry + padY),
      width: (rx + padX) * 2,
      height: (ry + padY) * 2
    }
  };
}

export function normalizeLiveSnapshot(raw: unknown): UsageLiveSnapshot | null {
  if (!raw || typeof raw !== 'object') return null;
  const obj = raw as Record<string, unknown>;
  const activeRequests: ActiveRequestSnapshot[] = Array.isArray(obj.activeRequests)
    ? obj.activeRequests
        .filter((item): item is Record<string, unknown> => Boolean(item && typeof item === 'object'))
        .map((item) => ({
          provider: typeof item.provider === 'string' ? item.provider : '',
          model: typeof item.model === 'string' ? item.model : '',
          requestedModel: typeof item.requestedModel === 'string' ? item.requestedModel : null,
          startedAt: typeof item.startedAt === 'number' && Number.isFinite(item.startedAt) ? item.startedAt : 0
        }))
        .filter((item) => item.provider.length > 0)
    : [];
  const recentRequests: RecentRequestSnapshot[] = Array.isArray(obj.recentRequests)
    ? obj.recentRequests
        .filter((item): item is Record<string, unknown> => Boolean(item && typeof item === 'object'))
        .map((item) => ({
          timestamp: typeof item.timestamp === 'string' ? item.timestamp : '',
          provider: typeof item.provider === 'string' ? item.provider : null,
          model: typeof item.model === 'string' ? item.model : null,
          requestedModel: typeof item.requestedModel === 'string' ? item.requestedModel : null,
          promptTokens: typeof item.promptTokens === 'number' && Number.isFinite(item.promptTokens) ? item.promptTokens : 0,
          completionTokens: typeof item.completionTokens === 'number' && Number.isFinite(item.completionTokens) ? item.completionTokens : 0,
          cachedTokens: typeof item.cachedTokens === 'number' && Number.isFinite(item.cachedTokens) ? item.cachedTokens : 0,
          status: typeof item.status === 'number' && Number.isFinite(item.status) ? item.status : 200
        }))
    : [];
  return {
    activeRequests,
    recentRequests,
    lastProvider: typeof obj.lastProvider === 'string' ? obj.lastProvider : null,
    errorProvider: typeof obj.errorProvider === 'string' ? obj.errorProvider : null
  };
}

export function formatRelativeAge(timestamp: string, nowMs = Date.now()): string {
  const parsed = Date.parse(timestamp);
  if (!Number.isFinite(parsed)) return '—';
  const diff = Math.max(0, Math.floor((nowMs - parsed) / 1000));
  if (diff < 60) return `${diff}s ago`;
  if (diff < 3600) return `${Math.floor(diff / 60)}m ago`;
  if (diff < 86400) return `${Math.floor(diff / 3600)}h ago`;
  return `${Math.floor(diff / 86400)}d ago`;
}
