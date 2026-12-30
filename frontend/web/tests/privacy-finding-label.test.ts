import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import {
  describeFindingKey,
  describeFindings,
  extractPrivacyBadgeInfo,
  formatPrivacyBadgeTitle,
  inlineFindings
} from '../src/features/settings/logic/privacy-pure.ts';

describe('describeFindingKey', () => {
  it('labels catalog, heuristic, custom and PII keys', () => {
    assert.deepEqual(describeFindingKey('secret:catalog-github-pat', 2), {
      key: 'secret:catalog-github-pat', source: 'catalog', label: 'Catalog · github-pat', count: 2
    });
    assert.equal(describeFindingKey('secret:heuristic-sk-').source, 'heuristic');
    assert.equal(describeFindingKey('secret:custom-acme').label, 'Custom · acme');
    assert.equal(describeFindingKey('email:regex').label, 'Email');
    assert.equal(describeFindingKey('email:regex').source, 'pii');
    assert.equal(describeFindingKey('person:ner-person').label, 'Person name');
    assert.equal(describeFindingKey('address:ner-address').label, 'Address');
    assert.equal(describeFindingKey('address:ner-address').source, 'pii');
  });

  it('falls back to the raw key for unknown or odd input', () => {
    for (const key of ['credential:routrix-known-credential', 'weird', 'secret:catalog-', ':x']) {
      const item = describeFindingKey(key);
      assert.equal(item.label, key);
      assert.equal(item.source, 'other');
    }
  });
});

describe('finding lists', () => {
  it('sorts by count and caps the inline list', () => {
    const findings = { 'email:regex': 1, 'secret:catalog-a': 5, 'secret:custom-b': 3, 'phone:regex': 2 };
    assert.equal(describeFindings(findings)[0].key, 'secret:catalog-a');
    const inline = inlineFindings(findings);
    assert.equal(inline.shown.length, 3);
    assert.equal(inline.more, 1);
  });

  it('uses readable labels in the badge tooltip', () => {
    const info = extractPrivacyBadgeInfo({ privacy: { findings: { 'secret:catalog-github-pat': 1 } } });
    assert.ok(info && formatPrivacyBadgeTitle(info).includes('Catalog · github-pat (1)'));
  });
});
