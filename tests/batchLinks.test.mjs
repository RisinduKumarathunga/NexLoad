import test from "node:test";
import assert from "node:assert/strict";
import { expandBatch } from "../src/lib/batchLinks.ts";
test("expands padded and descending ranges", () => {
  assert.deepEqual(expandBatch("https://example.com/f[008-006].zip").links, [
    "https://example.com/f008.zip", "https://example.com/f007.zip", "https://example.com/f006.zip"
  ]);
});
test("rejects oversized, invalid and multiple ranges", () => {
  for (const input of ["https://example.com/[1-501]", "file:///x", "https://example.com/[1-2]/[1-2]", "https://example.com/[9999999999-1]"]) {
    const result = expandBatch(input);
    assert.ok(result.error);
    assert.deepEqual(result.links, []);
  }
});
test("deduplicates and accepts ordinary links", () => {
  assert.deepEqual(expandBatch("https://example.com/a\nhttps://example.com/a").links, ["https://example.com/a"]);
});
