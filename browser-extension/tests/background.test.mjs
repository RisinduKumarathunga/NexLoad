import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { webcrypto } from "node:crypto";
import vm from "node:vm";
const source = await readFile(new URL("../src/background.js", import.meta.url), "utf8");

function setup(reply, error) {
  let click, installed;
  const downloads = [], notices = [], messages = [], menus = [];
  const chrome = {
    runtime: {
      getManifest: () => ({}),
      onInstalled: { addListener: (fn) => { installed = fn; } },
      lastError: error ? { message: error } : undefined,
      sendNativeMessage: (host, message, cb) => { messages.push({ host, message }); cb(reply); }
    },
    contextMenus: {
      removeAll: (cb) => cb(),
      create: (menu) => menus.push(menu),
      onClicked: { addListener: (fn) => { click = fn; } }
    },
    downloads: { download: (options, cb) => { downloads.push(options); cb(); } },
    notifications: { create: (notice) => notices.push(notice) }
  };
  vm.runInNewContext(source, { chrome, URL, Promise, crypto: webcrypto });
  return { click, installed, downloads, notices, messages, menus };
}

test("sends one request and waits for acceptance", async () => {
  const state = setup({ version: 1, status: "accepted" });
  state.installed();
  assert.equal(state.menus[0].title, "Download with NexLoad");
  await state.click({ menuItemId: "nexload-download", srcUrl: "https://example.com/video" });
  assert.equal(state.messages[0].message.url, "https://example.com/video");
  assert.match(state.messages[0].message.request_id, /^[0-9a-f-]{36}$/);
  assert.equal(state.downloads.length, 0);
});

test("reports failure and falls back to the browser", async () => {
  const state = setup({ version: 1, status: "unavailable" });
  await state.click({ menuItemId: "nexload-download", linkUrl: "https://example.com/file" });
  assert.equal(state.downloads.length, 1);
  assert.equal(state.notices.length, 1);
});

test("rejects unsupported URLs and embedded credentials", async () => {
  const state = setup({ version: 1, status: "accepted" });
  for (const url of ["file:///tmp/file", "blob:https://example.com/id", "https://user:pass@example.com/"]) {
    await state.click({ menuItemId: "nexload-download", linkUrl: url });
  }
  assert.equal(state.messages.length, 0);
});
