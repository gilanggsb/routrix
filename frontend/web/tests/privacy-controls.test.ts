import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import {
  addControlEntry,
  buildPrivacyFirewallPatch,
  controlErrorFromServer,
  defaultPrivacyFirewall,
  extractPrivacyFirewallConfig,
  regexCompiles,
  removeControlEntry,
  ruleSourceLabel,
  validateControlEntry,
  type PrivacyControls
} from '../src/features/settings/logic/privacy-pure.ts';

const empty = (): PrivacyControls => ({ disabledRules: [], allowlist: { literals: [], regex: [] } });

describe('rule source label', () => {
  it('labels catalog rules and leaves other ids alone', () => {
    assert.equal(ruleSourceLabel('catalog-aws-access-token'), 'Catalog · aws-access-token');
    assert.equal(ruleSourceLabel('custom-acme'), 'custom-acme');
    assert.equal(ruleSourceLabel('email:regex'), 'email:regex');
    assert.equal(ruleSourceLabel('catalog-'), 'catalog-');
    assert.equal(ruleSourceLabel(''), '');
  });
});

describe('rule controls validation', () => {
  it('adds, rejects duplicates and removes entries', () => {
    const added = addControlEntry(empty(), 'disabled', '  generic-api-key ');
    assert.deepEqual(added.controls?.disabledRules, ['generic-api-key']);
    const dup = addControlEntry(added.controls ?? empty(), 'disabled', 'generic-api-key');
    assert.ok(/already disabled/.test(dup.error ?? ''));
    const removed = removeControlEntry(added.controls ?? empty(), 'disabled', 'generic-api-key');
    assert.deepEqual(removed.disabledRules, []);
  });

  it('rejects empty, too long and credential entries', () => {
    assert.ok(validateControlEntry('disabled', '', empty()));
    assert.ok(validateControlEntry('disabled', 'x'.repeat(81), empty()));
    assert.equal(validateControlEntry('disabled', 'x'.repeat(80), empty()), null);
    assert.ok(/Credential/.test(validateControlEntry('disabled', 'routrix-known-credential', empty()) ?? ''));
    assert.ok(validateControlEntry('literal', 'é'.repeat(251), empty()));
    assert.equal(validateControlEntry('literal', 'é'.repeat(250), empty()), null);
  });

  it('keeps allowlist values exactly as typed', () => {
    const next = addControlEntry(empty(), 'literal', ' spaced ');
    assert.deepEqual(next.controls?.allowlist.literals, [' spaced ']);
  });

  it('enforces entry counts', () => {
    const full: PrivacyControls = {
      disabledRules: Array.from({ length: 200 }, (_, i) => `r-${i}`),
      allowlist: {
        literals: Array.from({ length: 200 }, (_, i) => `l-${i}`),
        regex: Array.from({ length: 100 }, (_, i) => `x${i}`)
      }
    };
    assert.ok(/At most 200/.test(validateControlEntry('disabled', 'new', full) ?? ''));
    assert.ok(/At most 200/.test(validateControlEntry('literal', 'new', full) ?? ''));
    assert.ok(/At most 100/.test(validateControlEntry('regex', 'new', full) ?? ''));
  });

  it('checks that a regex compiles', () => {
    assert.equal(regexCompiles('AKIA[0-9A-Z]{16}'), true);
    assert.equal(regexCompiles('(?i)test-[a-z]+'), true);
    assert.equal(regexCompiles('(?P<id>[0-9]+)'), true);
    assert.equal(regexCompiles('([unclosed'), false);
    assert.ok(/does not compile/.test(validateControlEntry('regex', '([unclosed', empty()) ?? ''));
  });
});

describe('rule controls server errors and payload', () => {
  it('reads the field and reason from a server error', () => {
    assert.deepEqual(
      controlErrorFromServer("invalid privacy policy: field 'allowlist.regex': invalid regex"),
      { field: 'allowlist.regex', reason: 'invalid regex' }
    );
    assert.equal(controlErrorFromServer("field 'disabledRules': too many entries")?.field, 'disabledRules');
    assert.equal(controlErrorFromServer("invalid privacy policy: custom rule 'a': bad"), null);
    assert.equal(controlErrorFromServer(''), null);
  });

  it('reads controls from settings and sends them back, with stored rule actions', () => {
    const config = extractPrivacyFirewallConfig({
      privacyFirewall: {
        mode: 'redact',
        categories: {},
        disabledRules: ['generic-api-key', 5],
        allowlist: { literals: ['a'], regex: ['b'] },
        ruleActions: { 'aws-access-token': 'block', bad: 'nope' }
      }
    });
    assert.deepEqual(config.disabledRules, ['generic-api-key']);
    assert.deepEqual(config.allowlist, { literals: ['a'], regex: ['b'] });
    assert.deepEqual(config.ruleActions, { 'aws-access-token': 'block' });
    const patch = buildPrivacyFirewallPatch(config).privacyFirewall;
    assert.deepEqual(patch.disabledRules, ['generic-api-key']);
    assert.deepEqual(patch.allowlist, { literals: ['a'], regex: ['b'] });
    assert.deepEqual(patch.ruleActions, { 'aws-access-token': 'block' });
    assert.deepEqual(defaultPrivacyFirewall().disabledRules, []);
  });
});
