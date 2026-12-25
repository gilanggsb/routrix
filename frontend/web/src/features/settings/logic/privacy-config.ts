import type {
  PrivacyAction,
  PrivacyAllowlist,
  PrivacyCategories,
  PrivacyCategory,
  PrivacyCustomRule,
  PrivacyFirewallConfig,
  PrivacyGuardFailure,
  PrivacyMode
} from './privacy-types.ts';
import { CUSTOM_RULE_LIMITS, PRIVACY_CATEGORIES } from './privacy-types.ts';
import { asRecord } from './privacy-util.ts';
import { clonePrivacyNer, defaultPrivacyNer, extractPrivacyNer } from './privacy-ner-config.ts';

/** Validate whether a value is a supported firewall mode. */
export function isPrivacyMode(value: unknown): value is PrivacyMode {
  return value === 'off' || value === 'log_only' || value === 'redact' || value === 'block';
}

/** Validate whether a value is a supported per-category action. */
export function isPrivacyAction(value: unknown): value is PrivacyAction {
  return value === 'log_only' || value === 'redact' || value === 'block';
}

/** Validate whether a value is a supported guard failure setting. */
export function isGuardFailure(value: unknown): value is PrivacyGuardFailure {
  return value === 'fail_closed' || value === 'fail_open';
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
      person: 'log_only',
      address: 'log_only',
      credential: 'log_only',
      secret: 'log_only'
    },
    customRules: [],
    disabledRules: [],
    allowlist: { literals: [], regex: [] },
    ruleActions: {},
    onGuardFailure: 'fail_closed',
    ner: defaultPrivacyNer()
  };
}

/**
 * Recommended preset: credential block; secret, email, phone, NIK and card redact;
 * IP, person and address log_only.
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
      person: 'log_only',
      address: 'log_only',
      credential: 'block',
      secret: 'redact'
    },
    customRules: [],
    disabledRules: [],
    allowlist: { literals: [], regex: [] },
    ruleActions: {},
    onGuardFailure: 'fail_closed',
    ner: defaultPrivacyNer()
  };
}

/** Return a shallow copy of categories containing all nine keys. */
export function clonePrivacyCategories(categories: PrivacyCategories): PrivacyCategories {
  return {
    email: categories.email,
    phone: categories.phone,
    nik: categories.nik,
    card: categories.card,
    ip: categories.ip,
    person: categories.person,
    address: categories.address,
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
  return {
    mode: obj.mode,
    categories,
    customRules: extractCustomRules(obj.customRules),
    disabledRules: stringList(obj.disabledRules),
    allowlist: extractAllowlist(obj.allowlist),
    ruleActions: extractRuleActions(obj.ruleActions),
    onGuardFailure: isGuardFailure(obj.onGuardFailure) ? obj.onGuardFailure : 'fail_closed',
    ner: extractPrivacyNer(obj.ner)
  };
}

function stringList(raw: unknown): string[] {
  return Array.isArray(raw) ? raw.filter((v): v is string => typeof v === 'string') : [];
}

function extractAllowlist(raw: unknown): PrivacyAllowlist {
  const obj = asRecord(raw);
  return { literals: stringList(obj?.literals), regex: stringList(obj?.regex) };
}

function extractRuleActions(raw: unknown): Record<string, PrivacyAction> {
  const obj = asRecord(raw);
  const out: Record<string, PrivacyAction> = {};
  for (const [id, action] of Object.entries(obj ?? {})) {
    if (isPrivacyAction(action)) out[id] = action;
  }
  return out;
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

/** Build the PATCH /api/settings payload, always including all nine categories and the rules. */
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
      })),
      disabledRules: [...(config.disabledRules ?? [])],
      allowlist: {
        literals: [...(config.allowlist?.literals ?? [])],
        regex: [...(config.allowlist?.regex ?? [])]
      },
      ruleActions: { ...(config.ruleActions ?? {}) },
      onGuardFailure: isGuardFailure(config.onGuardFailure) ? config.onGuardFailure : 'fail_closed',
      ner: clonePrivacyNer(config.ner)
    }
  };
}
