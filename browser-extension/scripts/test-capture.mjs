import { spawn, execFileSync } from "node:child_process";
import { mkdtemp, mkdir, readFile, writeFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import http from "node:http";
import { randomUUID } from "node:crypto";

const browserPath = process.argv[2] || "C:\\Program Files\\BraveSoftware\\Brave-Browser\\Application\\brave.exe";
const extension = path.resolve(process.argv[3] || "browser-extension/dist/brave");
const ask = process.argv.includes("--ask");
const root = await mkdtemp(path.join(tmpdir(), "nexload-capture-test-"));
const profile = path.join(root, "profile");
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
const ps = code => execFileSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-OutputFormat", "Text", "-EncodedCommand", Buffer.from(code,"utf16le").toString("base64")], {encoding:"utf8",windowsHide:true}).trim();
const windowCode = "$ProgressPreference = 'SilentlyContinue'\n$src = @'\nusing System;\nusing System.Runtime.InteropServices;\nusing System.Text;\nusing System.Collections.Generic;\npublic class NexLoadWindowTest {\n  public delegate bool EnumProc(IntPtr h, IntPtr l);\n  [DllImport(\"user32.dll\")] static extern bool EnumWindows(EnumProc cb, IntPtr l);\n  [DllImport(\"user32.dll\")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);\n  [DllImport(\"user32.dll\")] static extern bool IsWindowVisible(IntPtr h);\n  [DllImport(\"user32.dll\")] static extern bool IsIconic(IntPtr h);\n  [DllImport(\"user32.dll\")] static extern IntPtr GetForegroundWindow();\n  [DllImport(\"user32.dll\")] static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);\n  [DllImport(\"user32.dll\", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);\n  public static string[] Inspect(uint[] ids, bool close) {\n    var result = new List<string>();\n    EnumWindows((h,l) => {\n      uint owner; GetWindowThreadProcessId(h,out owner);\n      var title = new StringBuilder(256); GetWindowText(h,title,256);\n      if (Array.IndexOf(ids,owner)>=0 && title.ToString().Contains(\"NexLoad\")) {\n        bool visible=IsWindowVisible(h);\n        result.Add(\"Visible=\"+visible+\" Minimized=\"+IsIconic(h)+\" Foreground=\"+(GetForegroundWindow()==h));\n        if (close && visible) PostMessage(h,0x0010,IntPtr.Zero,IntPtr.Zero);\n      }\n      return true;\n    },IntPtr.Zero);\n    return result.ToArray();\n  }\n}\n'@\nAdd-Type $src\n$p = Get-Process nexload -ErrorAction SilentlyContinue\nif (!$p) { Write-Output \"No NexLoad process\"; exit }\n[NexLoadWindowTest]::Inspect([uint32[]]@($p.Id), (\"ACTION_PLACEHOLDER\" -eq \"close\"))\n";
const windows = action => {
  try { return ps(windowCode.replace("ACTION_PLACEHOLDER", action)); }
  catch (error) { return "Window inspection failed: " + error.message; }
};
const initial = windows("inspect");
if (!initial.includes("No NexLoad process")) throw Error("Close NexLoad before the isolated cold-start test. Current state: " + initial);
const body = Buffer.alloc(2 * 1024 * 1024, 32);
body.write("%PDF-1.7\n");
const token = randomUUID();
const server = http.createServer((req,res) => {
  const url = new URL(req.url, "http://127.0.0.1");
  if (url.pathname === "/") {
    res.writeHead(200, {"Content-Type":"text/html"});
    res.end('<a id="download" download href="/cold.pdf?'+token+'">Download</a>');
    return;
  }
  const invalid = url.pathname.includes("invalid");
  const data = invalid ? Buffer.concat([Buffer.from("<!doctype html>login"),body.subarray(20)]) : body;
  res.writeHead(200, {"Content-Type":"application/pdf","Content-Length":data.length,
    "Content-Disposition":'attachment; filename="nexload-test-'+token+'-'+url.pathname.slice(1)+'"'});
  let pos = 0;
  const timer = setInterval(() => {
    if (res.destroyed || pos >= data.length) { clearInterval(timer); res.end(); return; }
    res.write(data.subarray(pos,pos+32768)); pos += 32768;
  }, 50);
});
await new Promise(resolve => server.listen(0,"127.0.0.1",resolve));
await mkdir(path.join(profile,"Default"),{recursive:true});
if (ask) await writeFile(path.join(profile,"Default","Preferences"),JSON.stringify({download:{prompt_for_download:true}}));
const browser = spawn(browserPath, [
  "--user-data-dir="+profile, "--remote-debugging-port=0", "--no-first-run",
  "--disable-extensions-except="+extension, "--load-extension="+extension, "about:blank"
], {stdio:"ignore"});
async function poll(fn, count=100) {
  for(let i=0;i<count;i++) { try { const value=await fn(); if(value) return value; } catch {} await sleep(200); }
  throw Error("Timed out");
}
async function connect(target) {
  const ws=new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolve,reject)=>{ws.onopen=resolve;ws.onerror=reject;});
  let serial=0;
  const pending=new Map();
  ws.onmessage=e=>{const m=JSON.parse(e.data);if(pending.has(m.id)){const {resolve,reject}=pending.get(m.id);pending.delete(m.id);m.error?reject(Error(JSON.stringify(m.error))):resolve(m.result);}};
  const call=(method,params)=>new Promise((resolve,reject)=>{const id=++serial;pending.set(id,{resolve,reject});ws.send(JSON.stringify({id,method,params}));});
  return {ws, eval:async expression => {
    const result=await call("Runtime.evaluate",{expression,awaitPromise:true,returnByValue:true,userGesture:true});
    if(result.exceptionDetails) throw Error(JSON.stringify(result.exceptionDetails));
    return result.result.value;
  },call};
}
let worker,page;
try {
  const port=await poll(async()=> (await readFile(path.join(profile,"DevToolsActivePort"),"utf8")).split("\n")[0]);
  const targets=async()=>await (await fetch("http://127.0.0.1:"+port+"/json/list")).json();
  if (ask) {
    const settingsTab=await (await fetch("http://127.0.0.1:"+port+"/json/new?"+encodeURIComponent("chrome://settings/downloads"),{method:"PUT"})).json();
    const settings=await connect(settingsTab);
    try {
      const pref=await poll(()=>settings.eval('new Promise(resolve => { if (!globalThis.chrome?.settingsPrivate) return resolve(null); chrome.settingsPrivate.getPref("download.prompt_for_download", resolve); })'));
      console.log("Ask-where-to-save preference:",JSON.stringify(pref));
      if (!pref.value) throw Error("The browser did not enable ask-where-to-save.");
    } finally {
      settings.ws.close();
      await fetch("http://127.0.0.1:"+port+"/json/close/"+settingsTab.id);
    }
  }
  const w=await poll(async()=> (await targets()).find(t=>t.type==="service_worker" && t.url.includes("jmkikibijlpcmekananblcbclolgnmli")));
  const extensionTab=await (await fetch("http://127.0.0.1:"+port+"/json/new?"+encodeURIComponent("chrome-extension://jmkikibijlpcmekananblcbclolgnmli/popup.html"),{method:"PUT"})).json();
  worker=await connect(extensionTab);
  await poll(()=>worker.eval("!!globalThis.chrome?.storage"));
  await worker.eval('chrome.storage.local.set({captureSettings:{enabled:true,minMB:1,types:["pdf"]}})');
  const base="http://127.0.0.1:"+server.address().port;
  const tab=await (await fetch("http://127.0.0.1:"+port+"/json/new?"+encodeURIComponent(base),{method:"PUT"})).json();
  page=await connect(tab);
  await poll(()=>page.eval('!!document.querySelector("#download")'));
  for(const name of (ask?["ask.pdf"]:["cold.pdf","tray.pdf","invalid.pdf"])) {
    if(name==="tray.pdf") { console.log("Hide to tray:",windows("close")); await sleep(1000); console.log("Hidden:",windows("inspect")); }
    // A real click in a fresh document avoids Chromium's multiple automatic
    // download protection blocking subsequent synthetic anchor clicks.
    await page.call("Page.navigate", {url:base+"/?test="+name});
    await poll(()=>page.eval('location.search === '+JSON.stringify("?test="+name)+' && document.readyState === "complete" && !!document.querySelector("#download")'));
    await page.call("Page.bringToFront");
    await sleep(500);
    await worker.eval('chrome.storage.local.remove("lastCapture")');
    await page.eval('document.querySelector("#download").href='+JSON.stringify(base+"/"+name+"?"+token)+'; document.querySelector("#download").click(); true');
    const result=await poll(async()=>{
      const v=await worker.eval('Promise.all([chrome.storage.local.get("lastCapture"),chrome.downloads.search({})]).then(([s,ds])=>({reason:s.lastCapture,items:ds.filter(d=>d.url.includes('+JSON.stringify(token)+')).map(d=>({url:d.url,state:d.state,paused:d.paused}))}))');
      const item=v.items.find(d=>d.url.includes("/"+name));
      if(item && ((name === "invalid.pdf" && !item.paused && ["in_progress", "complete"].includes(item.state) && v.reason?.includes("unverified")) || (name !== "invalid.pdf" && item.state === "interrupted" && v.reason === "Captured and verified."))) return v;
      return null;
    },ask?25:150).catch(()=>null);
    const diagnostic = result || await worker.eval('Promise.all([chrome.storage.local.get(null),chrome.downloads.search({})]).then(([s,ds])=>({storage:s,items:ds.filter(d=>d.url.includes('+JSON.stringify(token)+')).map(d=>({id:d.id,url:d.url,state:d.state,paused:d.paused,totalBytes:d.totalBytes,filename:d.filename,error:d.error}))}))');
    console.log(name,JSON.stringify(diagnostic));
    console.log("Window:",windows("inspect"));
  }
} finally {
  page?.ws.close(); worker?.ws.close();
  browser.kill(); server.close();
  await sleep(1200);
  await rm(root,{recursive:true,force:true,maxRetries:5}).catch(()=>{});
}
