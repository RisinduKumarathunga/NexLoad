// Add a small control beside direct media sources.
function restrictedSource(raw) {
  try {
    const host = new URL(raw).hostname.toLowerCase();
    return ["youtube.com","youtu.be","googlevideo.com","youtube-nocookie.com"].some(d => host === d || host.endsWith("." + d));
  } catch { return false; }
}
function directSource(media) {
  if (media.srcObject || media.mediaKeys || media.dataset.nexloadEncrypted === "true") return null;
  const raw = media.currentSrc || media.getAttribute("src") || media.querySelector("source[src]")?.src;
  if (!raw) return null;
  try {
    const url = new URL(raw, document.baseURI);
    if (!["http:","https:"].includes(url.protocol) || url.username || url.password || restrictedSource(url.href) ||
        /\.(m3u8|mpd|m4s|ts)$/i.test(url.pathname)) return null;
    const source = media.querySelector("source[src]");
    const type = (media.getAttribute("type") || source?.type || "").toLowerCase();
    if (/mpegurl|dash\+xml/.test(type)) return null;
    return url.href;
  } catch { return null; }
}
if (typeof document !== "undefined" && !restrictedSource(location.href) && !restrictedSource(document.referrer)) {
  const controls = new Map();
  const encrypted = new WeakSet();
  let pending = false;
  function scheduleControls() {
    if (pending) return;
    pending = true;
    requestAnimationFrame(() => { pending = false; updateControls(); });
  }
  function updateControls() {
    for (const [media, button] of controls) {
      if (!media.isConnected || encrypted.has(media) || !directSource(media)) {
        button.remove(); controls.delete(media);
      }
    }
    for (const media of document.querySelectorAll("video,audio")) {
      const url = directSource(media);
      if (!url || encrypted.has(media)) continue;
      let button = controls.get(media);
      if (!button) {
        button = document.createElement("button");
        button.type = "button";
        button.textContent = "Download with NexLoad";
        button.dataset.nexloadButton = "true";
        button.style.cssText = "position:fixed;z-index:2147483647;background:#1956a3;color:white;border:1px solid #fff;border-radius:5px;padding:6px 9px;font:13px system-ui;cursor:pointer;box-shadow:0 1px 5px #0006;";
        button.addEventListener("click", async event => {
          event.preventDefault(); event.stopPropagation();
          const target = directSource(media);
          if (!target || encrypted.has(media)) return;
          button.disabled = true;
          try {
            const api = globalThis.browser || globalThis.chrome;
            await api.runtime.sendMessage({type:"nexload-download",url:target,referrer:location.href});
          } finally { button.disabled = false; }
        });
        document.documentElement.append(button);
        controls.set(media,button);
      }
      const rect = media.getBoundingClientRect();
      const visible = rect.width > 0 && rect.height > 0 && rect.bottom > 0 && rect.right > 0 &&
        rect.top < innerHeight && rect.left < innerWidth && getComputedStyle(media).visibility !== "hidden";
      button.style.display = visible ? "block" : "none";
      button.style.left = Math.max(0, Math.min(innerWidth - button.offsetWidth, rect.left + 6)) + "px";
      button.style.top = Math.max(0, rect.top + 6) + "px";
    }
  }
  document.addEventListener("encrypted", event => { encrypted.add(event.target); scheduleControls(); }, true);
  for (const event of ["loadedmetadata","loadstart","emptied"]) document.addEventListener(event,scheduleControls,true);
  new MutationObserver(records => {
    if (records.some(r => (r.type === "attributes" && !r.target.dataset?.nexloadButton) || [...r.addedNodes, ...r.removedNodes].some(n => n.nodeType === 1 && !n.dataset?.nexloadButton)))
      scheduleControls();
  }).observe(document.documentElement,{subtree:true,childList:true,attributes:true,attributeFilter:["src","type","style","hidden"]});
  addEventListener("scroll",scheduleControls,true);
  addEventListener("resize",scheduleControls);
  scheduleControls();
}
