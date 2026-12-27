import test from "node:test";
import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";
import vm from "node:vm";
const source=await readFile(new URL("../src/content.js",import.meta.url),"utf8");
test("direct sources reject blobs, streaming manifests, DRM and YouTube",()=>{
  const ctx=vm.createContext({URL}); vm.runInContext(source,ctx);
  ctx.document={baseURI:"https://site.test/page"};
  const check=(src,extra={})=>{
    ctx.media={currentSrc:src, dataset:{}, getAttribute(){return null},querySelector(){return null},...extra};
    return vm.runInContext("directSource(media)",ctx);
  };
  assert.equal(check("/movie.mp4"),"https://site.test/movie.mp4");
  for(const src of ["blob:https://site.test/id","data:audio/wav;base64,AA","https://cdn.test/list.m3u8","https://googlevideo.com/file.mp4"])
    assert.equal(check(src),null);
  assert.equal(check("/movie.mp4",{mediaKeys:{}}),null);
  assert.equal(check("/movie.mp4",{dataset:{nexloadEncrypted:"true"}}),null);
});
