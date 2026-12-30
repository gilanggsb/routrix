import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  SCAN_BUSY_MESSAGE,
  SCAN_FAILED_MESSAGE,
  scanErrorMessage,
} from "../src/features/settings/logic/privacy-pure.ts";

describe("test text scan errors", () => {
  it("maps a busy reply to a retry message", () => {
    assert.equal(
      scanErrorMessage(429, "busy"),
      SCAN_BUSY_MESSAGE,
    );
  });

  it("maps a failed scan to a message that says nothing was checked", () => {
    assert.equal(scanErrorMessage(502, "x"), SCAN_FAILED_MESSAGE);
    assert.ok(SCAN_FAILED_MESSAGE.includes("Nothing was checked"));
  });

  it("keeps other server errors as they are", () => {
    assert.equal(scanErrorMessage(400, "Request rejected"), "Request rejected");
    assert.equal(
      scanErrorMessage(413, "request too large"),
      "request too large",
    );
  });

});
