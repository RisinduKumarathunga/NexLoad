import { mkdir, copyFile, readFile, writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import path from "node:path";
const root = path.dirname(fileURLToPath(import.meta.url));
const readManifest = async name => JSON.parse(await readFile(path.join(root, "manifests", name + ".json"), "utf8"));
const common = await readManifest("chromium");
for (const browser of ["brave", "chrome", "edge", "firefox"]) {
  const manifest = { ...common, ...(browser === "firefox" ? {} : await readManifest(browser)) };
  manifest.permissions = [...common.permissions, "storage", "cookies", "webRequest"];
  manifest.host_permissions = ["http://*/*", "https://*/*"];
  manifest.content_scripts = [{matches:["http://*/*","https://*/*"], js:["content.js"], all_frames:true, run_at:"document_idle"}];
  manifest.action = { default_popup: "popup.html", default_title: "NexLoad capture" };
  if (browser === "firefox") {
    delete manifest.key;
    manifest.description = "Send Firefox downloads to NexLoad.";
    manifest.background = { scripts: ["background.js", "capture.js", "media.js"] };
    manifest.browser_specific_settings = { gecko: { id: "nexload@desktop.nexload", strict_min_version: "109.0" } };
  }
  const out = path.join(root, "dist", browser);
  await mkdir(out, { recursive: true });
  await writeFile(path.join(out, "manifest.json"), JSON.stringify(manifest, null, 2) + "\n");
  for (const file of ["background.js", "capture.js", "media.js", "content.js", "popup.html", "popup.js"])
    await copyFile(path.join(root, "src", file), path.join(out, file));
  await copyFile(path.join(root, "../src-tauri/icons/128x128.png"), path.join(out, "icon.png"));
}
console.log("Built Brave, Chrome, Edge and Firefox extensions.");
