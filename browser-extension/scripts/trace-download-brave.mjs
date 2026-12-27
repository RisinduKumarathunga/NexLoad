// Trace one user-selected download in an isolated Brave profile.
// Run cargo build --manifest-path src-tauri/Cargo.toml --example verify_capture first.
import {spawn,execFile} from "node:child_process";
import {mkdtemp,readFile,mkdir,rm} from "node:fs/promises";
import {tmpdir} from "node:os";
import path from "node:path";
import {randomUUID} from "node:crypto";
const root=await mkdtemp(path.join(tmpdir(),"nexload-trace-"));
const profile=path.join(root,"profile"), downloads=path.join(root,"downloads");
await mkdir(downloads);
const extension=path.resolve("browser-extension/dist/brave");
const browser=spawn(process.env.BRAVE_PATH || "C:\\Program Files\\BraveSoftware\\Brave-Browser\\Application\\brave.exe",[
 "--user-data-dir="+profile,"--remote-debugging-port=0","--no-first-run",
 "--disable-extensions-except="+extension,"--load-extension="+extension,"about:blank"
],{stdio:"ignore"});
const sleep=ms=>new Promise(r=>setTimeout(r,ms));
async function poll(fn,n=150){for(let i=0;i<n;i++){try{const v=await fn();if(v)return v;}catch{}await sleep(200);}throw Error("Timed out waiting for Brave");}
const sockets=[];
async function connect(target, onEvent=()=>{}){
 const ws=new WebSocket(target.webSocketDebuggerUrl);sockets.push(ws);
 await new Promise((r,j)=>{ws.onopen=r;ws.onerror=j;});
 let serial=0;const pending=new Map();
 ws.onmessage=e=>{const m=JSON.parse(e.data);if(!pending.has(m.id)){onEvent(m);return;}
 const {resolve,reject}=pending.get(m.id);pending.delete(m.id);m.error?reject(Error(m.error.message)):resolve(m.result);};
 const call=(method,params={})=>new Promise((resolve,reject)=>{const id=++serial;pending.set(id,{resolve,reject});ws.send(JSON.stringify({id,method,params}));});
 const evaluate=async expression=>{const r=await call("Runtime.evaluate",{expression,awaitPromise:true,returnByValue:true,userGesture:true});if(r.exceptionDetails)throw Error("Evaluation failed");return r.result.value;};
 return {call,evaluate};
}
const get=(headers,key)=>Object.entries(headers||{}).find(([k])=>k.toLowerCase()===key)?.[1];
const hostname=value=>{try{return new URL(value).hostname;}catch{return "";}};
const requests=new Map(), responses=[];
try{
 const port=await poll(async()=>(await readFile(path.join(profile,"DevToolsActivePort"),"utf8")).split("\n")[0]);
 const endpoint="http://127.0.0.1:"+port;
 const targets=async()=>(await fetch(endpoint+"/json/list")).json();
 const target=await (await fetch(endpoint+"/json/new?about:blank",{method:"PUT"})).json();
 const page=await connect(target,m=>{
  const p=m.params||{}, id=p.requestId;
  if(m.method==="Network.requestWillBeSent"){
   const record=requests.get(id)||{};record.url=p.request.url;record.type=p.type;
   if(p.redirectResponse) (record.redirects||=[]).push({host:hostname(p.redirectResponse.url),status:p.redirectResponse.status});
   requests.set(id,record);
  }
  if(m.method==="Network.requestWillBeSentExtraInfo"){
   const record=requests.get(id)||{};record.headers=p.headers;requests.set(id,record);
  }
  if(m.method==="Network.responseReceived"){
   const r=p.response, disposition=get(r.headers,"content-disposition");
   if(disposition && /attachment/i.test(disposition) && /\.rar(?:[";\s]|$)/i.test(disposition))
    responses.push({id,host:hostname(r.url),status:r.status,contentType:get(r.headers,"content-type"),contentDisposition:disposition});
  }
 });
 await page.call("Browser.setDownloadBehavior",{behavior:"allow",downloadPath:downloads});
 await page.call("Network.enable");await page.call("Page.enable");
 await page.call("Page.navigate",{url:process.env.TRACE_PAGE_URL || "https://www.mediafire.com/file/hx7kowioxh9seyu/FREE_-_FFA.rar/file"});
 await poll(()=>page.evaluate('!!document.querySelector("#downloadButton")'));
 await page.evaluate('document.querySelector("#downloadButton").click(); true');
 const observed=await poll(()=>responses[0],100);
 await sleep(1500);
 const request=requests.get(observed.id)||{}, headers=request.headers||{};
 const cookie=get(headers,"cookie");
 console.log("Brave download",JSON.stringify({...observed,redirects:request.redirects||[],
  headers:Object.keys(headers).map(k=>k.toLowerCase()).filter(k=>["referer","user-agent","cookie","accept","accept-encoding","range"].includes(k)),
  cookieNames:typeof cookie==="string"?cookie.split(";").map(v=>v.trim().split("=")[0]):[]}));
 const workerTarget=await poll(async()=>(await targets()).find(t=>t.type==="service_worker"&&t.url.includes("jmkikibijlpcmekananblcbclolgnmli")));
 const worker=await connect(workerTarget);
 // Use the extension's own URL-scoped cookie lookup and referrer handling.
 const item=await worker.evaluate('chrome.downloads.search({}).then(xs=>xs.find(x=>/\\.rar$/i.test(x.filename||"")))');
 if(!item) throw Error("Brave did not expose a RAR download item");
 const context=await worker.evaluate('downloadContext('+JSON.stringify(item.finalUrl||item.url)+','+JSON.stringify(item.referrer||"")+')');
 const input={version:1,kind:"capture",request_id:randomUUID(),url:item.finalUrl||item.url,file_type:"rar",context};
 if(item.totalBytes>0)input.expected_size=item.totalBytes;
 console.log("Extension",JSON.stringify({host:hostname(input.url),size:input.expected_size,referer:!!context.referer,
  userAgent:!!context.user_agent,cookieNames:(context.cookie||"").split(";").filter(Boolean).map(v=>v.trim().split("=")[0])}));
 const exe=path.resolve("src-tauri/target/debug/examples/verify_capture.exe");
 const output=await new Promise((resolve,reject)=>{
  const proc=spawn(exe,[],{stdio:["pipe","pipe","pipe"]});let out="";
  proc.stdout.on("data",b=>out+=b);proc.on("error",reject);
  proc.on("close",code=>code===0?resolve(out.trim()):reject(Error("Verifier exited "+code)));
  proc.stdin.end(JSON.stringify(input));
 });
 console.log("NexLoad verification",output);
}finally{
 for(const ws of sockets)ws.close();browser.kill();await sleep(1200);
 await rm(root,{recursive:true,force:true,maxRetries:5}).catch(()=>{});
}
