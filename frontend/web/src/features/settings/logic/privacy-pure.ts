export type PrivacyMode = 'off' | 'log_only' | 'block';
export type PrivacyAction = 'log_only' | 'block';

export const PRIVACY_CATEGORIES = [
  'email',
  'phone',
  'nik',
  'card',
  'ip',
  'credential'
] as const;

export type PrivacyCategory = (typeof PRIVACY_CATEGORIES)[number];
export type PrivacyCategories = Record<PrivacyCategory, PrivacyAction>;

export interface PrivacyFirewallConfig {
  mode: PrivacyMode;
  categories: PrivacyCategories;
}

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
  { id: 'credential', label: 'Credential', description: 'Provider and Routrix API keys' }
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

export interface PrivacyBadgeInfo {
  mode: string;
  count: number;
  blocked: boolean;
  scanMs: number | null;
  findings: Record<string, number>;
}

/** Validate whether a value is a supported firewall mode. */
export function isPrivacyMode(value: unknown): value is PrivacyMode {
  return value === 'off' || value === 'log_only' || value === 'block';
}

/** Validate whether a value is a supported per-category action. */
export function isPrivacyAction(value: unknown): value is PrivacyAction {
  return value === 'log_only' || value === 'block';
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
      credential: 'log_only'
    }
  };
}

/** Recommended preset: credential set to block, all other categories log_only. */
export function recommendedPrivacyPreset(
  currentMode: PrivacyMode = 'log_only'
): PrivacyFirewallConfig {
  return {
    mode: currentMode === 'off' ? 'log_only' : currentMode,
    categories: {
      email: 'log_only',
      phone: 'log_only',
      nik: 'log_only',
      card: 'log_only',
      ip: 'log_only',
      credential: 'block'
    }
  };
}

/** Return a shallow copy of categories containing all six keys. */
export function clonePrivacyCategories(categories: PrivacyCategories): PrivacyCategories {
  return {
    email: categories.email,
    phone: categories.phone,
    nik: categories.nik,
    card: categories.card,
    ip: categories.ip,
    credential: categories.credential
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
  const fallbackAction: PrivacyAction = obj.mode === 'block' ? 'block' : 'log_only';
  const rawCats =
    typeof obj.categories === 'object' && obj.categories !== null && !Array.isArray(obj.categories)
      ? (obj.categories as Record<string, unknown>)
      : {};

  const categories = {} as PrivacyCategories;
  for (const key of PRIVACY_CATEGORIES) {
    const candidate = rawCats[key];
    categories[key] = isPrivacyAction(candidate) ? candidate : fallbackAction;
  }
  return { mode: obj.mode, categories };
}

/** Build the PATCH /api/settings payload, always including all six categories. */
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
      categories
    }
  };
}

/** True when the persistent warning should be shown (any mode other than off). */
export function shouldShowPrivacyWarning(mode: PrivacyMode): boolean {
  return mode !== 'off';
}

/** Human-readable label for a firewall mode. */
export function privacyModeLabel(mode: PrivacyMode): string {
  if (mode === 'off') return 'Off';
  if (mode === 'block') return 'Block';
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
    body: 'Prompts are scanned and finding counts are recorded without storing values. Requests are not rejected in Log only mode.',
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
    findings
  };
}

/** Format tooltip details for a Usage privacy badge. */
export function formatPrivacyBadgeTitle(info: PrivacyBadgeInfo): string {
  const parts: string[] = [];
  if (info.mode) parts.push(`Mode: ${info.mode}`);
  parts.push(info.blocked ? 'Blocked request' : 'Logged only');
  parts.push(`Findings: ${info.count}`);
  const breakdown = Object.entries(info.findings)
    .map(([rule, n]) => `${rule} (${n})`)
    .join(', ');
  if (breakdown) parts.push(breakdown);
  if (info.scanMs !== null) parts.push(`Scan: ${info.scanMs} ms`);
  return parts.join(' · ');
}
