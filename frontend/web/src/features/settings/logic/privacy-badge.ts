import type {
  PrivacyBadgeInfo,
  PrivacyGuardErrorInfo,
  PrivacyRestoreInfo,
  PrivacyShadowInfo
} from './privacy-types.ts';
import { asRecord, nonNegativeInt, text } from './privacy-util.ts';
import { describeFindings } from './privacy-finding-label.ts';

/** Parse requestDetails.data.privacy for the Usage badge. Returns null when absent or invalid. */
export function extractPrivacyBadgeInfo(data: unknown): PrivacyBadgeInfo | null {
  if (typeof data !== 'object' || data === null || Array.isArray(data)) {
    return null;
  }
  const privacy = (data as Record<string, unknown>).privacy;
  if (typeof privacy !== 'object' || privacy === null || Array.isArray(privacy)) {
    return null;
  }
  const obj = privacy as Record<string, unknown>;
  const findings: Record<string, number> = {};
  let count = 0;

  if (typeof obj.findings === 'object' && obj.findings !== null && !Array.isArray(obj.findings)) {
    for (const [key, value] of Object.entries(obj.findings as Record<string, unknown>)) {
      if (typeof value === 'number' && Number.isFinite(value) && value > 0) {
        findings[key] = value;
        count += value;
      }
    }
  }

  return {
    mode: typeof obj.mode === 'string' ? obj.mode : '',
    count,
    blocked: Boolean(obj.blocked),
    scanMs: typeof obj.scanMs === 'number' && Number.isFinite(obj.scanMs) ? obj.scanMs : null,
    findings,
    redacted: nonNegativeInt(obj.redacted),
    restore: parseRestore(obj.restore),
    shadow: parseShadow(obj.shadow),
    guardError: parseGuardError(obj.guardError),
    nerPartial: obj.nerPartial === true
  };
}
function parseRestore(value: unknown): PrivacyRestoreInfo | null {
  const obj = asRecord(value);
  if (!obj) return null;
  return { restored: nonNegativeInt(obj.restored), unresolved: nonNegativeInt(obj.unresolved) };
}

function parseShadow(value: unknown): PrivacyShadowInfo | null {
  const obj = asRecord(value);
  if (!obj || typeof obj.ok !== 'boolean') return null;
  return { ok: obj.ok, stage: text(obj.stage), reason: text(obj.reason) };
}

function parseGuardError(value: unknown): PrivacyGuardErrorInfo | null {
  const obj = asRecord(value);
  if (!obj) return null;
  return {
    stage: text(obj.stage),
    reason: text(obj.reason),
    field: text(obj.field),
    category: typeof obj.category === 'string' ? obj.category : null
  };
}

/** Tooltip for the guard error badge: stage, reason, field and category (never values). */
export function formatGuardErrorTitle(error: PrivacyGuardErrorInfo): string {
  const parts = [`Stage: ${error.stage || 'unknown'}`, `Reason: ${error.reason || 'unknown'}`];
  if (error.field) parts.push(`Field: ${error.field}`);
  if (error.category) parts.push(`Category: ${error.category}`);
  return parts.join(' · ');
}

/** Format tooltip details for a Usage privacy badge. */
export function formatPrivacyBadgeTitle(info: PrivacyBadgeInfo): string {
  const parts: string[] = [];
  if (info.mode) parts.push(`Mode: ${info.mode}`);
  parts.push(info.blocked ? 'Blocked request' : 'Logged only');
  parts.push(`Findings: ${info.count}`);
  if (info.redacted > 0) parts.push(`Redacted: ${info.redacted}`);
  if (info.restore) {
    parts.push(`Restored: ${info.restore.restored}`);
    if (info.restore.unresolved > 0) parts.push(`Unresolved: ${info.restore.unresolved}`);
  }
  if (info.shadow) {
    parts.push(
      info.shadow.ok
        ? 'Shadow check: ok'
        : `Shadow check failed: ${info.shadow.stage || 'unknown'}/${info.shadow.reason || 'unknown'}`
    );
  }
  if (info.nerPartial) parts.push('NER partial: regex detectors only');
  const breakdown = describeFindings(info.findings)
    .map((item) => `${item.label} (${item.count})`)
    .join(', ');
  if (breakdown) parts.push(breakdown);
  if (info.scanMs !== null) parts.push(`Scan: ${info.scanMs} ms`);
  return parts.join(' · ');
}

export interface PrivacyChip {
  label: string;
  tone: 'danger' | 'info';
  title: string;
  /** Set only for the guard error chip, which is announced as a status. */
  isError: boolean;
}

/**
 * Pick the single most important privacy chip for a Usage row.
 * Priority: privacy error > blocked > redacted > shadow failed > findings > none.
 * The title holds the full detail so nothing is lost.
 */
export function pickPrivacyChip(info: PrivacyBadgeInfo | null): PrivacyChip | null {
  if (!info) return null;
  const title = formatPrivacyBadgeTitle(info);
  if (info.guardError) {
    return {
      label: `privacy error · ${info.guardError.stage}/${info.guardError.reason}`,
      tone: 'danger',
      title: `${formatGuardErrorTitle(info.guardError)} · ${title}`,
      isError: true
    };
  }
  if (info.blocked) {
    return { label: `Blocked · ${info.count}`, tone: 'danger', title, isError: false };
  }
  if (info.redacted > 0) {
    return { label: `${info.redacted} redacted`, tone: 'info', title, isError: false };
  }
  if (info.shadow && !info.shadow.ok) {
    return {
      label: `shadow failed · ${info.shadow.stage}/${info.shadow.reason}`,
      tone: 'danger',
      title,
      isError: false
    };
  }
  if (info.count > 0) {
    return {
      label: `${info.count} ${info.count === 1 ? 'finding' : 'findings'}`,
      tone: 'info',
      title,
      isError: false
    };
  }
  return null;
}
