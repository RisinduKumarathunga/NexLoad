import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { webcrypto } from "node:crypto";
import vm from "node:vm";
const source = await readFile(new URL("../src/capture.js", import.meta.url), "utf8");
async function run(overrides = {}, response = "verified", settings) {
  const calls = [], log = {};
  let listener;
  const api = {
    runtime: { id:"extension", getManifest:()=>({permissions:["downloads"]}) },
    storage: {local:{
      async get() { return {...log, captureSettings:settings}; },
      async set(v) { Object.assign(log,v); }
    }},
    downloads: {
      onDeterminingFilename:{addListener(fn) { listener=fn; }},
      async cancel(id) { calls.push("cancel"); }
    }
  };
  const sendToHost=async req => { calls.push(req.kind); return req.kind==="settings" ? {version:1,status:"settings",capture_types:["pdf","zip","mp4"]} : {version:1,status:response}; };
  vm.runInNewContext(source,{api,sendToHost,downloadContext:async()=>({}),URL,crypto:webcrypto,console:{info(){}}});
  let suggested=0;
  assert.equal(listener({id:1,url:"https://example.com/file.pdf",filename:"file.pdf",totalBytes:1024,...overrides},()=>{suggested++;calls.push("suggest");}),true);
  for(let i=0;i<12;i++) await new Promise(r=>setImmediate(r));
  return {calls,log,suggested};
}
test("verified capture cancels only after acceptance",async()=>{
  const r=await run();
  assert.deepEqual(r.calls,["settings","capture","cancel","suggest"]);
  assert.equal(r.log.lastCapture,"Captured and verified.");
});
test("rejection and unsupported downloads keep the browser suggestion",async()=>{
  for(const [item,status,settings] of [[{},"unverified"],[{url:"blob:https://example.com/id"}], [{incognito:true}], [{filename:"file.exe"}], [{}, "verified",{enabled:false,types:[]} ]]) {
    const r=await run(item,status,settings);
    assert.equal(r.suggested,1);
    assert.ok(!r.calls.includes("cancel"));
    assert.ok(r.log.captureLog.length);
  }
});
test("unknown size can be verified when no minimum is set",async()=>{
  assert.ok((await run({totalBytes:-1})).calls.includes("capture"));
  assert.ok(!(await run({totalBytes:-1},"verified",{enabled:true,minMB:1,types:["pdf"]})).calls.includes("capture"));
});
