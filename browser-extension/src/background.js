const api = globalThis.browser || globalThis.chrome;
const HOST = "com.nexload.host";

async function sendToHost(message) {
  try {
    if (globalThis.browser) return await api.runtime.sendNativeMessage(HOST, message);
    return await new Promise(resolve => {
      api.runtime.sendNativeMessage(HOST, message, reply => {
        const error = api.runtime.lastError;
        resolve(error ? { status: "unknown" } : reply || { status: "unknown" });
      });
    });
  } catch { return { status: "unknown" }; }
}

// Cookie lookup is restricted to the requested URL. Never log these values.
async function browserContext(rawUrl, rawReferrer) {
  const url = new URL(rawUrl);
  let referer;
  try {
    const ref = new URL(rawReferrer);
    if (["http:", "https:"].includes(ref.protocol) && !ref.username && !ref.password &&
        !(ref.protocol === "https:" && url.protocol === "http:"))
      referer = ref.origin === url.origin ? ref.href.split("#")[0] : ref.origin + "/";
  } catch {}
  let cookie;
  try {
    if (api.cookies) {
      const cookies = await api.cookies.getAll({ url: url.href });
      cookie = cookies.filter(c => !c.partitionKey).map(c => c.name + "=" + c.value).join("; ") || undefined;
    }
  } catch {}
  return { referer, user_agent: globalThis.navigator?.userAgent, cookie };
}

api.runtime.onInstalled.addListener(async () => {
  await api.contextMenus.removeAll();
  api.contextMenus.create({
    id: "nexload-download", title: "Download with NexLoad",
    contexts: ["link", "video", "image"]
  });
});

function showError(message) {
  api.notifications.create({ type: "basic", iconUrl: "icon.png", title: "NexLoad", message });
}

api.contextMenus.onClicked.addListener(async info => {
  if (info.menuItemId !== "nexload-download") return;
  let url;
  try {
    url = new URL(info.srcUrl || info.linkUrl);
    if (!["http:", "https:"].includes(url.protocol) || url.username || url.password) return;
  } catch { return; }
  const probe = await sendToHost({ version: 1, kind: "ping" });
  if (probe?.version !== 1 || probe.status !== "ready") {
    showError("NexLoad is unavailable. The browser will download it instead.");
    try { await api.downloads.download({ url: url.href, saveAs: false }); }
    catch { showError("The browser could not start the download either."); }
    return;
  }
  const request = { version: 1, kind: "download", request_id: crypto.randomUUID(), url: url.href,
    context: await browserContext(url.href, info.pageUrl) };
  let result = await sendToHost(request);
  if (result.status === "unknown") result = await sendToHost(request);
  if (result.version === 1 && result.status === "accepted") return;
  if (result.status === "unknown") {
    showError("NexLoad could not confirm the handoff. Check NexLoad before retrying.");
    return;
  }
  showError("NexLoad rejected the download. The browser will download it instead.");
  try { await api.downloads.download({ url: url.href, saveAs: false }); }
  catch { showError("The browser could not start the download either."); }
});

if (typeof importScripts === "function") importScripts("capture.js");
