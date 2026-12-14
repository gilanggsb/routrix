import type { UsageBreakdownItem, UsageBreakdownResponse, UsageModelProviderDetail } from '../../../lib/api-client';

export interface AllocatedBreakdownRow {
  key: string;
  label: string;
  providerLabel: string;
  requestedModel: string | null;
  requests: number;
  lastUsed: string | null;
  promptTokens: number;
  cachedTokens: number;
  completionTokens: number;
  totalTokens: number;
  inputCost: number;
  cachedCost: number;
  outputCost: number;
  totalCost: number;
}

export interface GroupedBreakdownRow {
  groupKey: string;
  summary: AllocatedBreakdownRow;
  children: AllocatedBreakdownRow[];
}

export function allocateCosts(
  promptTokens: number,
  cachedTokens: number,
  completionTokens: number,
  totalCost: number
): { inputCost: number; cachedCost: number; outputCost: number } {
  const safePrompt = Math.max(0, promptTokens);
  const safeComp = Math.max(0, completionTokens);
  const safeCached = Math.min(Math.max(0, cachedTokens), safePrompt);
  const nonCachedInput = Math.max(0, safePrompt - safeCached);
  const totalTok = safePrompt + safeComp;
  const safeCost = Number.isFinite(totalCost) ? Math.max(0, totalCost) : 0;
  if (totalTok <= 0 || safeCost <= 0) {
    return { inputCost: 0, cachedCost: 0, outputCost: 0 };
  }
  return {
    inputCost: nonCachedInput * (safeCost / totalTok),
    cachedCost: safeCached * (safeCost / totalTok),
    outputCost: safeComp * (safeCost / totalTok)
  };
}

export function toAllocatedRow(
  item: UsageBreakdownItem,
  key: string,
  providerLabel = '—',
  requestedModel: string | null = null
): AllocatedBreakdownRow {
  const cachedTokens = item.cachedTokens ?? 0;
  const costs = allocateCosts(item.promptTokens, cachedTokens, item.completionTokens, item.cost);
  return {
    key,
    label: item.label || 'No label',
    providerLabel,
    requestedModel,
    requests: item.requests,
    lastUsed: item.lastUsed ?? null,
    promptTokens: item.promptTokens,
    cachedTokens,
    completionTokens: item.completionTokens,
    totalTokens: item.totalTokens,
    ...costs,
    totalCost: item.cost
  };
}

export function groupModelBreakdownRows(
  breakdown: UsageBreakdownResponse | null
): GroupedBreakdownRow[] {
  if (!breakdown) return [];
  const details: UsageModelProviderDetail[] = breakdown.modelDetails ?? [];
  if (details.length === 0) {
    return breakdown.models.items.map((item, idx) => {
      const row = toAllocatedRow(item, `m-${idx}-${item.label}`);
      return { groupKey: row.label, summary: row, children: [] };
    });
  }

  const groups = new Map<string, GroupedBreakdownRow>();
  details.forEach((d, idx) => {
    const key = d.model || 'No model';
    const costs = allocateCosts(d.promptTokens, d.cachedTokens, d.completionTokens, d.cost);
    const child: AllocatedBreakdownRow = {
      key: `${key}-${d.providerId ?? 'none'}-${d.requestedModel ?? 'direct'}-${idx}`,
      label: key,
      providerLabel: d.providerLabel || d.providerId || '—',
      requestedModel: d.requestedModel ?? null,
      requests: d.requests,
      lastUsed: d.lastUsed ?? null,
      promptTokens: d.promptTokens,
      cachedTokens: d.cachedTokens,
      completionTokens: d.completionTokens,
      totalTokens: d.totalTokens,
      ...costs,
      totalCost: d.cost
    };
    const existing = groups.get(key);
    if (!existing) {
      groups.set(key, {
        groupKey: key,
        summary: { ...child, key: `group-${key}`, providerLabel: '—', requestedModel: null },
        children: [child]
      });
    } else {
      const s = existing.summary;
      s.requests += child.requests;
      s.promptTokens += child.promptTokens;
      s.cachedTokens += child.cachedTokens;
      s.completionTokens += child.completionTokens;
      s.totalTokens += child.totalTokens;
      s.inputCost += child.inputCost;
      s.cachedCost += child.cachedCost;
      s.outputCost += child.outputCost;
      s.totalCost += child.totalCost;
      if (child.lastUsed && (!s.lastUsed || child.lastUsed > s.lastUsed)) {
        s.lastUsed = child.lastUsed;
      }
      existing.children.push(child);
    }
  });
  return [...groups.values()];
}
