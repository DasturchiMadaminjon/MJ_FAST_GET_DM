// MJ Fast Get DM — frontend.
// Faqat Tauri core API ishlatiladi (window.__TAURI__.core / event).
// Barcha matnlar textContent orqali qo'yiladi (XSS himoyasi).
"use strict";

const tauri = window.__TAURI__;
const invoke = (cmd, args) => tauri.core.invoke(cmd, args);

const state = {
  jobs: new Map(),
  filter: "all",
  selected: null,
  settings: null,
  license: null,
  dirty: true,
};

const TYPES = {
  video: ["mp4", "mkv", "avi", "mov", "webm", "flv", "wmv", "m4v", "ts", "3gp"],
  audio: ["mp3", "flac", "wav", "aac", "ogg", "m4a", "opus", "wma"],
  archive: ["zip", "rar", "7z", "tar", "gz", "xz", "bz2", "zst", "iso"],
  program: ["exe", "msi", "apk", "dmg", "deb", "rpm", "appimage", "msix"],
  document: ["pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "epub", "djvu", "csv"],
};
const ICONS = { video: "🎬", audio: "🎵", archive: "🗜", program: "💿", document: "📄", other: "📦" };
const STATUS_TEXT = {
  queued: "Navbatda", downloading: "Yuklanmoqda", paused: "Pauza", completed: "Tugadi", failed: "Xato",
};

// ───────────── yordamchilar ─────────────
const $ = (sel) => document.querySelector(sel);

function fmtBytes(n) {
  if (n == null) return "—";
  const u = ["B", "KB", "MB", "GB", "TB"];
  let i = 0, v = Number(n);
  while (v >= 1024 && i < u.length - 1) { v /= 1024; i++; }
  return `${v.toFixed(i === 0 ? 0 : 1)} ${u[i]}`;
}
function fmtEta(job) {
  if (job.status !== "downloading" || !job.total || !job.speed_bps) return "—";
  const s = Math.max(0, Math.round((job.total - job.downloaded) / job.speed_bps));
  if (s < 60) return `${s} s`;
  if (s < 3600) return `${Math.floor(s / 60)} m ${s % 60} s`;
  return `${Math.floor(s / 3600)} soat ${Math.floor((s % 3600) / 60)} m`;
}
function displayName(job) {
  if (job.file_name) return job.file_name;
  try {
    const u = new URL(job.url);
    return decodeURIComponent(u.pathname.split("/").pop() || u.hostname);
  } catch { return job.url; }
}
function typeOf(job) {
  const ext = displayName(job).split(".").pop().toLowerCase();
  for (const [t, list] of Object.entries(TYPES)) if (list.includes(ext)) return t;
  return "other";
}
function percent(job) {
  if (job.status === "completed") return 100;
  if (!job.total) return 0;
  return Math.min(100, (job.downloaded / job.total) * 100);
}
function matches(job, f) {
  switch (f) {
    case "all": return true;
    case "active": return job.status === "downloading" || job.status === "queued";
    case "unfinished": return job.status !== "completed";
    case "completed": return job.status === "completed";
    default: return typeOf(job) === f;
  }
}
function toast(msg, kind = "") {
  const el = document.createElement("div");
  el.className = `toast ${kind}`;
  el.textContent = msg;
  $("#toasts").appendChild(el);
  setTimeout(() => el.remove(), 4500);
}
async function call(cmd, args, okMsg) {
  try {
    const r = await invoke(cmd, args);
    if (okMsg) toast(okMsg, "ok");
    return r;
  } catch (e) {
    toast(String(e), "err");
    throw e;
  }
}

// ───────────── chizish ─────────────
function sortedJobs() {
  return [...state.jobs.values()].sort((a, b) => b.created_at - a.created_at);
}

function render() {
  if (!state.dirty) return;
  state.dirty = false;
  const jobs = sortedJobs();

  // hisoblagichlar
  for (const el of document.querySelectorAll("[data-count]")) {
    el.textContent = jobs.filter((j) => matches(j, el.dataset.count)).length;
  }
  const total = jobs.reduce((s, j) => s + (j.status === "downloading" ? j.speed_bps : 0), 0);
  $("#total-speed").textContent = `${fmtBytes(total)}/s`;

  // jadval
  const body = $("#jobs-body");
  const frag = document.createDocumentFragment();
  const visible = jobs.filter((j) => matches(j, state.filter));
  for (const job of visible) frag.appendChild(row(job));
  body.replaceChildren(frag);
  $("#empty").classList.toggle("hidden", visible.length > 0);

  renderDetails();
  updateButtons();
}

function row(job) {
  const tr = document.createElement("tr");
  tr.dataset.id = job.id;
  if (job.id === state.selected) tr.classList.add("selected");

  const name = document.createElement("td");
  const nc = document.createElement("div");
  nc.className = "name-cell";
  const ic = document.createElement("span");
  ic.textContent = ICONS[typeOf(job)];
  const nm = document.createElement("span");
  nm.textContent = displayName(job);
  nm.title = job.url;
  nc.append(ic, nm);
  name.appendChild(nc);

  const size = td(job.total ? fmtBytes(job.total) : job.status === "completed" ? fmtBytes(job.downloaded) : "—");

  const prog = document.createElement("td");
  const bar = document.createElement("div");
  bar.className = `bar ${job.status === "completed" ? "done" : job.status === "failed" ? "failed" : job.status === "paused" ? "paused" : ""}`;
  const fill = document.createElement("i");
  const p = percent(job);
  fill.style.width = `${p}%`;
  bar.appendChild(fill);
  const pct = document.createElement("div");
  pct.className = "pct";
  pct.textContent = job.total ? `${p.toFixed(1)}%  ·  ${fmtBytes(job.downloaded)}` : fmtBytes(job.downloaded);
  prog.append(bar, pct);

  const speed = td(job.status === "downloading" ? `${fmtBytes(job.speed_bps)}/s` : "—");
  const eta = td(fmtEta(job));
  const st = document.createElement("td");
  const badge = document.createElement("span");
  badge.className = `status st-${job.status}`;
  badge.textContent = STATUS_TEXT[job.status] || job.status;
  if (job.error) badge.title = job.error;
  st.appendChild(badge);

  tr.append(name, size, prog, speed, eta, st);
  return tr;
}
function td(text) {
  const el = document.createElement("td");
  el.textContent = text;
  return el;
}

function renderDetails() {
  const job = state.jobs.get(state.selected);
  $("#details").classList.toggle("hidden", !job);
  if (!job) return;
  $("#d-name").textContent = displayName(job);
  $("#d-url").textContent = job.url;
  $("#d-downloaded").textContent = job.total
    ? `${fmtBytes(job.downloaded)} / ${fmtBytes(job.total)} (${percent(job).toFixed(1)}%)`
    : fmtBytes(job.downloaded);
  $("#d-speed").textContent = job.status === "downloading" ? `${fmtBytes(job.speed_bps)}/s` : "—";
  const active = (job.segments || []).filter((s) => s.active).length;
  $("#d-conns").textContent = job.status === "downloading" ? `${active} faol / ${(job.segments || []).length} segment` : "—";
  $("#d-resumable").textContent = job.status === "queued" ? "—" : job.resumable ? "Ha" : "Yo'q";
  $("#d-path").textContent = job.saved_path || job.dest_dir;
  $("#d-error").textContent = job.error || "—";
  $("#d-open").disabled = job.status !== "completed";
  drawMap(job);
}

function drawMap(job) {
  const c = $("#d-map");
  const w = c.clientWidth;
  const dpr = window.devicePixelRatio || 1;
  c.width = Math.max(1, Math.floor(w * dpr));
  c.height = Math.floor(22 * dpr);
  const g = c.getContext("2d");
  g.scale(dpr, dpr);
  g.clearRect(0, 0, w, 22);
  const total = job.total || 0;
  if (job.status === "completed") {
    g.fillStyle = "#22c55e";
    g.fillRect(0, 0, w, 22);
    return;
  }
  if (!total || !job.segments || !job.segments.length) {
    g.fillStyle = "#3b82f6";
    g.fillRect(0, 0, (percent(job) / 100) * w, 22);
    return;
  }
  for (const s of job.segments) {
    const x = (s.start / total) * w;
    const done = ((s.cursor - s.start) / total) * w;
    const full = ((s.end - s.start + 1) / total) * w;
    g.fillStyle = "#10244a";
    g.fillRect(x, 0, full, 22);
    g.fillStyle = s.active ? "#22d3ee" : "#f59e0b";
    g.fillRect(x, 0, done, 22);
    g.fillStyle = "#071226";
    g.fillRect(x, 0, 1, 22);
  }
}

function updateButtons() {
  const job = state.jobs.get(state.selected);
  $("#btn-pause").disabled = !job || !["downloading", "queued"].includes(job.status);
  $("#btn-resume").disabled = !job || !["paused", "failed"].includes(job.status);
  $("#btn-remove").disabled = !job;
}

function loop() {
  render();
  requestAnimationFrame(loop);
}

// ───────────── obuna ─────────────
const LIC_STATE = {
  free: ["Bepul rejim", "BEPUL", ""],
  active: ["Faol ✓", "PRO", "active"],
  needs_online: ["Internetga ulanish kerak", "OFLAYN", "warn"],
  expired: ["Muddati tugagan", "TUGAGAN", "warn"],
  revoked: ["Bekor qilingan", "BEKOR", "warn"],
  invalid: ["Kalit yaroqsiz", "YAROQSIZ", "warn"],
};
function fmtDate(ts) {
  return ts ? new Date(ts * 1000).toLocaleDateString() : "umrbod";
}
function renderLicense(s) {
  if (!s) return;
  state.license = s;
  const [label, badge, cls] = LIC_STATE[s.state] || [s.state, s.state, ""];
  const b = $("#lic-badge");
  b.textContent = s.state === "active" ? (s.plan_name || badge).toUpperCase().slice(0, 14) : badge;
  b.className = `lic-badge ${cls}`;
  $("#lic-state").textContent = label;
  $("#lic-plan").textContent = s.plan_name;
  $("#lic-exp").textContent = s.offline && s.key_id
    ? fmtDate(s.license_expires)
    : !s.key_id || (!s.lease_expires && s.state !== "active") ? "—" : fmtDate(s.license_expires);
  const l = s.limits;
  $("#lic-limits").textContent = `${l.max_connections} ulanish · ${l.max_concurrent} parallel · brauzer ${l.browser_integration ? "✓" : "✗"}`;
  $("#lic-lease").textContent = s.offline ? "internet shart emas" : s.lease_expires ? `${fmtDate(s.lease_expires)} gacha` : "—";
  $("#lic-device").textContent = `${s.device_name} · ${s.device_id}`;
  $("#lic-code").textContent = s.device_code || "—";
  $("#lic-msg").textContent = s.message;
  $("#lic-deactivate").classList.toggle("hidden", !s.key_id);
  $("#lic-deactivate").textContent = s.offline ? "Kalitni olib tashlash" : "Qurilmani bo'shatish";
  $("#lic-refresh").classList.toggle("hidden", !s.key_id || s.offline);
  // Faqat oflayn yig'ilgan dasturda bot yo'q: tugma yashiriladi
  $("#lic-bot").classList.toggle("hidden", s.bot_available === false);
  renderBridge();
  $("#set-limits-note").textContent = s.state === "active"
    ? ""
    : `Bepul rejim: ko'pi bilan ${l.max_connections} ulanish va ${l.max_concurrent} parallel yuklash. Ko'proq imkoniyat uchun 🔑 Obuna.`;
}
// Brauzer ko'prigi: holat qatori, tugma va kengaytmani qo'shish ko'rsatmasi
function renderBridge() {
  const b = state.bridge;
  const l = state.license && state.license.limits;
  if (!b || !l) return;
  const allowed = !!l.browser_integration;
  const usable = b.supported && b.host_found;
  let text = "ulanmagan";
  if (!b.supported) text = "faqat Windows'da";
  else if (!b.host_found) text = "ko'prik fayli topilmadi";
  else if (b.installed) text = `ulangan ✓ (${b.browsers.join(", ")})`;
  $("#lic-bridge").textContent = text;
  const btn = $("#lic-bridge-btn");
  btn.disabled = !(allowed && usable);
  btn.title = !allowed ? "Obuna kerak: brauzer integratsiyasi obuna bilan ishlaydi" : usable ? "" : text;
  btn.textContent = b.installed ? "🌐 Qayta ulash" : "🌐 Brauzerni ulash";
  const hint = $("#lic-bridge-hint");
  hint.classList.toggle("hidden", !(allowed && usable));
  hint.textContent = b.extension_dir
    ? `Kengaytmani bir marta qo'shing: chrome://extensions (Edge: edge://extensions) → Dasturchi rejimi → Load unpacked → ${b.extension_dir}`
    : "Kengaytma papkasi (extension) dastur yonida topilmadi: uni dastur bilan birga bering va chrome://extensions → Load unpacked orqali qo'shing.";
}
async function licenseButton(btnEl, fn) {
  const old = btnEl.textContent;
  btnEl.disabled = true;
  btnEl.textContent = "⏳ …";
  try { await fn(); } catch { /* toast */ }
  btnEl.disabled = false;
  btnEl.textContent = old;
}

// ───────────── harakatlar ─────────────
function openAdd(url = "") {
  $("#add-url").value = url;
  $("#add-name").value = "";
  $("#add-dir").value = state.settings ? state.settings.download_dir : "";
  $("#dlg-add").showModal();
  if (!url && navigator.clipboard && navigator.clipboard.readText) {
    navigator.clipboard.readText().then((t) => {
      if (/^https?:\/\//i.test((t || "").trim()) && !$("#add-url").value) $("#add-url").value = t.trim();
    }).catch(() => {});
  }
  $("#add-url").focus();
}

async function togglePause() {
  const job = state.jobs.get(state.selected);
  if (!job) return;
  if (["downloading", "queued"].includes(job.status)) await call("pause_job", { id: job.id });
  else if (["paused", "failed"].includes(job.status)) await call("resume_job", { id: job.id });
}

function askRemove() {
  const job = state.jobs.get(state.selected);
  if (!job) return;
  $("#remove-text").textContent = `“${displayName(job)}” ro'yxatdan o'chirilsinmi?`;
  $("#remove-files").checked = false;
  $("#remove-files").parentElement.classList.toggle("hidden", job.status === "completed");
  $("#dlg-remove").showModal();
}

async function openSettings() {
  const s = await call("get_settings");
  state.settings = s;
  $("#set-dir").value = s.download_dir;
  $("#set-concurrent").value = s.max_concurrent;
  $("#set-connections").value = s.connections;
  $("#set-limit").value = s.speed_limit_kbps;
  $("#set-tray").checked = s.minimize_to_tray;
  const info = await invoke("app_info");
  $("#app-info").textContent = `Versiya ${info.version} · Ma'lumotlar: ${info.data_dir}`;
  $("#dlg-settings").showModal();
}

function bind() {
  $("#btn-add").onclick = () => openAdd();
  $("#btn-pause").onclick = togglePause;
  $("#btn-resume").onclick = togglePause;
  $("#btn-remove").onclick = askRemove;
  $("#btn-pause-all").onclick = () => call("pause_all");
  $("#btn-resume-all").onclick = () => call("resume_all");
  $("#btn-settings").onclick = openSettings;

  for (const b of document.querySelectorAll(".cat")) {
    b.onclick = () => {
      document.querySelectorAll(".cat").forEach((x) => x.classList.remove("active"));
      b.classList.add("active");
      state.filter = b.dataset.filter;
      state.dirty = true;
    };
  }

  $("#jobs-body").addEventListener("click", (e) => {
    const tr = e.target.closest("tr");
    if (!tr) return;
    state.selected = tr.dataset.id;
    state.dirty = true;
  });
  $("#jobs-body").addEventListener("dblclick", (e) => {
    const tr = e.target.closest("tr");
    const job = tr && state.jobs.get(tr.dataset.id);
    if (job && job.status === "completed") call("open_file", { id: job.id });
  });

  for (const btn of document.querySelectorAll("[data-close]")) {
    btn.onclick = () => btn.closest("dialog").close();
  }

  $("#add-browse").onclick = async () => {
    const d = await invoke("pick_folder");
    if (d) $("#add-dir").value = d;
  };
  $("#set-browse").onclick = async () => {
    const d = await invoke("pick_folder");
    if (d) $("#set-dir").value = d;
  };

  $("#form-add").addEventListener("submit", async (e) => {
    e.preventDefault();
    const url = $("#add-url").value.trim();
    if (!/^https?:\/\//i.test(url)) return toast("Faqat http/https manzillar", "err");
    try {
      const job = await call("add_download", {
        url,
        fileName: $("#add-name").value.trim() || null,
        destDir: $("#add-dir").value.trim() || null,
      }, "Yuklash qo'shildi");
      state.jobs.set(job.id, job);
      state.selected = job.id;
      state.dirty = true;
      $("#dlg-add").close();
    } catch { /* toast ko'rsatildi */ }
  });

  $("#form-settings").addEventListener("submit", async (e) => {
    e.preventDefault();
    try {
      state.settings = await call("save_settings", {
        settings: {
          download_dir: $("#set-dir").value.trim(),
          max_concurrent: Number($("#set-concurrent").value) || 3,
          connections: Number($("#set-connections").value) || 8,
          speed_limit_kbps: Number($("#set-limit").value) || 0,
          minimize_to_tray: $("#set-tray").checked,
        },
      }, "Sozlamalar saqlandi");
      $("#dlg-settings").close();
    } catch { /* toast */ }
  });

  $("#form-remove").addEventListener("submit", async (e) => {
    e.preventDefault();
    const id = state.selected;
    try {
      await call("remove_job", { id, deleteFiles: $("#remove-files").checked });
      state.jobs.delete(id);
      state.selected = null;
      state.dirty = true;
      $("#dlg-remove").close();
    } catch { /* toast */ }
  });

  $("#btn-license").onclick = async () => {
    try { state.bridge = await invoke("bridge_status"); } catch { state.bridge = null; }
    renderLicense(await invoke("license_status"));
    $("#lic-key").value = "";
    $("#dlg-license").showModal();
  };
  $("#lic-activate").onclick = () => licenseButton($("#lic-activate"), async () => {
    const key = $("#lic-key").value.trim();
    if (!key) return toast("Kalitni joylang", "err");
    renderLicense(await call("license_activate", { key }, "Obuna faollashtirildi 🎉"));
    $("#lic-key").value = "";
  });
  $("#lic-refresh").onclick = () => licenseButton($("#lic-refresh"), async () => {
    renderLicense(await call("license_refresh", {}, "Tekshirildi"));
  });
  $("#lic-deactivate").onclick = () => licenseButton($("#lic-deactivate"), async () => {
    renderLicense(await call("license_deactivate", {}, "Qurilma bo'shatildi"));
  });
  $("#lic-bot").onclick = () => call("open_bot");
  $("#lic-bridge-btn").onclick = async () => {
    const btn = $("#lic-bridge-btn");
    if (btn.disabled) return;
    btn.disabled = true;
    btn.textContent = "⏳ …";
    try { await call("bridge_install", {}, "Brauzer ulandi ✓"); } catch { /* toast ko'rsatildi */ }
    try { state.bridge = await invoke("bridge_status"); } catch { /* eski holat qoladi */ }
    renderBridge();
  };
  $("#lic-copy").onclick = async () => {
    const code = state.license && state.license.device_code;
    if (!code) return toast("Qurilma ID aniqlanmadi", "err");
    try {
      await navigator.clipboard.writeText(code);
    } catch {
      // clipboard API bo'lmasa: vaqtinchalik maydon orqali nusxalash
      const t = document.createElement("textarea");
      t.value = code;
      document.body.appendChild(t);
      t.select();
      document.execCommand("copy");
      t.remove();
    }
    toast(`Qurilma ID nusxalandi: ${code}`);
  };

  $("#d-open").onclick = () => state.selected && call("open_file", { id: state.selected });
  $("#d-folder").onclick = () => state.selected && call("open_folder", { id: state.selected });

  document.addEventListener("keydown", (e) => {
    if (document.querySelector("dialog[open]")) return;
    if (e.ctrlKey && e.key.toLowerCase() === "n") { e.preventDefault(); openAdd(); }
    else if (e.key === "Delete") askRemove();
    else if (e.key === " ") { e.preventDefault(); togglePause(); }
  });
  window.addEventListener("resize", () => (state.dirty = true));
}

async function init() {
  bind();
  try {
    state.settings = await invoke("get_settings");
    for (const j of await invoke("list_jobs")) state.jobs.set(j.id, j);
  } catch (e) {
    toast(`Yuklashda xato: ${e}`, "err");
  }

  await tauri.event.listen("job-event", (e) => {
    const ev = e.payload;
    if (ev.kind === "updated") {
      const prev = state.jobs.get(ev.job.id);
      state.jobs.set(ev.job.id, ev.job);
      if (prev && prev.status !== "completed" && ev.job.status === "completed") {
        toast(`✅ Tayyor: ${displayName(ev.job)}`, "ok");
      } else if (prev && prev.status !== "failed" && ev.job.status === "failed") {
        toast(`❌ ${displayName(ev.job)}: ${ev.job.error || "xato"}`, "err");
      }
    } else if (ev.kind === "removed") {
      state.jobs.delete(ev.job);
      if (state.selected === ev.job) state.selected = null;
    }
    state.dirty = true;
  });
  await tauri.event.listen("license-changed", (e) => renderLicense(e.payload));
  try { renderLicense(await invoke("license_status")); } catch { /* */ }
  await tauri.event.listen("browser-added", (e) => {
    toast(`Brauzerdan qo'shildi: ${displayName(e.payload)}`, "ok");
    state.selected = e.payload.id;
  });

  loop();
}

init();
