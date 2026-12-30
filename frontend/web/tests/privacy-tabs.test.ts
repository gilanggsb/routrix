import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import {
  PRIVACY_TABS,
  isPrivacyTryHash,
  nextPrivacyTab,
  parsePrivacyTabHash,
  privacyTabHash
} from '../src/features/privacy/logic/tabs.ts';

describe('privacy tabs', () => {
  it('has the three tabs in order', () => {
    assert.deepEqual(
      PRIVACY_TABS.map((t) => t.label),
      ['Policy', 'Rules', 'Findings']
    );
  });

  it('parses the hash and falls back to Policy', () => {
    assert.equal(parsePrivacyTabHash('#rules'), 'rules');
    assert.equal(parsePrivacyTabHash('findings'), 'findings');
    assert.equal(parsePrivacyTabHash(''), 'policy');
    assert.equal(parsePrivacyTabHash('#nope'), 'policy');
    assert.equal(privacyTabHash('rules'), '#rules');
  });

  it('opens Policy with the Try it drawer for the old #test hash', () => {
    assert.equal(parsePrivacyTabHash('#test'), 'policy');
    assert.equal(isPrivacyTryHash('#test'), true);
    assert.equal(isPrivacyTryHash('test'), true);
    assert.equal(isPrivacyTryHash('#policy'), false);
    assert.equal(isPrivacyTryHash(''), false);
    assert.equal(isPrivacyTryHash('#rules'), false);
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
