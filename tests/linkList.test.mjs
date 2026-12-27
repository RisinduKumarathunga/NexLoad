import test from "node:test";
import assert from "node:assert/strict";
import { httpLink, parseLinks, MAX_LINKS } from "../src/lib/linkList.ts";
test("accepts only safe HTTP links and deduplicates lists", () => {
  assert.equal(httpLink("file:///a"), null);
  assert.equal(httpLink("https://user:pass@example.com/a"), null);
  assert.deepEqual(parseLinks("# comment\nhttps://example.com/a\nhttps://example.com/a\ninvalid").links, ["https://example.com/a"]);
});
test("rejects oversized lists without partial results", () => {
  const result = parseLinks(Array.from({length: MAX_LINKS + 1}, (_, i) => "https://example.com/" + i).join("\n"));
  assert.ok(result.error);
  assert.deepEqual(result.links, []);
});
