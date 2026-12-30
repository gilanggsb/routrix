import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  categoriesForMode,
  defaultPrivacyFirewall,
  effectivePrivacyPreset,
  privacyPresetLabel,
  recommendedPrivacyPreset,
} from "../src/features/settings/logic/privacy-pure.ts";

describe("effective privacy preset", () => {
  it("shows Recommended even though it is saved as log_only", () => {
    const rec = recommendedPrivacyPreset("log_only");
    assert.equal(rec.mode, "log_only");
    assert.equal(
      effectivePrivacyPreset(rec.mode, rec.categories),
      "recommended",
    );
    assert.equal(
      effectivePrivacyPreset("redact", rec.categories),
      "recommended",
    );
    assert.equal(rec.categories.person, "log_only");
    assert.equal(rec.categories.address, "log_only");
    const changed = { ...rec.categories, person: "redact" as const };
    assert.equal(effectivePrivacyPreset(rec.mode, changed), "custom");
  });

  it("follows the categories, not the saved mode", () => {
    const base = defaultPrivacyFirewall();
    assert.equal(
      effectivePrivacyPreset("log_only", base.categories),
      "log_only",
    );
    assert.equal(effectivePrivacyPreset("redact", base.categories), "log_only");
    const allRedact = categoriesForMode("redact", base.categories);
    assert.equal(effectivePrivacyPreset("log_only", allRedact), "redact");
    assert.equal(
      effectivePrivacyPreset(
        "block",
        categoriesForMode("block", base.categories),
      ),
      "block",
    );
  });

  it("is Custom when categories are mixed, and Off when off", () => {
    const rec = recommendedPrivacyPreset("redact");
    rec.categories.nik = "block";
    assert.equal(effectivePrivacyPreset("redact", rec.categories), "custom");
    assert.equal(effectivePrivacyPreset("off", rec.categories), "off");
  });

  it("labels each state", () => {
    assert.equal(privacyPresetLabel("recommended"), "Recommended");
    assert.equal(privacyPresetLabel("custom"), "Custom");
    assert.equal(privacyPresetLabel("log_only"), "Log only");
    assert.equal(privacyPresetLabel("off"), "Off");
  });
});

describe("categories for a mode card", () => {
  it("sets every category to the mode action and leaves the input alone", () => {
    const rec = recommendedPrivacyPreset("log_only");
    const next = categoriesForMode("log_only", rec.categories);
    assert.ok(Object.values(next).every((a) => a === "log_only"));
    assert.equal(rec.categories.email, "redact");
  });

  it("keeps the categories when turning off", () => {
    const rec = recommendedPrivacyPreset("log_only");
    assert.deepEqual(categoriesForMode("off", rec.categories), rec.categories);
  });
});
