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
