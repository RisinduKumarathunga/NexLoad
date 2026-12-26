import { spawn } from "node:child_process";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import http from "node:http";
import { randomUUID } from "node:crypto";
const profile = await mkdtemp(path.join(tmpdir(), "nexload-brave-"));
const extension = path.resolve("browser-extension/dist/brave");
const server = http.createServer((req,res) => {
  res.writeHead(200, {"Content-Type":"application/octet-stream","Content-Length":"12"});
  res.end(req.method === "HEAD" ? undefined : "hello world!");
});
await new Promise(r => server.listen(0,"127.0.0.1",r));
const browser = spawn("C:\\Program Files\\BraveSoftware\\Brave-Browser\\Application\\brave.exe", [
  "--user-data-dir="+profile, "--remote-debugging-port=0", "--no-first-run",
  "--disable-extensions-except="+extension, "--load-extension="+extension, "about:blank"
], {stdio:"ignore"});
const pause = ms => new Promise(r=>setTimeout(r,ms));
try {
  let port;
  for (let i=0;i<100;i++) {
    try { port=(await readFile(path.join(profile,"DevToolsActivePort"),"utf8")).split("\n")[0]; break; } catch {}
    await pause(200);
  }
  if (!port) throw Error("Brave debugging endpoint unavailable");
  let target;
  for (let i=0;i<100;i++) {
    const list=await (await fetch("http://127.0.0.1:"+port+"/json/list")).json();
    target=list.find(t=>t.type==="service_worker" && t.url.startsWith("chrome-extension://jmkikibijlpcmekananblcbclolgnmli/"));
    if (target) break;
    await pause(200);
  }
  if (!target) throw Error("Extension service worker unavailable");
  const ws=new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((r,j)=>{ws.onopen=r;ws.onerror=j});
  const send=(id)=>new Promise((r,j)=>{
    const listener=e=>{const m=JSON.parse(e.data);if(m.id===id){ws.removeEventListener("message",listener);m.error?j(Error(JSON.stringify(m.error))):r(m.result)}};
    ws.addEventListener("message",listener);
    ws.send(JSON.stringify({id,method:"Runtime.evaluate",params:{expression:
      "new Promise(r => chrome.runtime.sendNativeMessage('com.nexload.host', "+JSON.stringify({
        version:1,kind:"download",request_id:randomUUID(),url:"http://127.0.0.1:"+server.address().port+"/nexload-brave-probe-"+randomUUID()+".bin"
      })+", x => r(chrome.runtime.lastError ? {error:chrome.runtime.lastError.message} : x)))",
      awaitPromise:true,returnByValue:true
    }}));
  });
  console.log("Cold:",JSON.stringify(await send(1)));
  console.log("Open:",JSON.stringify(await send(2)));
  ws.close();
} finally {
  browser.kill();
  server.close();
  await pause(1000);
  await rm(profile,{recursive:true,force:true,maxRetries:5}).catch(()=>{});
}
