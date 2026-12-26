if (api.runtime.getManifest().action?.default_popup) {
  const types = ["pdf", "zip", "png", "jpg", "jpeg", "mp4", "mp3"];
  const defaults = { enabled: false, minMB: 10, types: ["pdf", "zip", "mp4"] };
  const active = new Set();
  const changed = new Set();

  async function report(reason) {
    await api.storage.local.set({ lastCapture: reason });
  }

  function schedule(id) {
    if (active.has(id)) { changed.add(id); return; }
    active.add(id);
    void capture(id).finally(() => {
      active.delete(id);
      if (changed.delete(id)) schedule(id);
    });
  }

  async function capture(id) {
    let paused = false;
    const key = "capture:" + id;
    try {
      const stored = await api.storage.local.get([key, "captureSettings"]);
      const settings = stored.captureSettings || defaults;
      if (!settings.enabled || stored[key]) return;
      const [item] = await api.downloads.search({ id });
      if (!item || item.incognito || item.state !== "in_progress" || item.paused) {
        await report("Download is no longer available for capture."); return;
      }
      if (!/^https?:\/\//i.test(item.url)) { await report("Unsupported URL."); return; }
      if (!Number.isSafeInteger(item.totalBytes) || item.totalBytes <= 0) {
        await report("Waiting for file size."); return;
      }
      if (item.totalBytes < settings.minMB * 1024 * 1024) {
        await report("Below minimum size."); return;
      }
      let filename = (item.filename || "").split(/[\\/]/).pop();
      if (!filename) {
        try { filename = decodeURIComponent(new URL(item.url).pathname.split("/").pop()); } catch {}
      }
      const type = filename?.match(/\.([a-z0-9]+)$/i)?.[1]?.toLowerCase();
      if (!type) { await report("Waiting for filename."); return; }
      if (!types.includes(type) || !settings.types.includes(type)) {
        await report("File type is not selected."); return;
      }
      const requestId = crypto.randomUUID();
      await api.storage.local.set({ [key]: { requestId, state: "pending" } });
      await api.downloads.pause(id);
      paused = true;
      const [current] = await api.downloads.search({ id });
      if (!current || current.state !== "in_progress" || !current.paused) {
        await report("Download finished or could not be paused."); return;
      }
      await report("Waiting for NexLoad verification.");
      const reply = await new Promise(resolve => {
        api.runtime.sendNativeMessage(HOST, {
          version: 1, kind: "capture", request_id: requestId, url: item.url,
          expected_size: item.totalBytes, file_type: type
        }, result => {
          const error = api.runtime.lastError;
          resolve(error ? { status: "host unavailable" } : result);
        });
      });
      if (reply?.version !== 1 || reply.status !== "verified") {
        await report("NexLoad: " + (reply?.status || "no reply") + ". Browser download kept.");
        await api.storage.local.set({ [key]: { requestId, state: "done" } });
        return;
      }
      await api.storage.local.set({ [key]: { requestId, state: "verified" } });
      const [latest] = await api.downloads.search({ id });
      if (latest?.state === "in_progress") {
        await api.downloads.cancel(id);
        paused = false;
        await report("Captured and verified.");
      } else {
        paused = false;
        await report("NexLoad verified, but the browser download already finished.");
      }
      await api.storage.local.set({ [key]: { requestId, state: "done" } });
    } catch (error) {
      await report("Capture failed: " + (error?.message || String(error))).catch(() => {});
    } finally {
      if (paused) await api.downloads.resume(id).catch(() => {});
    }
  }

  api.downloads.onCreated.addListener(item => schedule(item.id));
  api.downloads.onChanged.addListener(delta => {
    if (delta.filename || delta.totalBytes || delta.state) schedule(delta.id);
  });
  void api.storage.local.get(null).then(async stored => {
    for (const [key, record] of Object.entries(stored)) {
      if (!key.startsWith("capture:") || !["pending", "verified"].includes(record?.state)) continue;
      const id = Number(key.slice(8));
      if (active.has(id)) continue;
      const [item] = await api.downloads.search({ id });
      if (record.state === "verified") {
        if (item?.state === "in_progress") await api.downloads.cancel(id).catch(() => {});
      } else if (item?.state === "in_progress" && item.paused) {
        await api.downloads.resume(id).catch(() => {});
      }
      await api.storage.local.set({ [key]: { ...record, state: "done" } });
    }
  }).catch(() => {});
}
