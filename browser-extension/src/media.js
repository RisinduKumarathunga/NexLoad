// Direct media observed in the current tab. Session storage survives worker suspension.
const mediaStore = api.storage.session;
const memoryMedia = new Map();
let mediaWrites = Promise.resolve();
function restrictedMediaUrl(raw) {
  try {
    const host = new URL(raw).hostname.toLowerCase();
    return ["youtube.com", "youtu.be", "googlevideo.com", "youtube-nocookie.com"].some(d => host === d || host.endsWith("." + d));
  } catch { return false; }
}
function directMedia(details) {
  let url;
  try { url = new URL(details.url); } catch { return null; }
  if (!["http:", "https:"].includes(url.protocol) || url.username || url.password ||
      restrictedMediaUrl(url.href) || restrictedMediaUrl(details.initiator) || restrictedMediaUrl(details.documentUrl)) return null;
  const mime = (details.responseHeaders || []).find(h => h.name.toLowerCase() === "content-type")?.value?.split(";")[0].trim().toLowerCase() || "";
  const ext = url.pathname.match(/\.([a-z0-9]+)$/i)?.[1]?.toLowerCase();
  if (["m3u8", "mpd", "ts", "m4s"].includes(ext) || mime === "video/mp2t") return null;
  if (!/^(video|audio)\//.test(mime) && !["mp4","webm","mov","mkv","mp3","wav","flac","m4a","aac","ogg"].includes(ext)) return null;
  return { url: url.href, type: mime || ext };
}
async function getMedia(tabId) {
  const key = "media:" + tabId;
  return mediaStore ? (await mediaStore.get(key))[key] || { links:[], page:"" } : memoryMedia.get(key) || { links:[], page:"" };
}
async function putMedia(tabId, value) {
  const key = "media:" + tabId;
  if (mediaStore) await mediaStore.set({[key]:value});
  else memoryMedia.set(key,value);
}
function updateMedia(work) {
  mediaWrites = mediaWrites.then(work).catch(() => {});
}
api.webRequest.onBeforeRequest.addListener(details => {
  if (details.tabId >= 0 && details.type === "main_frame")
    updateMedia(() => putMedia(details.tabId, {page:details.url, links:[]}));
}, {urls:["http://*/*","https://*/*"], types:["main_frame"]});
api.webRequest.onHeadersReceived.addListener(details => {
  if (details.tabId < 0 || details.type === "main_frame") return;
  const link = directMedia(details);
  if (!link) return;
  updateMedia(async () => {
    const state = await getMedia(details.tabId);
    if (restrictedMediaUrl(state.page) || state.links.some(l => l.url === link.url)) return;
    state.links.unshift(link); state.links = state.links.slice(0, 50);
    await putMedia(details.tabId, state);
  });
}, {urls:["http://*/*","https://*/*"]}, ["responseHeaders"]);
api.tabs.onRemoved.addListener(tabId => {
  updateMedia(async () => {
    const key = "media:" + tabId;
    if (mediaStore) await mediaStore.remove(key); else memoryMedia.delete(key);
  });
});
api.runtime.onMessage.addListener((message, sender, respond) => {
  if (message?.type === "nexload-popup") {
    void (async () => {
      const [tab] = await api.tabs.query({active:true, currentWindow:true});
      await mediaWrites;
      const state = tab?.id != null ? await getMedia(tab.id) : {links:[]};
      const status = await sendToHost({version:1, kind:"status"});
      respond({connected:status?.version === 1 && status.status === "connected", links:state.links, page:state.page});
    })().catch(() => respond({connected:false,links:[]}));
    return true;
  }
  if (message?.type === "nexload-download") {
    if (restrictedMediaUrl(message.url) || restrictedMediaUrl(sender?.url) || restrictedMediaUrl(sender?.tab?.url) ||
        /\.(m3u8|mpd|m4s|ts)$/i.test((() => { try { return new URL(message.url).pathname; } catch { return ""; } })())) {
      respond({ok:false}); return false;
    }
    void queueDownload(message.url, message.referrer || sender?.tab?.url).then(() => respond({ok:true}), () => respond({ok:false}));
    return true;
  }
});
