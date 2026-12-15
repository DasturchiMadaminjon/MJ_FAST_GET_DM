"use strict";
const $ = (id) => document.getElementById(id);

chrome.storage.sync.get({ enabled: true, minSizeMB: 2 }).then((s) => {
  $("enabled").checked = s.enabled;
  $("min").value = s.minSizeMB;
});
$("enabled").addEventListener("change", (e) => chrome.storage.sync.set({ enabled: e.target.checked }));
$("min").addEventListener("change", (e) => chrome.storage.sync.set({ minSizeMB: Math.max(0, Number(e.target.value) || 0) }));

chrome.runtime.sendMessage({ type: "ping" }).then((r) => {
  const el = $("status");
  if (r && r.ok) {
    el.textContent = "✓ Dastur bilan aloqa bor";
    el.className = "status ok";
  } else {
    el.textContent = "✗ Dastur topilmadi. Native host o'rnatilganini tekshiring.";
    el.className = "status err";
  }
});
