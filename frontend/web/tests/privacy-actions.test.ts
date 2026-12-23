import assert from 'node:assert/strict';
import { it as test } from 'node:test';
import {
  addRuleActionRow,
  buildPrivacyFirewallPatch,
  buildDraftPayload,
  countUnsavedChanges,
  draftsFromSaved,
  modeBannerText,
  MODE_PRESETS,
  defaultPrivacyFirewall,
  extractPrivacyFirewallConfig,
  formatPrivacySaveError,
  removeRuleActionRow,
  rowsToRuleActions,
  ruleActionRows,
  unsavedChangesText,
  updateRuleActionRow,
  validateRuleActionRows
} from '../src/features/settings/logic/privacy-pure.ts';

test('onGuardFailure round trips through extract and patch', () => {
  const config = extractPrivacyFirewallConfig({
    privacyFirewall: {
      mode: 'redact',
      onGuardFailure: 'fail_open',
      ruleActions: { 'catalog-github-pat': 'block' }
    }
  });
  assert.equal(config.onGuardFailure, 'fail_open');
  const patch = buildPrivacyFirewallPatch(config).privacyFirewall;
  assert.equal(patch.onGuardFailure, 'fail_open');
  assert.deepEqual(patch.ruleActions, { 'catalog-github-pat': 'block' });
});

test('onGuardFailure defaults to fail_closed for missing or unknown values', () => {
  assert.equal(defaultPrivacyFirewall().onGuardFailure, 'fail_closed');
  const missing = extractPrivacyFirewallConfig({ privacyFirewall: { mode: 'redact' } });
  assert.equal(missing.onGuardFailure, 'fail_closed');
  const bad = extractPrivacyFirewallConfig({ privacyFirewall: { mode: 'redact', onGuardFailure: 'x' } });
  assert.equal(bad.onGuardFailure, 'fail_closed');
});

test('rule action rows convert to a map and back', () => {
  const rows = ruleActionRows({ a: 'block', b: 'log_only' });
  assert.deepEqual(rows, [
    { id: 'a', action: 'block' },
    { id: 'b', action: 'log_only' }
  ]);
  assert.deepEqual(rowsToRuleActions([...rows, { id: '  ', action: 'redact' }, { id: ' c ', action: 'redact' }]), {
    a: 'block',
    b: 'log_only',
    c: 'redact'
  });
});

test('add, update and remove keep rows immutable', () => {
  const start = [{ id: 'a', action: 'block' as const }];
  const added = addRuleActionRow(start);
  assert.equal(added.length, 2);
  assert.equal(start.length, 1);
  const updated = updateRuleActionRow(added, 1, { id: 'b', action: 'log_only' });
  assert.deepEqual(updated[1], { id: 'b', action: 'log_only' });
  assert.deepEqual(removeRuleActionRow(updated, 0), [{ id: 'b', action: 'log_only' }]);
});

test('validateRuleActionRows rejects blank, duplicate and long ids', () => {
  assert.equal(validateRuleActionRows([{ id: 'a', action: 'block' }]), null);
  assert.deepEqual(validateRuleActionRows([{ id: 'a', action: 'block' }, { id: ' ', action: 'block' }]), {
    index: 1,
    message: 'Enter a rule id.'
  });
  assert.equal(
    validateRuleActionRows([{ id: 'a', action: 'block' }, { id: 'a', action: 'redact' }])?.message,
    'This rule id is already listed.'
  );
  assert.equal(
    validateRuleActionRows([{ id: 'x'.repeat(81), action: 'block' }])?.message,
    'Use at most 80 bytes.'
  );
});

test('countUnsavedChanges counts each edit once', () => {
  const saved = defaultPrivacyFirewall();
  assert.equal(countUnsavedChanges(saved, defaultPrivacyFirewall()), 0);
  const draft = defaultPrivacyFirewall();
  draft.categories.email = 'redact';
  draft.categories.phone = 'block';
  draft.disabledRules = ['x'];
  draft.allowlist.literals = ['lit'];
  draft.ruleActions = { r: 'block' };
  draft.onGuardFailure = 'fail_open';
  assert.equal(countUnsavedChanges(saved, draft), 6);
});

test('unsavedChangesText pluralizes', () => {
  assert.equal(unsavedChangesText(0), 'No unsaved changes.');
  assert.equal(unsavedChangesText(1), '1 unsaved change.');
  assert.equal(unsavedChangesText(3), '3 unsaved changes.');
});

test('formatPrivacySaveError shows field and reason clearly', () => {
  const field = formatPrivacySaveError(
    "Request rejected (400): invalid privacy policy: field 'ruleActions': unknown action"
  );
  assert.equal(field.title, 'Could not save privacy settings');
  assert.equal(field.detail, 'Field "ruleActions": unknown action');
  const rule = formatPrivacySaveError(
    "Request rejected (400): invalid privacy policy: custom rule 'acme': regex does not compile"
  );
  assert.equal(rule.detail, 'Custom rule "acme": regex does not compile');
  assert.equal(formatPrivacySaveError('Server is unavailable.').detail, 'Server is unavailable.');
});

test('draftsFromSaved copies the saved policy', () => {
  const saved = extractPrivacyFirewallConfig({
    privacyFirewall: { mode: 'redact', onGuardFailure: 'fail_open', ruleActions: { a: 'block' }, disabledRules: ['x'] }
  });
  const drafts = draftsFromSaved(saved);
  assert.deepEqual(drafts.actionRows, [{ id: 'a', action: 'block' }]);
  assert.equal(drafts.guard, 'fail_open');
  drafts.controls.disabledRules.push('y');
  assert.deepEqual(saved.disabledRules, ['x']);
});

test('buildDraftPayload keeps rule actions and guard failure for any mode', () => {
  const saved = extractPrivacyFirewallConfig({
    privacyFirewall: { mode: 'log_only', onGuardFailure: 'fail_open', ruleActions: { a: 'block' } }
  });
  const { categories, ...rest } = draftsFromSaved(saved);
  const payload = buildDraftPayload('redact', categories, rest);
  assert.equal(payload.mode, 'redact');
  assert.equal(payload.onGuardFailure, 'fail_open');
  assert.deepEqual(payload.ruleActions, { a: 'block' });
});

test('modeBannerText is null for off and names placeholders otherwise', () => {
  assert.equal(modeBannerText('off'), null);
  assert.ok(modeBannerText('redact')?.includes('<RTX_EMAIL_1>'));
  assert.equal(MODE_PRESETS.length, 4);
});
