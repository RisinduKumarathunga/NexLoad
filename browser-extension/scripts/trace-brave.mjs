import { spawn } from "node:child_process";
import { mkdtemp, readFile, writeFile, cp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import http from "node:http";
import { randomUUID } from "node:crypto";
const root = await mkdtemp(path.join(tmpdir(),"nexload-trace-"));
const ext = path.join(root,"extension"), profile = path.join(root,"profile");
await cp(path.resolve("browser-extension/dist/brave"),ext,{recursive:true});
const file = path.join(ext,"capture.js");
let source = await readFile(file,"utf8");
source = 'globalThis.captureTrace = []; const trace = (step, value) => captureTrace.push({step,value});' + source;
source = source.replace('const settings = stored.captureSettings || defaults;', 'const settings = stored.captureSettings || defaults; trace("settings",settings);')
.replace('const [item] = await api.downloads.search({ id });', 'const [item] = await api.downloads.search({ id }); trace("item",item && {state:item.state,paused:item.paused,filename:item.filename,totalBytes:item.totalBytes});')
.replace('const requestId = crypto.randomUUID();', 'trace("rules passed",true); const requestId = crypto.randomUUID();')
.replace('const reply = await new Promise(resolve => {', 'trace("paused",id); const reply = await new Promise(resolve => {')
.replace('const error = api.runtime.lastError;', 'const error = api.runtime.lastError; trace("native reply",error?.message || result);')
.replace('await api.downloads.cancel(id);', 'trace("cancel",id); await api.downloads.cancel(id);')
.replace('await api.storage.local.set({ lastCapture: reason });', 'trace("reason",reason); await api.storage.local.set({ lastCapture: reason });')
.replace('api.downloads.onCreated.addListener(item => schedule(item.id));', 'api.downloads.onCreated.addListener(item => { trace("created",{id:item.id,filename:item.filename,totalBytes:item.totalBytes}); schedule(item.id); });')
.replace('api.downloads.onChanged.addListener(delta => {', 'api.downloads.onChanged.addListener(delta => { trace("changed",delta);');
await writeFile(file,source);
const server=http.createServer((req,res)=>{
 const size=2*1024*1024;
 res.writeHead(200,{"Content-Type":"application/pdf","Content-Length":size,"Content-Disposition":'attachment; filename="nexload-trace-'+randomUUID()+'.pdf"'});
 const body=Buffer.alloc(size,32); body.write("%PDF-1.7\n");
 let offset=0;
 const timer=setInterval(()=>{if(res.destroyed || offset>=size){clearInterval(timer);res.end();return;}res.write(body.subarray(offset,offset+16384));offset+=16384;},40);
});
await new Promise(r=>server.listen(0,"127.0.0.1",r));
const browser=spawn("C:\\Program Files\\BraveSoftware\\Brave-Browser\\Application\\brave.exe",[
 "--user-data-dir="+profile,"--remote-debugging-port=0","--no-first-run","--disable-extensions-except="+ext,"--load-extension="+ext,"about:blank"
],{stdio:"ignore"});
const sleep=ms=>new Promise(r=>setTimeout(r,ms));
try {
 let port,target;
 for(let i=0;i<100;i++){try{port=(await readFile(path.join(profile,"DevToolsActivePort"),"utf8")).split("\n")[0];break;}catch{}await sleep(200);}
 for(let i=0;i<100;i++){const ts=await(await fetch("http://127.0.0.1:"+port+"/json/list")).json();target=ts.find(t=>t.type==="service_worker"&&t.url.includes("jmkikibijlpcmekananblcbclolgnmli"));if(target)break;await sleep(200);}
 if(!target)throw Error("No extension worker");
 const ws=new WebSocket(target.webSocketDebuggerUrl);
 await new Promise((r,j)=>{ws.onopen=r;ws.onerror=j});
 const evaluate=(id,expression)=>new Promise((r,j)=>{
  const listener=e=>{const m=JSON.parse(e.data);if(m.id===id){ws.removeEventListener("message",listener);m.error?j(Error(JSON.stringify(m.error))):r(m.result)}};
  ws.addEventListener("message",listener);
  ws.send(JSON.stringify({id,method:"Runtime.evaluate",params:{expression,awaitPromise:true,returnByValue:true}}));
 });
 console.log("Settings:",JSON.stringify(await evaluate(1,'chrome.storage.local.set({captureSettings:{enabled:true,minMB:1,types:["pdf"]}}).then(()=>true)')));
 const url="http://127.0.0.1:"+server.address().port+"/test.pdf";
 console.log("Download:",JSON.stringify(await evaluate(2,'chrome.downloads.download('+JSON.stringify({url})+')')));
 await sleep(8000);
 console.log("Trace:",JSON.stringify(await evaluate(3,'globalThis.captureTrace')));
 console.log("Downloads:",JSON.stringify(await evaluate(4,'chrome.downloads.search({}).then(xs=>xs.map(x=>({id:x.id,state:x.state,paused:x.paused,filename:x.filename,totalBytes:x.totalBytes})))')));
 ws.close();
} finally {browser.kill();server.close();await sleep(1000);await rm(root,{recursive:true,force:true,maxRetries:5}).catch(()=>{});}
