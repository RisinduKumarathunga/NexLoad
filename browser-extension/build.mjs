import { mkdir, copyFile, readFile, writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import path from "node:path";
const root = path.dirname(fileURLToPath(import.meta.url));
const readManifest = async (name) => JSON.parse(await readFile(path.join(root, "manifests", name + ".json"), "utf8"));
const common = await readManifest("chromium");
for (const browser of ["brave", "chrome", "edge"]) {
  const manifest = { ...common, ...await readManifest(browser) };
  const out = path.join(root, "dist", browser);
  await mkdir(out, { recursive: true });
  await writeFile(path.join(out, "manifest.json"), JSON.stringify(manifest, null, 2) + "\n");
  await copyFile(path.join(root, "src/background.js"), path.join(out, "background.js"));
  await copyFile(path.join(root, "../src-tauri/icons/128x128.png"), path.join(out, "icon.png"));
}
console.log("Built Brave, Chrome and Edge extensions.");
