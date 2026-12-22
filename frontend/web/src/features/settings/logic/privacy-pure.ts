export type PrivacyMode = 'off' | 'log_only' | 'redact' | 'block';
export type PrivacyAction = 'log_only' | 'redact' | 'block';

export const PRIVACY_CATEGORIES = [
  'email',
  'phone',
  'nik',
  'card',
  'ip',
  'credential',
  'secret'
] as const;

export type PrivacyCategory = (typeof PRIVACY_CATEGORIES)[number];
export type PrivacyCategories = Record<PrivacyCategory, PrivacyAction>;

/** One custom detection rule, as stored in `privacyFirewall.customRules`. */
export interface PrivacyCustomRule {
  id: string;
  keywords: string[];
  regex: string;
  category: PrivacyCategory;
  enabled: boolean;
}

export interface PrivacyFirewallConfig {
  mode: PrivacyMode;
  categories: PrivacyCategories;
  customRules: PrivacyCustomRule[];
}

/** Limits mirror apps/server/src/features/privacy/custom_rules.rs. */
export const CUSTOM_RULE_LIMITS = {
  maxRules: 50,
  maxKeywords: 20,
  minKeywordChars: 3,
  maxKeywordBytes: 100,
  maxRegexBytes: 500,
  maxIdBytes: 40
} as const;

export interface PrivacyCategoryMeta {
  id: PrivacyCategory;
  label: string;
  description: string;
}

export const PRIVACY_CATEGORY_META: readonly PrivacyCategoryMeta[] = [
  { id: 'email', label: 'Email', description: 'Email addresses' },
  { id: 'phone', label: 'Phone', description: 'Phone numbers' },
  { id: 'nik', label: 'NIK', description: 'Indonesian national ID numbers' },
  { id: 'card', label: 'Card', description: 'Payment card numbers' },
  { id: 'ip', label: 'IP address', description: 'IPv4 and IPv6 addresses' },
  { id: 'credential', label: 'Credential', description: 'Provider and Routrix API keys' },
  { id: 'secret', label: 'Secret', description: 'Other keys and tokens found by shape or custom rules' }
];

export interface ModeChangeDialogState {
  open: boolean;
  currentMode: PrivacyMode;
  pendingMode: PrivacyMode | null;
}

export interface ModeChangeCopy {
  title: string;
  body: string;
  confirmLabel: string;
  danger: boolean;
}

export interface PrivacyGuardErrorInfo {
  stage: string;
  reason: string;
  field: string;
  category: string | null;
}

export interface PrivacyShadowInfo {
  ok: boolean;
  stage: string;
  reason: string;
}

export interface PrivacyRestoreInfo {
  restored: number;
  unresolved: number;
}

export interface PrivacyBadgeInfo {
  mode: string;
  count: number;
  blocked: boolean;
  scanMs: number | null;
  findings: Record<string, number>;
  redacted: number;
  restore: PrivacyRestoreInfo | null;
  shadow: PrivacyShadowInfo | null;
  guardError: PrivacyGuardErrorInfo | null;
}

/** Validate whether a value is a supported firewall mode. */
export function isPrivacyMode(value: unknown): value is PrivacyMode {
  return value === 'off' || value === 'log_only' || value === 'redact' || value === 'block';
}

/** Validate whether a value is a supported per-category action. */
export function isPrivacyAction(value: unknown): value is PrivacyAction {
  return value === 'log_only' || value === 'redact' || value === 'block';
}

/** Fresh copy of the default policy (mode log_only, every category log_only). */
export function defaultPrivacyFirewall(): PrivacyFirewallConfig {
  return {
    mode: 'log_only',
    categories: {
      email: 'log_only',
      phone: 'log_only',
      nik: 'log_only',
      card: 'log_only',
      ip: 'log_only',
      credential: 'log_only',
      secret: 'log_only'
    },
    customRules: []
  };
}

/**
 * Recommended preset: credential block; secret, email, phone, NIK and card redact; IP log_only.
 * Matches PrivacyPolicy::recommended() on the server.
 */
export function recommendedPrivacyPreset(
  currentMode: PrivacyMode = 'log_only'
): PrivacyFirewallConfig {
  return {
    mode: currentMode === 'off' ? 'log_only' : currentMode,
    categories: {
      email: 'redact',
      phone: 'redact',
      nik: 'redact',
      card: 'redact',
      ip: 'log_only',
      credential: 'block',
      secret: 'redact'
    },
    customRules: []
  };
}

