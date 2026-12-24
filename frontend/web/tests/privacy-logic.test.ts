import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import {
  buildHighlightSegments,
  buildPrivacyFirewallPatch,
  cancelModeChange,
  defaultPrivacyFirewall,
  draftToRule,
  emptyRuleDraft,
  extractPrivacyFirewallConfig,
  getModeChangeCopy,
  isPrivacyAction,
  isPrivacyMode,
  parseScanFindings,
  PRIVACY_CATEGORIES,
  privacyModeLabel,
  recommendedPrivacyPreset,
  requestModeChange,
  ruleDialogError,
  ruleFormErrors,
  ruleIdFromServerError,
  shouldShowPrivacyWarning,
  validateCustomRule,
  validateCustomRuleList
} from '../src/features/settings/logic/privacy-pure.ts';

describe('privacy firewall config logic', () => {
  it('defaults to log_only across all categories and builds recommended preset', () => {
    const def = defaultPrivacyFirewall();
    assert.equal(def.mode, 'log_only');
    assert.deepEqual(Object.keys(def.categories).sort(), [...PRIVACY_CATEGORIES].sort());
    for (const cat of PRIVACY_CATEGORIES) {
      assert.equal(def.categories[cat], 'log_only');
    }

    const fromLogOnly = recommendedPrivacyPreset('log_only');
    assert.equal(fromLogOnly.mode, 'log_only');
    assert.equal(fromLogOnly.categories.credential, 'block');
    for (const cat of ['email', 'phone', 'nik', 'card'] as const) {
      assert.equal(fromLogOnly.categories[cat], 'redact');
    }
    assert.equal(fromLogOnly.categories.secret, 'redact');
    assert.equal(fromLogOnly.categories.ip, 'log_only');
    assert.equal(fromLogOnly.categories.person, 'log_only');
    assert.equal(fromLogOnly.categories.address, 'log_only');

    const fromOff = recommendedPrivacyPreset('off');
    assert.equal(fromOff.mode, 'log_only');
    assert.equal(fromOff.categories.credential, 'block');

    const fromBlock = recommendedPrivacyPreset('block');
    assert.equal(fromBlock.mode, 'block');
    assert.equal(fromBlock.categories.credential, 'block');
    assert.equal(fromBlock.categories.email, 'redact');

    const fromRedact = recommendedPrivacyPreset('redact');
    assert.equal(fromRedact.mode, 'redact');
  });

  it('accepts redact as a mode and as a category action', () => {
    assert.equal(isPrivacyMode('redact'), true);
    assert.equal(isPrivacyAction('redact'), true);
    assert.equal(isPrivacyMode('bogus'), false);
    assert.equal(isPrivacyAction('off'), false);
    assert.equal(privacyModeLabel('redact'), 'Redact');

    const config = extractPrivacyFirewallConfig({
      privacyFirewall: { mode: 'redact', categories: { email: 'block' } }
    });
    assert.equal(config.mode, 'redact');
    assert.equal(config.categories.email, 'block');
    assert.equal(config.categories.phone, 'redact');

    const patch = buildPrivacyFirewallPatch(config);
    assert.equal(patch.privacyFirewall.mode, 'redact');
    assert.equal(patch.privacyFirewall.categories.phone, 'redact');
  });

  it('always builds a PATCH payload with the full categories map and handles missing defaults', () => {
    const partialLike = {
      mode: 'block' as const,
      categories: { email: 'log_only' } as unknown as ReturnType<typeof defaultPrivacyFirewall>['categories'],
      customRules: [],
      disabledRules: [],
      allowlist: { literals: [], regex: [] },
      ruleActions: {},
      onGuardFailure: 'fail_closed' as const
    };
    const patch = buildPrivacyFirewallPatch(partialLike);
    assert.equal(patch.privacyFirewall.mode, 'block');
    assert.deepEqual(Object.keys(patch.privacyFirewall.categories).sort(), [...PRIVACY_CATEGORIES].sort());
    assert.equal(patch.privacyFirewall.categories.email, 'log_only');
    assert.equal(patch.privacyFirewall.categories.credential, 'log_only');
    assert.equal(patch.privacyFirewall.categories.person, 'log_only');
    assert.equal(patch.privacyFirewall.categories.address, 'log_only');

    assert.deepEqual(extractPrivacyFirewallConfig({}), defaultPrivacyFirewall());
    assert.deepEqual(extractPrivacyFirewallConfig({ privacyFirewall: 'bad' }), defaultPrivacyFirewall());

    const partialServer = extractPrivacyFirewallConfig({
      privacyFirewall: { mode: 'block', categories: { email: 'log_only' } }
    });
    assert.equal(partialServer.mode, 'block');
    assert.equal(partialServer.categories.email, 'log_only');
    assert.equal(partialServer.categories.credential, 'block');
  });
});

