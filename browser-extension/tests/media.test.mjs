import test from "node:test";
import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";
import vm from "node:vm";
const source=await readFile(new URL("../src/media.js",import.meta.url),"utf8");
test("detects direct media and excludes streams and restricted hosts",()=>{
  const api={storage:{},webRequest:{onBeforeRequest:{addListener(){}},onHeadersReceived:{addListener(){}}},
    tabs:{onRemoved:{addListener(){}}},runtime:{onMessage:{addListener(){}}}};
  const ctx=vm.createContext({api,URL}); vm.runInContext(source,ctx);
  const detect=(url,mime,initiator)=>vm.runInContext("directMedia("+JSON.stringify({url,initiator,responseHeaders:[{name:"Content-Type",value:mime}]})+")",ctx);
  assert.equal(detect("https://cdn.test/movie.mp4","video/mp4").type,"video/mp4");
  assert.equal(detect("https://cdn.test/playlist.m3u8","application/x-mpegurl"),null);
  assert.equal(detect("https://cdn.test/segment.ts","video/mp2t"),null);
  assert.equal(detect("https://googlevideo.com/movie.mp4","video/mp4"),null);
  assert.equal(detect("https://cdn.test/movie.mp4","video/mp4","https://www.youtube.com"),null);
  assert.equal(detect("blob:https://site.test/id","video/mp4"),null);
});
