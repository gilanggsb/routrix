import { formatEstimatedUsd } from '../../usage/logic/daily-usage.ts';

export function overviewCost(cost: number, requests: number): string {
  return cost === 0 && requests > 0 ? '—' : formatEstimatedUsd(cost);
}

export function topModels<T extends { requests: number }>(items: T[]): T[] {
  return [...items].sort((a, b) => b.requests - a.requests).slice(0, 5);
}

export function configurationChecklist(providers: number | null, keys: number | null) {
  if (providers === null || keys === null || (providers > 0 && keys > 0)) return null;
  return { providers: providers === 0, keys: keys === 0 };
}

export function clientBaseUrl(origin: unknown): { label: 'Base URL' | 'API Path'; value: string } {
  if (typeof origin !== 'string') return { label: 'API Path', value: '/v1' };
  const trimmed = origin.trim();
  if (!trimmed) return { label: 'API Path', value: '/v1' };
  try {
    const parsed = new URL(trimmed);
    const validScheme = parsed.protocol === 'http:' || parsed.protocol === 'https:';
    const pureOrigin = parsed.pathname === '/' && !parsed.search && !parsed.hash && !parsed.username && !parsed.password;
    if (!validScheme || !pureOrigin) return { label: 'API Path', value: '/v1' };
    return { label: 'Base URL', value: `${parsed.origin}/v1` };
  } catch {
    return { label: 'API Path', value: '/v1' };
  }
}

export async function copyApiPath(value: string, clipboard: Pick<Clipboard, 'writeText'> | undefined): Promise<boolean> {
  if (!clipboard) return false;
  try {
    await clipboard.writeText(value);
    return true;
  } catch {
    return false;
  }
}
