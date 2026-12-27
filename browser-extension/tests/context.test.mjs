import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import vm from "node:vm";
const source = await readFile(new URL("../src/background.js",import.meta.url),"utf8");
test("browser context only requests cookies for the destination URL",async()=>{
  const queries=[];
  const chrome={
    runtime:{onInstalled:{addListener(){}}},
    contextMenus:{onClicked:{addListener(){}}},
    cookies:{async getAll(query){queries.push(query);return [
      {name:"session",value:"destination"}, {name:"partition",value:"other",partitionKey:{topLevelSite:"https://other.test"}}
    ];}}
  };
  const sandbox=vm.createContext({chrome,URL,navigator:{userAgent:"Brave"},console});
  vm.runInContext(source,sandbox);
  const context=await vm.runInContext('browserContext("https://files.test/path/file.pdf","https://page.test/private?q=secret")',sandbox);
  assert.equal(queries.length,1);
  assert.equal(queries[0].url,"https://files.test/path/file.pdf");
  assert.equal(context.cookie,"session=destination");
  assert.equal(context.referer,"https://page.test/");
  assert.equal(context.user_agent,"Brave");
  const downgrade=await vm.runInContext('browserContext("http://files.test/file.pdf","https://page.test/private")',sandbox);
  assert.equal(downgrade.referer,undefined);
});

test("Chromium header capture requests extraHeaders and only reuses the exact download URL",async()=>{
  let send, received, options;
  const noop={addListener(){}};
  const chrome={
    runtime:{onInstalled:noop},contextMenus:{onClicked:noop},
    cookies:{getAll(){throw Error("Unexpected cookie lookup");}},
    webRequest:{
      onSendHeaders:{addListener(fn,filter,opts){send=fn;options=opts;}},
      onHeadersReceived:{addListener(fn){received=fn;}},
      onCompleted:noop,onErrorOccurred:noop
    }
  };
  const ctx=vm.createContext({chrome,browser:chrome,URL,navigator:{userAgent:"Brave"}});
  vm.runInContext(source,ctx);
  assert.ok(options.includes("extraHeaders"));
  send({url:"https://cdn.test/token",requestId:"1",type:"main_frame",requestHeaders:[
    {name:"Cookie",value:"session=secret"},{name:"Referer",value:"https://site.test/"},{name:"User-Agent",value:"Brave"}
  ]});
  received({url:"https://cdn.test/token",requestId:"1",responseHeaders:[{name:"Content-Disposition",value:'attachment; filename="file.rar"'}]});
  const exact=await vm.runInContext('downloadContext("https://cdn.test/token","")',ctx);
  assert.equal(exact.cookie,"session=secret");
  const other=await vm.runInContext('downloadContext("https://other.test/token","")',ctx);
  assert.equal(other.cookie,undefined);
});
