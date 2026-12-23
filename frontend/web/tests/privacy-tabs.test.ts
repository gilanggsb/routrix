import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import {
  PRIVACY_TABS,
  nextPrivacyTab,
  parsePrivacyTabHash,
  privacyTabHash
} from '../src/features/privacy/logic/tabs.ts';

describe('privacy tabs', () => {
  it('has the four tabs in order', () => {
    assert.deepEqual(
      PRIVACY_TABS.map((t) => t.label),
      ['Policy', 'Custom rules', 'Test text', 'Findings']
    );
  });

  it('parses the hash and falls back to Policy', () => {
    assert.equal(parsePrivacyTabHash('#rules'), 'rules');
    assert.equal(parsePrivacyTabHash('findings'), 'findings');
    assert.equal(parsePrivacyTabHash(''), 'policy');
    assert.equal(parsePrivacyTabHash('#nope'), 'policy');
    assert.equal(privacyTabHash('test'), '#test');
  });

  it('moves with arrow, Home, and End keys and wraps around', () => {
    assert.equal(nextPrivacyTab('policy', 'ArrowRight'), 'rules');
    assert.equal(nextPrivacyTab('findings', 'ArrowRight'), 'policy');
    assert.equal(nextPrivacyTab('policy', 'ArrowLeft'), 'findings');
    assert.equal(nextPrivacyTab('rules', 'Home'), 'policy');
    assert.equal(nextPrivacyTab('rules', 'End'), 'findings');
    assert.equal(nextPrivacyTab('rules', 'a'), null);
  });
});
