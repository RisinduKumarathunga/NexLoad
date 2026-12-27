import { spawn } from "node:child_process";
import { mkdtemp, mkdir, readFile, writeFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import http from "node:http";

const root = await mkdtemp(path.join(tmpdir(), "nexload-filename-"));
const profile = path.join(root, "profile");
const extension = path.resolve("browser-extension/dist/brave");
const sleep = ms => new Promise(r => setTimeout(r, ms));
async function poll(fn, attempts = 100) {
  for (let i = 0; i < attempts; i++) {
    try { const value = await fn(); if (value) return value; } catch {}
    await sleep(200);
  }
  throw Error("Timed out waiting for Brave");
}
const body = Buffer.alloc(2 * 1024 * 1024, 32);
body.write("%PDF-1.7\n");
const server = http.createServer((req, res) => {
  if (req.url === "/") {
    res.writeHead(200, {"Content-Type":"text/html"});
    res.end('<audio id="direct" controls src="/sound.wav"></audio><audio id="blob" controls></audio><script>document.querySelector("#blob").src=URL.createObjectURL(new Blob(["test"]));</script>');
    return;
  }
  res.writeHead(200, {"Content-Type":"audio/wav", "Content-Length":body.length,
    "Content-Disposition":'attachment; filename="test.pdf"'});
  let offset = 0;
  const timer = setInterval(() => {
    if (res.destroyed || offset >= body.length) { clearInterval(timer); res.end(); return; }
    res.write(body.subarray(offset, offset + 32768)); offset += 32768;
  }, 50);
});
await new Promise(r => server.listen(0, "127.0.0.1", r));
await mkdir(path.join(profile, "Default"), {recursive:true});
await writeFile(path.join(profile, "Default", "Preferences"), JSON.stringify({download:{prompt_for_download:true}}));
const browser = spawn(process.argv[2] || "C:\\Program Files\\BraveSoftware\\Brave-Browser\\Application\\brave.exe", [
  "--user-data-dir=" + profile, "--remote-debugging-port=0", "--no-first-run",
  "--disable-extensions-except=" + extension, "--load-extension=" + extension, "about:blank"
], {stdio:"ignore"});
const sockets = [];
async function connect(target) {
  const ws = new WebSocket(target.webSocketDebuggerUrl); sockets.push(ws);
  await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
  let serial = 0;
  const pending = new Map();
  ws.onmessage = e => {
    const m = JSON.parse(e.data);
    if (!pending.has(m.id)) return;
    const {resolve, reject} = pending.get(m.id); pending.delete(m.id);
    m.error ? reject(Error(JSON.stringify(m.error))) : resolve(m.result);
  };
  const call = (method, params = {}) => new Promise((resolve, reject) => {
    const id = ++serial; pending.set(id, {resolve, reject}); ws.send(JSON.stringify({id, method, params}));
  });
  const evaluate = async expression => {
    const result = await call("Runtime.evaluate", {expression, awaitPromise:true, returnByValue:true, userGesture:true});
    if (result.exceptionDetails) throw Error(JSON.stringify(result.exceptionDetails));
    return result.result.value;
  };
  return {call, evaluate};
}
try {
  const port = await poll(async () => (await readFile(path.join(profile, "DevToolsActivePort"), "utf8")).split("\n")[0]);
  const endpoint = "http://127.0.0.1:" + port;
  const targets = async () => (await fetch(endpoint + "/json/list")).json();
  const open = async url => (await fetch(endpoint + "/json/new?" + encodeURIComponent(url), {method:"PUT"})).json();
  await poll(async () => (await targets()).find(t => t.type === "service_worker" && t.url.includes("jmkikibijlpcmekananblcbclolgnmli")));
  const settings = await connect(await open("chrome://settings/downloads"));
  const pref = await poll(() => settings.evaluate('new Promise(r => globalThis.chrome?.settingsPrivate ? chrome.settingsPrivate.getPref("download.prompt_for_download", r) : r(null))'));
  if (!pref.value) throw Error("Ask-where-to-save is disabled");
  const popup = await connect(await open("chrome-extension://jmkikibijlpcmekananblcbclolgnmli/popup.html"));
  await poll(() => popup.evaluate("!!globalThis.chrome?.storage"));
  if (process.argv.includes('--configured')) await popup.evaluate('chrome.storage.local.set({captureSettings:{enabled:true,minMB:1,types:["pdf"]}})');
  const page = await connect(await open("http://127.0.0.1:" + server.address().port + "/"));
  await poll(() => page.evaluate('!!document.querySelector("#direct")'));
  const count = await poll(() => page.evaluate('document.querySelectorAll("[data-nexload-button]").length'));
  const details = await page.evaluate('({count:document.querySelectorAll("[data-nexload-button]").length, direct:document.querySelector("#direct").currentSrc, blob:document.querySelector("#blob").src.startsWith("blob:")})');
  console.log("Direct media button:", count, "Blob source present:", details.blob);
  if (count !== 1 || !details.blob) throw Error("Unexpected media controls");

} finally {
  for (const ws of sockets) ws.close();
  browser.kill(); server.close();
  await sleep(1200);
  await rm(root, {recursive:true, force:true, maxRetries:5}).catch(() => {});
}