/** Return a shallow copy of categories containing all seven keys. */
export function clonePrivacyCategories(categories: PrivacyCategories): PrivacyCategories {
  return {
    email: categories.email,
    phone: categories.phone,
    nik: categories.nik,
    card: categories.card,
    ip: categories.ip,
    credential: categories.credential,
    secret: categories.secret
  };
}

/** Extract privacy firewall config from GET /api/settings body, falling back to default. */
export function extractPrivacyFirewallConfig(
  settingsBody: Record<string, unknown>
): PrivacyFirewallConfig {
  const raw = settingsBody.privacyFirewall;
  if (typeof raw !== 'object' || raw === null || Array.isArray(raw)) {
    return defaultPrivacyFirewall();
  }
  const obj = raw as Record<string, unknown>;
  if (!isPrivacyMode(obj.mode)) {
    return defaultPrivacyFirewall();
  }
  const fallbackAction: PrivacyAction =
    obj.mode === 'block' ? 'block' : obj.mode === 'redact' ? 'redact' : 'log_only';
  const rawCats =
    typeof obj.categories === 'object' && obj.categories !== null && !Array.isArray(obj.categories)
      ? (obj.categories as Record<string, unknown>)
      : {};

  const categories = {} as PrivacyCategories;
  for (const key of PRIVACY_CATEGORIES) {
    const candidate = rawCats[key];
    categories[key] = isPrivacyAction(candidate) ? candidate : fallbackAction;
  }
  return { mode: obj.mode, categories, customRules: extractCustomRules(obj.customRules) };
}

/** Lenient parse of stored rules: entries that are not valid rule objects are skipped. */
export function extractCustomRules(raw: unknown): PrivacyCustomRule[] {
  if (!Array.isArray(raw)) return [];
  const rules: PrivacyCustomRule[] = [];
  for (const item of raw) {
    const obj = asRecord(item);
    if (!obj || typeof obj.id !== 'string' || typeof obj.regex !== 'string') continue;
    if (!isPrivacyCategory(obj.category)) continue;
    const keywords = Array.isArray(obj.keywords)
      ? obj.keywords.filter((k): k is string => typeof k === 'string')
      : [];
    rules.push({
      id: obj.id,
      keywords,
      regex: obj.regex,
      category: obj.category,
      enabled: obj.enabled !== false
    });
  }
  return rules;
}

/** Validate whether a value is a supported detection category. */
export function isPrivacyCategory(value: unknown): value is PrivacyCategory {
  return typeof value === 'string' && (PRIVACY_CATEGORIES as readonly string[]).includes(value);
}

/** Copy of the rule list, so a draft never shares objects with saved state. */
export function cloneCustomRules(rules: readonly PrivacyCustomRule[]): PrivacyCustomRule[] {
  return rules.map((rule) => ({ ...rule, keywords: [...rule.keywords] }));
}

/** Build the PATCH /api/settings payload, always including all seven categories and the rules. */
export function buildPrivacyFirewallPatch(
  config: PrivacyFirewallConfig
): { privacyFirewall: PrivacyFirewallConfig } {
  const categories = {} as PrivacyCategories;
  for (const key of PRIVACY_CATEGORIES) {
    const candidate = config.categories[key];
    categories[key] = isPrivacyAction(candidate) ? candidate : 'log_only';
  }
  return {
    privacyFirewall: {
      mode: config.mode,
      categories,
      customRules: cloneCustomRules(config.customRules ?? []).map((rule) => ({
        id: rule.id.trim(),
        keywords: rule.keywords.map((k) => k.trim()),
        regex: rule.regex,
        category: rule.category,
        enabled: rule.enabled
      }))
    }
  };
}

/** Form state of the add/edit rule dialog. Keywords are one text box, one per line. */
export interface CustomRuleDraft {
  id: string;
  keywordsText: string;
  regex: string;
  category: PrivacyCategory;
  enabled: boolean;
}

export function emptyRuleDraft(): CustomRuleDraft {
  return { id: '', keywordsText: '', regex: '', category: 'secret', enabled: true };
}

