// Brave calls this hook before showing its Save As dialog.
if (api.runtime.getManifest().permissions.includes("downloads")) {
  const captureTypes = ["pdf", "zip", "rar", "7z", "png", "jpg", "jpeg", "mp4", "mp3", "webm", "wav", "flac"];
  const captureDefaults = { enabled: true, minMB: 0, types: ["pdf", "zip", "rar", "7z", "mp4"] };
  let logQueue = Promise.resolve();
  function report(reason) {
    console.info("NexLoad capture:", reason);
    logQueue = logQueue.then(async () => {
      const { captureLog = [] } = await api.storage.local.get("captureLog");
      await api.storage.local.set({ lastCapture: reason, captureLog: [...captureLog, { time: Date.now(), reason }].slice(-100) });
    }).catch(() => {});
    return logQueue;
  }
  async function determine(item, suggest) {
    let suggested = false;
    const finish = () => { if (!suggested) { suggested = true; suggest(); } };
    const skip = async reason => { finish(); await report(reason); };
    try {
      if (item.incognito) return await skip("Skipped private download.");
      if (item.byExtensionId === api.runtime.id) return await skip("Skipped extension download.");
      let url;
      try { url = new URL(item.finalUrl || item.url); } catch { return await skip("Skipped invalid URL."); }
      if (!["http:", "https:"].includes(url.protocol) || url.username || url.password)
        return await skip("Skipped unsupported URL.");
      const settings = (await api.storage.local.get("captureSettings")).captureSettings || captureDefaults;
      if (!settings.enabled) return await skip("Capture is disabled.");
      const name = (item.filename || "").split(/[\\/]/).pop();
      const type = (name?.match(/\.([a-z0-9]+)$/i)?.[1] ||
        url.pathname.match(/\.([a-z0-9]+)$/i)?.[1] || "").toLowerCase();
      if (!type) return await skip("Skipped unknown file type.");
      if (!captureTypes.includes(type)) return await skip("Unsupported file type.");
      const size = Number.isSafeInteger(item.totalBytes) && item.totalBytes > 0 ? item.totalBytes : null;
      if (settings.minMB > 0 && size === null) return await skip("Skipped unknown file size.");
      if (size !== null && size < settings.minMB * 1024 * 1024) return await skip("Below minimum size.");
      const sync = await sendToHost({ version: 1, kind: "settings" });
      if (sync?.version !== 1 || sync.status !== "settings" || !Array.isArray(sync.capture_types))
        return await skip("NexLoad settings unavailable. Browser download kept.");
      await api.storage.local.set({ syncedCaptureTypes: sync.capture_types });
      if (!sync.capture_types.includes(type)) return await skip("File type is not selected.");
      const request = { version: 1, kind: "capture", request_id: crypto.randomUUID(),
        url: url.href, file_type: type, context: await downloadContext(url.href, item.referrer) };
      if (size !== null) request.expected_size = size;
      let reply = await sendToHost(request);
      if (reply?.status === "unknown") reply = await sendToHost(request);
      if (reply?.version !== 1 || reply.status !== "verified")
        return await skip("NexLoad: " + (reply?.status || "no reply") + ". Browser download kept.");
      // Cancel only after the desktop has verified and accepted the request.
      await api.downloads.cancel(item.id);
      finish();
      await report("Captured and verified.");
    } catch {
      finish();
      await report("Capture failed. Browser download kept.");
    }
  }
  if (api.downloads.onDeterminingFilename) {
    api.downloads.onDeterminingFilename.addListener((item, suggest) => {
      void determine(item, suggest);
      return true;
    });
  }
}
