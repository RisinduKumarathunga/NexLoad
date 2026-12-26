const types = ["pdf", "zip", "png", "jpg", "jpeg", "mp4", "mp3"];
const enabled = document.querySelector("#enabled");
const size = document.querySelector("#size");
const list = document.querySelector("#types");
const status = document.querySelector("#status");
for (const type of types) {
  const label = document.createElement("label");
  const input = document.createElement("input");
  input.type = "checkbox"; input.value = type;
  label.append(input, " " + type.toUpperCase());
  list.append(label);
}
const boxes = [...list.querySelectorAll("input")];
chrome.storage.local.get("captureSettings").then(({captureSettings}) => {
  const s = captureSettings || {enabled:false,minMB:10,types:["pdf","zip","mp4"]};
  enabled.checked = s.enabled; size.value = s.minMB;
  boxes.forEach(b => { b.checked = s.types.includes(b.value); });
});
document.addEventListener("change", async () => {
  const minMB = Number(size.value);
  if (!Number.isSafeInteger(minMB) || minMB < 0 || minMB > 1048576) {
    status.textContent = "Enter a valid minimum size."; return;
  }
  await chrome.storage.local.set({captureSettings:{enabled:enabled.checked,minMB,types:boxes.filter(b=>b.checked).map(b=>b.value)}});
  status.textContent = "Saved";
});

chrome.storage.local.get("lastCapture").then(({lastCapture}) => { document.querySelector("#last").textContent = "Last capture: " + (lastCapture || "none"); });
chrome.storage.onChanged.addListener((changes) => { if (changes.lastCapture) document.querySelector("#last").textContent = "Last capture: " + (changes.lastCapture.newValue || "none"); });