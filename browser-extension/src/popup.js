const api = globalThis.browser || globalThis.chrome;
const enabled = document.querySelector("#enabled");
const connection = document.querySelector("#connection");
const list = document.querySelector("#links");
async function loadSettings() {
  const stored = await api.storage.local.get(["captureSettings","lastCapture"]);
  enabled.checked = stored.captureSettings?.enabled ?? true;
  document.querySelector("#last").textContent = stored.lastCapture || "";
}
enabled.addEventListener("change", async () => {
  const {captureSettings} = await api.storage.local.get("captureSettings");
  await api.storage.local.set({captureSettings:{minMB:0, ...captureSettings, enabled:enabled.checked}});
});
async function refresh() {
  connection.textContent = "Checking connection…";
  try {
    const state = await api.runtime.sendMessage({type:"nexload-popup"});
    connection.textContent = state.connected ? "Connected to NexLoad" : "NexLoad is disconnected";
    list.replaceChildren();
    for (const link of state.links || []) {
      const row = document.createElement("li"), name = document.createElement("span"), button = document.createElement("button");
      try { name.textContent = decodeURIComponent(new URL(link.url).pathname.split("/").pop()) || link.type; }
      catch { name.textContent = link.type; }
      button.textContent = "Download";
      button.addEventListener("click", async () => {
        button.disabled = true;
        try { await api.runtime.sendMessage({type:"nexload-download",url:link.url,referrer:state.page}); }
        finally { button.disabled = false; }
      });
      row.append(name,button); list.append(row);
    }
    document.querySelector("#empty").hidden = !!state.links?.length;
  } catch { connection.textContent = "NexLoad is disconnected"; }
}
document.querySelector("#refresh").addEventListener("click", refresh);
api.storage.onChanged.addListener(changes => {
  if (changes.lastCapture) document.querySelector("#last").textContent = changes.lastCapture.newValue || "";
});
void loadSettings(); void refresh();
