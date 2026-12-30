/** Privacy tool data of the Playground chat. */

/** One field of the diff the user is asked to approve. */
export interface PrivacyChange {
  field: string;
  before: string;
  after: string;
  weakens: boolean;
}

/** The server asks before it saves a privacy change the model proposed. */
export interface PrivacyApproval {
  kind: 'privacy';
  token: string;
  changes: PrivacyChange[];
  weakens: boolean;
}

function isChange(value: unknown): value is PrivacyChange {
  if (typeof value !== 'object' || value === null) return false;
  const change = value as Record<string, unknown>;
  return (
    typeof change.field === 'string' &&
    typeof change.before === 'string' &&
    typeof change.after === 'string' &&
    typeof change.weakens === 'boolean'
  );
}

/** Null unless the whole diff is readable: the user must never approve a partial one. */
export function parsePrivacyApproval(frame: Record<string, unknown>): PrivacyApproval | null {
  const { token, changes, weakens } = frame;
  if (typeof token !== 'string' || !token) return null;
  if (!Array.isArray(changes) || changes.length === 0 || !changes.every(isChange)) return null;
  return {
    kind: 'privacy',
    token,
    changes: changes.map(({ field, before, after, weakens }) => ({ field, before, after, weakens })),
    weakens: weakens === true || changes.some((change) => change.weakens)
  };
}

/** Which tools the pending request is reading, or null when it is not reading. */
export function readingSource(
  tools: readonly { status: string; source?: 'privacy' }[],
  usagePending: boolean,
  privacyPending: boolean
): 'usage' | 'privacy' | null {
  if (tools.length) {
    const running = tools.find((tool) => tool.status === 'running');
    return running ? (running.source ?? 'usage') : null;
  }
  if (usagePending) return 'usage';
  return privacyPending ? 'privacy' : null;
}