export function ruleToDraft(rule: PrivacyCustomRule): CustomRuleDraft {
  return {
    id: rule.id,
    keywordsText: rule.keywords.join('\n'),
    regex: rule.regex,
    category: rule.category,
    enabled: rule.enabled
  };
}

/** Split a keyword box on new lines or commas, trimmed, empty entries dropped. */
export function parseKeywordsText(text: string): string[] {
  return text
    .split(/[\n,]/)
    .map((k) => k.trim())
    .filter((k) => k.length > 0);
}

export function draftToRule(draft: CustomRuleDraft): PrivacyCustomRule {
  return {
    id: draft.id.trim(),
    keywords: parseKeywordsText(draft.keywordsText),
    regex: draft.regex,
    category: draft.category,
    enabled: draft.enabled
  };
}

function byteLength(text: string): number {
  return new TextEncoder().encode(text).length;
}

function isRuleSlug(id: string): boolean {
  return (
    id.length > 0 &&
    byteLength(id) <= CUSTOM_RULE_LIMITS.maxIdBytes &&
    /^[a-z0-9][a-z0-9_-]*$/.test(id)
  );
}

/**
 * Client-side checks that mirror the server. Returns the first problem or null.
 * The regex is only length-checked: the server owns the Rust regex syntax.
 */
export function validateCustomRule(
  rule: PrivacyCustomRule,
  otherIds: readonly string[]
): string | null {
  if (!isRuleSlug(rule.id)) {
    return "Id must use lowercase letters, digits, '-' or '_' (max 40) and start with a letter or digit.";
  }
  if (otherIds.includes(rule.id)) return 'Id is already used by another rule.';
  if (rule.keywords.length < 1 || rule.keywords.length > CUSTOM_RULE_LIMITS.maxKeywords) {
    return 'Add 1 to 20 keywords.';
  }
  for (const keyword of rule.keywords) {
    if (
      [...keyword].length < CUSTOM_RULE_LIMITS.minKeywordChars ||
      byteLength(keyword) > CUSTOM_RULE_LIMITS.maxKeywordBytes
    ) {
      return 'Each keyword needs 3 to 100 characters.';
    }
  }
  if (rule.regex.length === 0 || byteLength(rule.regex) > CUSTOM_RULE_LIMITS.maxRegexBytes) {
    return 'Regex needs 1 to 500 characters.';
  }
  if (!isPrivacyCategory(rule.category)) return 'Pick a category.';
  return null;
}

/** Check the whole list (count, unique ids, each rule). Returns the first problem with its rule id. */
export function validateCustomRuleList(
  rules: readonly PrivacyCustomRule[]
): { ruleId: string | null; message: string } | null {
  if (rules.length > CUSTOM_RULE_LIMITS.maxRules) {
    return { ruleId: null, message: 'At most 50 custom rules.' };
  }
  for (let i = 0; i < rules.length; i += 1) {
    const others = rules.filter((_, j) => j !== i).map((r) => r.id);
    const message = validateCustomRule(rules[i], others);
    if (message) return { ruleId: rules[i].id, message };
  }
  return null;
}

/** Rule id named by a server error such as "custom rule 'my-rule': reason", or null. */
export function ruleIdFromServerError(message: string): string | null {
  const match = /custom rule '([^']+)'/.exec(message);
  return match ? match[1] : null;
}

/** Short dialog message from a server rule error: drops the "invalid privacy policy: custom rule 'id':" prefix. */
export function ruleDialogError(message: string): string {
  const match = /custom rule '[^']*':\s*(.+)$/.exec(message);
  return match ? match[1] : message;
}

export interface PrivacyScanFinding {
  category: string;
  ruleId: string;
  start: number;
  end: number;
  action: string;
}

/** Parse the POST /api/privacy/scan body. Entries with bad offsets are dropped. */
export function parseScanFindings(body: unknown): PrivacyScanFinding[] {
  const obj = asRecord(body);
  if (!obj || !Array.isArray(obj.findings)) return [];
  const findings: PrivacyScanFinding[] = [];
  for (const item of obj.findings) {
    const f = asRecord(item);
    if (!f || typeof f.start !== 'number' || typeof f.end !== 'number') continue;
    if (!Number.isInteger(f.start) || !Number.isInteger(f.end) || f.end <= f.start) continue;
    findings.push({
      category: text(f.category),
      ruleId: text(f.ruleId),
      start: f.start,
      end: f.end,
      action: text(f.action)
    });
  }
  return findings;
}

