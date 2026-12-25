import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import {
  applyRuleShortcut,
  canShortcutRule,
  ruleShortcutCopy,
  ruleShortcutState
} from '../src/features/privacy/logic/rule-shortcut.ts';
import { ruleRows } from '../src/features/privacy/logic/findings.ts';
import { defaultPrivacyFirewall } from '../src/features/settings/logic/privacy-pure.ts';

describe('findings rule shortcut', () => {
  it('hides the shortcut for credential rules', () => {
    assert.equal(canShortcutRule('routrix-known-credential', 'credential'), false);
    assert.equal(canShortcutRule('catalog-openai-key', 'credential'), false);
    assert.equal(canShortcutRule('routrix-known-credential', undefined), false);
    assert.equal(canShortcutRule('email', 'email'), true);
    assert.equal(canShortcutRule('catalog-generic-api-key', 'secret'), true);
  });

  it('keeps the category on rule rows', () => {
    const rows = ruleRows([{ ruleId: 'ip', category: 'ip', total: 3, logOnly: 3 }]);
    assert.equal(rows[0].category, 'ip');
  });

  it('adds a log only entry without touching the rest', () => {
    const config = defaultPrivacyFirewall();
    const result = applyRuleShortcut(config, 'ip', 'log_only');
    assert.equal(result.error, null);
    assert.deepEqual(result.config?.ruleActions, { ip: 'log_only' });
    assert.deepEqual(result.config?.disabledRules, []);
    assert.deepEqual(config.ruleActions, {});
  });

  it('adds a disabled entry', () => {
    const result = applyRuleShortcut(defaultPrivacyFirewall(), 'catalog-generic-api-key', 'disable');
    assert.deepEqual(result.config?.disabledRules, ['catalog-generic-api-key']);
  });

  it('rejects repeats and the reserved rule', () => {
    const config = { ...defaultPrivacyFirewall(), disabledRules: ['ip'], ruleActions: { email: 'log_only' as const } };
    assert.ok(/already disabled/.test(applyRuleShortcut(config, 'ip', 'disable').error ?? ''));
    assert.ok(/already set to log only/.test(applyRuleShortcut(config, 'email', 'log_only').error ?? ''));
    assert.ok(/Credential/.test(applyRuleShortcut(config, 'routrix-known-credential', 'disable').error ?? ''));
  });

  it('reports what the saved policy already does', () => {
    const config = { ...defaultPrivacyFirewall(), disabledRules: ['ip'], ruleActions: { email: 'log_only' as const } };
    assert.deepEqual(ruleShortcutState(config, 'ip'), { logOnly: false, disabled: true });
    assert.deepEqual(ruleShortcutState(config, 'email'), { logOnly: true, disabled: false });
  });

  it('writes confirm copy and warns about unsaved edits', () => {
    const plain = ruleShortcutCopy('ip', 'disable');
    assert.equal(plain.confirmLabel, 'Disable rule');
    assert.ok(!/unsaved/.test(plain.body));
    const warned = ruleShortcutCopy('ip', 'log_only', 2);
    assert.equal(warned.confirmLabel, 'Set to log only');
    assert.ok(/2 unsaved changes/.test(warned.body));
  });
});
