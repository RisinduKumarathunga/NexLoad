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

// Retain only the headers for the exact outgoing URL, briefly and in memory.
const downloadHeaders = new Map();
const pendingDownloadHeaders = new Map();
if (api.webRequest?.onSendHeaders) {
  const rememberDownloadHeaders = details => {
    const namedFile = /\.(pdf|zip|rar|7z|png|jpe?g|mp4|mp3|webm|wav|flac)$/i.test(new URL(details.url).pathname);
    if (!namedFile && !["main_frame","sub_frame","other","xmlhttprequest"].includes(details.type)) return;
    const now = Date.now();
    for (const [url, entry] of downloadHeaders) if (now - entry.time > 30000) downloadHeaders.delete(url);
    if (downloadHeaders.size >= 128) downloadHeaders.delete(downloadHeaders.keys().next().value);
    const headers = new Map((details.requestHeaders || []).map(h => [h.name.toLowerCase(), h.value]));
    const entry = {time:now, context:{
      referer:headers.get("referer"), user_agent:headers.get("user-agent"), cookie:headers.get("cookie")
    }};
    if (namedFile) downloadHeaders.set(details.url, entry);
    else if (details.requestId) {
      if (pendingDownloadHeaders.size >= 128) pendingDownloadHeaders.delete(pendingDownloadHeaders.keys().next().value);
      pendingDownloadHeaders.set(details.requestId, {url:details.url, entry});
    }
  };
  const filter = {urls:["http://*/*","https://*/*"]};
  // Chromium requires extraHeaders for Cookie and Referer. Some Firefox
  // versions reject that option, so register without it there.
  try { api.webRequest.onSendHeaders.addListener(rememberDownloadHeaders, filter, ["requestHeaders", "extraHeaders"]); }
  catch { api.webRequest.onSendHeaders.addListener(rememberDownloadHeaders, filter, ["requestHeaders"]); }
  api.webRequest.onHeadersReceived?.addListener(details => {
    const pending = pendingDownloadHeaders.get(details.requestId);
    if (!pending) return;
    pendingDownloadHeaders.delete(details.requestId);
    const disposition = (details.responseHeaders || []).find(h => h.name.toLowerCase() === "content-disposition")?.value || "";
    if (pending.url === details.url && Date.now() - pending.entry.time <= 30000 && /^\s*attachment(?:;|$)/i.test(disposition))
      downloadHeaders.set(details.url, pending.entry);
  }, filter, ["responseHeaders"]);
  const forgetPending = details => pendingDownloadHeaders.delete(details.requestId);
  api.webRequest.onCompleted?.addListener(forgetPending, filter);
  api.webRequest.onErrorOccurred?.addListener(forgetPending, filter);
}
async function downloadContext(url, referrer) {
  const entry = downloadHeaders.get(url);
  if (entry && Date.now() - entry.time <= 30000) return entry.context;
  // Without the actual request, do not guess which cookies the browser sent.
  const context = await browserContext(url, referrer, false);
  return context;
}

// Cookie lookup is restricted to the requested URL. Never log these values.
async function browserContext(rawUrl, rawReferrer, includeCookies = true) {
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
    if (includeCookies && api.cookies) {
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

async function queueDownload(rawUrl, referrer) {
  let url;
  try {
    url = new URL(rawUrl);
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
    context: await browserContext(url.href, referrer) };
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
}
api.contextMenus.onClicked.addListener(info => {
  if (info.menuItemId === "nexload-download") return queueDownload(info.srcUrl || info.linkUrl, info.pageUrl);
});

if (typeof importScripts === "function") importScripts("capture.js", "media.js");

