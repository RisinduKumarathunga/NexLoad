const api = globalThis.chrome;
const HOST = "com.nexload.host";

api.runtime.onInstalled.addListener(() => {
  api.contextMenus.removeAll(() => {
    api.contextMenus.create({
      id: "nexload-download",
      title: "Download with NexLoad",
      contexts: ["link", "video", "image"]
    });
  });
});

function sendToHost(url) {
  return new Promise((resolve) => {
    api.runtime.sendNativeMessage(HOST, {
      version: 1, kind: "download", request_id: crypto.randomUUID(), url
    }, (reply) => {
      const error = api.runtime.lastError;
      resolve(error ? { status: "unknown" } : reply || { status: "unknown" });
    });
  });
}

function showError(message) {
  api.notifications.create({
    type: "basic", iconUrl: "icon.png", title: "NexLoad", message
  });
}

api.contextMenus.onClicked.addListener(async (info) => {
  if (info.menuItemId !== "nexload-download") return;
  const raw = info.srcUrl || info.linkUrl;
  let url;
  try {
    url = new URL(raw);
    if (!["http:", "https:"].includes(url.protocol) || url.username || url.password) return;
  } catch { return; }
  const result = await sendToHost(url.href);
  if (result.version === 1 && result.status === "accepted") return;
  showError("NexLoad could not confirm the download. The browser will download it instead.");
  api.downloads.download({ url: url.href }, () => {
    if (api.runtime.lastError) showError("The browser could not start the download either.");
  });
});

if (chrome.runtime.getManifest().action?.default_popup) importScripts("capture.js");