export interface HighlightSegment {
  text: string;
  finding: PrivacyScanFinding | null;
}

/**
 * Split text into plain and highlighted segments. Offsets are UTF-16 code units, so they
 * index the JS string directly. Overlaps and out-of-range findings are clamped.
 */
export function buildHighlightSegments(
  source: string,
  findings: readonly PrivacyScanFinding[]
): HighlightSegment[] {
  const sorted = [...findings].sort((a, b) => a.start - b.start || b.end - a.end);
  const segments: HighlightSegment[] = [];
  let cursor = 0;
  for (const finding of sorted) {
    const start = Math.max(finding.start, cursor);
    const end = Math.min(finding.end, source.length);
    if (start >= end) continue;
    if (start > cursor) segments.push({ text: source.slice(cursor, start), finding: null });
    segments.push({ text: source.slice(start, end), finding });
    cursor = end;
  }
  if (cursor < source.length) segments.push({ text: source.slice(cursor), finding: null });
  return segments;
}

/** True when the persistent warning should be shown (any mode other than off). */
export function shouldShowPrivacyWarning(mode: PrivacyMode): boolean {
  return mode !== 'off';
}

/** Human-readable label for a firewall mode. */
export function privacyModeLabel(mode: PrivacyMode): string {
  if (mode === 'off') return 'Off';
  if (mode === 'block') return 'Block';
  if (mode === 'redact') return 'Redact';
  return 'Log only';
}

/** Begin a mode change; opens confirmation dialog only when mode actually changes. */
export function requestModeChange(
  currentMode: PrivacyMode,
  nextMode: PrivacyMode
): ModeChangeDialogState {
  if (currentMode === nextMode) {
    return { open: false, currentMode, pendingMode: null };
  }
  return { open: true, currentMode, pendingMode: nextMode };
}

/** Cancel a pending mode change and keep the previous mode. */
export function cancelModeChange(state: ModeChangeDialogState): ModeChangeDialogState {
  return {
    open: false,
    currentMode: state.currentMode,
    pendingMode: null
  };
}

/** Confirmation dialog copy for switching to the target mode. */
export function getModeChangeCopy(nextMode: PrivacyMode): ModeChangeCopy {
  if (nextMode === 'block') {
    return {
      title: 'Switch to Block mode?',
      body: 'Requests containing sensitive data in categories set to Block will be rejected with HTTP 400. Clients may fail until sensitive data is removed. Prompts are scanned and findings are recorded without values.',
      confirmLabel: 'Enable Block mode',
      danger: true
    };
  }
  if (nextMode === 'redact') {
    return {
      title: 'Switch to Redact mode?',
      body: 'Values in categories set to Redact are replaced with placeholders such as <RTX_EMAIL_1> before the request reaches the provider. Routrix puts the original values back in the response. NIK and card numbers keep their last 4 digits in the placeholder. If a privacy check fails, the request is rejected and the reason is shown in Usage.',
      confirmLabel: 'Enable Redact mode',
      danger: false
    };
  }
  if (nextMode === 'off') {
    return {
      title: 'Turn off Privacy Firewall?',
      body: 'Prompts will no longer be scanned for secrets or personal data. Existing finding counts remain in past request details.',
      confirmLabel: 'Turn off firewall',
      danger: true
    };
  }
  return {
    title: 'Switch to Log only mode?',
    body: 'Prompts are scanned and finding counts are recorded without storing values. Categories set to Log only are left unchanged. Categories set to Redact or Block still redact or reject.',
    confirmLabel: 'Switch to Log only',
    danger: false
  };
}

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
    guardError: parseGuardError(obj.guardError)
  };
}

function asRecord(value: unknown): Record<string, unknown> | null {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

function nonNegativeInt(value: unknown): number {
  return typeof value === 'number' && Number.isFinite(value) && value > 0 ? value : 0;
}

function text(value: unknown): string {
  return typeof value === 'string' ? value : '';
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
  const breakdown = Object.entries(info.findings)
    .map(([rule, n]) => `${rule} (${n})`)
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