describe('privacy firewall mode change logic', () => {
  it('shows persistent warning only while mode is not off', () => {
    assert.equal(shouldShowPrivacyWarning('off'), false);
    assert.equal(shouldShowPrivacyWarning('log_only'), true);
    assert.equal(shouldShowPrivacyWarning('block'), true);
  });

  it('opens confirmation on mode change, keeps old mode on cancel, and uses stronger copy for block', () => {
    const unchanged = requestModeChange('log_only', 'log_only');
    assert.equal(unchanged.open, false);
    assert.equal(unchanged.pendingMode, null);
    assert.equal(unchanged.currentMode, 'log_only');

    const pending = requestModeChange('log_only', 'block');
    assert.equal(pending.open, true);
    assert.equal(pending.pendingMode, 'block');
    assert.equal(pending.currentMode, 'log_only');

    const cancelled = cancelModeChange(pending);
    assert.equal(cancelled.open, false);
    assert.equal(cancelled.pendingMode, null);
    assert.equal(cancelled.currentMode, 'log_only');

    const blockCopy = getModeChangeCopy('block');
    const logCopy = getModeChangeCopy('log_only');
    assert.equal(blockCopy.danger, true);
    assert.ok(blockCopy.body.includes('HTTP 400'));
    assert.equal(logCopy.danger, false);

    const redactCopy = getModeChangeCopy('redact');
    assert.equal(redactCopy.danger, false);
    assert.ok(redactCopy.body.includes('placeholders'));
    assert.ok(redactCopy.body.includes('original values back'));
  });
});

