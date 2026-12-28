export type PrivacyMode = 'off' | 'log_only' | 'redact' | 'block';
export type PrivacyAction = 'log_only' | 'redact' | 'block';
/** What the gateway does when a runtime safety check fails. */
export type PrivacyGuardFailure = 'fail_closed' | 'fail_open';

export const PRIVACY_CATEGORIES = [
  'email',
  'phone',
  'nik',
  'card',
  'ip',
  'person',
  'address',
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

/** Values the firewall must not report: exact literals and regexes (searched, not anchored). */
export interface PrivacyAllowlist {
  literals: string[];
  regex: string[];
}

/** Per-label confidence thresholds for the optional local NER model. */
export interface PrivacyNerThresholds {
  person: number;
  address: number;
}

/** Global NER settings stored in `privacyFirewall.ner`. */
export interface PrivacyNerConfig {
  enabled: boolean;
  thresholds: PrivacyNerThresholds;
  /** Minutes of idle time before the model is freed from RAM. */
  idleUnloadMinutes: number;
  /** Scans that may run the model at once: 1 or 2. */
  concurrency: number;
}

export interface PrivacyFirewallConfig {
  mode: PrivacyMode;
  categories: PrivacyCategories;
  customRules: PrivacyCustomRule[];
  /** Catalog rule ids that are switched off. Credential rules cannot be disabled. */
  disabledRules: string[];
  allowlist: PrivacyAllowlist;
  /** Per-rule action overrides, keyed by rule id. */
  ruleActions: Record<string, PrivacyAction>;
  onGuardFailure: PrivacyGuardFailure;
  ner?: PrivacyNerConfig;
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
  { id: 'person', label: 'Person name', description: 'Names need the NER model to be detected' },
  { id: 'address', label: 'Address', description: 'Addresses need the NER model to be detected' },
  { id: 'credential', label: 'Credential', description: 'Provider API keys. Routrix credentials above are always blocked.' },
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
  /** The NER model could not scan this request: only the regex detectors ran. */
  nerPartial: boolean;
}

