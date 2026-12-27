import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { webcrypto } from "node:crypto";
import vm from "node:vm";
const source = await readFile(new URL("../src/background.js", import.meta.url), "utf8");

function setup(reply = { version: 1, status: "accepted" }, ready = true) {
  let click, installed;
  const downloads = [], notices = [], messages = [], menus = [];
  const chrome = {
    runtime: {
      onInstalled: { addListener: fn => { installed = fn; } },
      sendNativeMessage: (host, message, cb) => {
        messages.push({ host, message });
        cb(message.kind === "ping" ? { version: 1, status: ready ? "ready" : "unavailable" } : reply);
      }
    },
    contextMenus: {
      removeAll: async () => {},
      create: menu => menus.push(menu),
      onClicked: { addListener: fn => { click = fn; } }
    },
    downloads: { download: async options => { downloads.push(options); } },
    notifications: { create: notice => notices.push(notice) }
  };
  vm.runInNewContext(source, { chrome, URL, Promise, crypto: webcrypto });
  return { click, installed, downloads, notices, messages, menus };
}

test("sends one download after the availability probe", async () => {
  const state = setup();
  await state.installed();
  assert.equal(state.menus[0].title, "Download with NexLoad");
  await state.click({ menuItemId: "nexload-download", srcUrl: "https://example.com/video" });
  assert.equal(state.messages[1].message.url, "https://example.com/video");
  assert.match(state.messages[1].message.request_id, /^[0-9a-f-]{36}$/);
  assert.equal(state.downloads.length, 0);
});

test("falls back if the host is unavailable or rejects the request", async () => {
  for (const state of [setup(undefined, false), setup({ version: 1, status: "rejected" })]) {
    await state.click({ menuItemId: "nexload-download", linkUrl: "https://example.com/file" });
    assert.equal(state.downloads.length, 1);
    assert.equal(state.downloads[0].saveAs, false);
    assert.equal(state.notices.length, 1);
  }
});

test("retries an uncertain handoff with the same ID without starting a duplicate", async () => {
  const state = setup({ status: "unknown" });
  await state.click({ menuItemId: "nexload-download", linkUrl: "https://example.com/file" });
  assert.equal(state.messages[1].message.request_id, state.messages[2].message.request_id);
  assert.equal(state.downloads.length, 0);
});

test("rejects unsupported URLs and embedded credentials", async () => {
  const state = setup();
  for (const url of ["file:///tmp/file", "blob:https://example.com/id", "https://user:pass@example.com/"])
    await state.click({ menuItemId: "nexload-download", linkUrl: url });
  assert.equal(state.messages.length, 0);
});