describe('privacy custom rules logic', () => {
  const rule = {
    id: 'my-rule',
    keywords: ['acme'],
    regex: 'acme-[0-9]+',
    category: 'secret' as const,
    enabled: true
  };

  it('builds the patch with rules and tolerates a config without them', () => {
    const config = { ...defaultPrivacyFirewall(), customRules: [{ ...rule, id: ' my-rule ' }] };
    const patch = buildPrivacyFirewallPatch(config).privacyFirewall;
    assert.deepEqual(patch.customRules, [rule]);
    assert.ok(patch.customRules[0].keywords !== config.customRules[0].keywords);

    const noRules = buildPrivacyFirewallPatch({
      mode: 'log_only',
      categories: defaultPrivacyFirewall().categories
    } as unknown as ReturnType<typeof defaultPrivacyFirewall>);
    assert.deepEqual(noRules.privacyFirewall.customRules, []);
  });

  it('extracts stored rules and skips malformed entries', () => {
    const config = extractPrivacyFirewallConfig({
      privacyFirewall: {
        mode: 'redact',
        categories: {},
        customRules: [rule, { id: 'x' }, 'bad', { ...rule, id: 'b', category: 'nope' }, { ...rule, id: 'off', enabled: false }]
      }
    });
    assert.deepEqual(config.customRules.map((r) => r.id), ['my-rule', 'off']);
    assert.equal(config.customRules[1].enabled, false);
    assert.deepEqual(extractPrivacyFirewallConfig({ privacyFirewall: { mode: 'off' } }).customRules, []);
  });

  it('turns the form draft into a rule', () => {
    const draft = { ...emptyRuleDraft(), id: ' abc ', keywordsText: 'one\n two ,\n\nthree', regex: 'x+' };
    const built = draftToRule(draft);
    assert.equal(built.id, 'abc');
    assert.deepEqual(built.keywords, ['one', 'two', 'three']);
    assert.equal(built.category, 'secret');
  });

  it('validates a rule like the server does', () => {
    assert.equal(validateCustomRule(rule, []), null);
    assert.ok(/Id must use/.test(validateCustomRule({ ...rule, id: 'Bad Id' }, []) ?? ''));
    assert.ok(/Id must use/.test(validateCustomRule({ ...rule, id: '-lead' }, []) ?? ''));
    assert.ok(/Id must use/.test(validateCustomRule({ ...rule, id: 'a'.repeat(41) }, []) ?? ''));
    assert.ok(/already used/.test(validateCustomRule(rule, ['my-rule']) ?? ''));
    assert.ok(/1 to 20 keywords/.test(validateCustomRule({ ...rule, keywords: [] }, []) ?? ''));
    assert.ok(/1 to 20 keywords/.test(validateCustomRule({ ...rule, keywords: Array.from({ length: 21 }, (_, i) => `kw-${i}`) }, []) ?? ''));
    assert.ok(/3 to 100/.test(validateCustomRule({ ...rule, keywords: ['ab'] }, []) ?? ''));
    assert.ok(/3 to 100/.test(validateCustomRule({ ...rule, keywords: ['a'.repeat(101)] }, []) ?? ''));
    assert.equal(validateCustomRule({ ...rule, keywords: ['日本語'] }, []), null);
    assert.ok(/Regex needs/.test(validateCustomRule({ ...rule, regex: '' }, []) ?? ''));
    assert.ok(/Regex needs/.test(validateCustomRule({ ...rule, regex: 'a'.repeat(501) }, []) ?? ''));
    assert.ok(/category/i.test(validateCustomRule({ ...rule, category: 'bogus' as unknown as typeof rule.category }, []) ?? ''));
  });

  it('validates the list: count, duplicate ids, first bad rule', () => {
    assert.equal(validateCustomRuleList([rule, { ...rule, id: 'other' }]), null);
    const dup = validateCustomRuleList([rule, rule]);
    assert.equal(dup?.ruleId, 'my-rule');
    assert.ok(/already used/.test(dup?.message ?? ''));
    const bad = validateCustomRuleList([rule, { ...rule, id: 'two', regex: '' }]);
    assert.equal(bad?.ruleId, 'two');
    const many = Array.from({ length: 51 }, (_, i) => ({ ...rule, id: `r-${i}` }));
    assert.equal(validateCustomRuleList(many)?.ruleId, null);
  });

  it('finds the rule id named in a server error', () => {
    assert.equal(
      ruleIdFromServerError("invalid privacy policy: custom rule 'my-rule': regex does not compile or is too large"),
      'my-rule'
    );
    assert.equal(ruleIdFromServerError('invalid privacy policy: at most 50 rules'), null);
    assert.equal(ruleIdFromServerError(''), null);
  });

  it('shortens a server rule error for the dialog', () => {
    assert.equal(
      ruleDialogError("invalid privacy policy: custom rule 'my-rule': regex does not compile or is too large"),
      'regex does not compile or is too large'
    );
    assert.equal(ruleDialogError('Network error'), 'Network error');
  });

  it('keys rule dialog errors by field', () => {
    assert.deepEqual(
      ruleFormErrors("invalid privacy policy: custom rule 'r': regex does not compile or is too large"),
      { regex: 'regex does not compile or is too large' }
    );
    assert.deepEqual(ruleFormErrors('Regex needs 1 to 500 characters.'), {
      regex: 'Regex needs 1 to 500 characters.'
    });
    assert.deepEqual(ruleFormErrors('Each keyword needs 3 to 100 characters.'), {
      form: 'Each keyword needs 3 to 100 characters.'
    });
    assert.deepEqual(ruleFormErrors('Network error'), { form: 'Network error' });
  });

  it('parses scan findings and builds highlight segments from UTF-16 offsets', () => {
    const body = {
      findings: [
        { category: 'secret', ruleId: 'custom-my-rule', start: 6, end: 14, action: 'redact' },
        { category: 'email', ruleId: 'email:regex', start: 0, end: 0, action: 'log_only' },
        { category: 'email', ruleId: 'bad', start: 'x', end: 3 }
      ],
      offsets: 'utf16'
    };
    const findings = parseScanFindings(body);
    assert.equal(findings.length, 1);
    assert.deepEqual(parseScanFindings(null), []);

    const text = '😀 key acme-123 end';
    const emoji = parseScanFindings({
      findings: [{ category: 'secret', ruleId: 'custom-x', start: 7, end: 15, action: 'redact' }]
    });
    const segments = buildHighlightSegments(text, emoji);
    assert.deepEqual(segments.map((s) => s.text), ['😀 key ', 'acme-123', ' end']);
    assert.equal(segments[1].finding?.ruleId, 'custom-x');
    assert.equal(segments[0].finding, null);
    assert.equal(segments.map((s) => s.text).join(''), text);
  });

  it('clamps overlapping and out-of-range findings', () => {
    const f = (start: number, end: number) => ({
      category: 'secret',
      ruleId: 'r',
      start,
      end,
      action: 'redact'
    });
    const segments = buildHighlightSegments('abcdefghij', [f(2, 6), f(4, 8), f(9, 50)]);
    assert.deepEqual(segments.map((s) => s.text), ['ab', 'cdef', 'gh', 'i', 'j']);
    assert.deepEqual(buildHighlightSegments('abc', []), [{ text: 'abc', finding: null }]);
    assert.deepEqual(buildHighlightSegments('', []), []);
  });
});
