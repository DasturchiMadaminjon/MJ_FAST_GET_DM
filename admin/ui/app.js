// MJ Fast Get — oflayn admin panel (frontend).
// Faqat Tauri core API. Barcha matnlar textContent orqali (XSS himoyasi).
"use strict";

const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args);
const $ = (s) => document.querySelector(s);
const state = { customers: [], plans: [], keys: [], page: "dash" };

// ───────── yordamchilar ─────────
function toast(msg, kind = "") {
  const el = document.createElement("div");
  el.className = `toast ${kind}`;
  el.textContent = msg;
  $("#toasts").appendChild(el);
  setTimeout(() => el.remove(), 5000);
}
async function call(cmd, args, ok) {
  try {
    const r = await invoke(cmd, args);
    if (ok) toast(ok, "ok");
    return r;
  } catch (e) {
    toast(String(e), "err");
    throw e;
  }
}
function fmtDate(ts) {
  if (!ts) return "umrbod";
  const d = new Date(ts * 1000);
  return d.toLocaleDateString("uz-UZ", { year: "numeric", month: "2-digit", day: "2-digit" });
}
function el(tag, text, cls) {
  const e = document.createElement(tag);
  if (text !== undefined && text !== null) e.textContent = text;
  if (cls) e.className = cls;
  return e;
}
function btn(text, cls, onclick) {
  const b = el("button", text, `btn small ${cls || ""}`);
  b.type = "button";
  b.onclick = onclick;
  return b;
}
function tr(cells) {
  const row = document.createElement("tr");
  for (const c of cells) {
    const td = document.createElement("td");
    if (c instanceof Node) td.appendChild(c);
    else td.textContent = c ?? "";
    row.appendChild(td);
  }
  return row;
}
function keyStatus(k) {
  const now = Date.now() / 1000;
  if (k.revoked) return ["Bekor", "b-bad"];
  if (k.expires_at && k.expires_at <= now) return ["Tugagan", "b-warn"];
  return ["Faol", "b-ok"];
}
async function copy(text, msg = "Nusxalandi") {
  try {
    await navigator.clipboard.writeText(text);
    toast(msg, "ok");
  } catch {
    toast("Nusxalab bo'lmadi", "err");
  }
}

// Brauzerning confirm()/prompt() o'rniga (barcha platformalarda bir xil ishlaydi)
function ask(text, withInput = false, def = "") {
  return new Promise((resolve) => {
    const d = $("#dlg-ask");
    $("#ask-text").textContent = text;
    $("#ask-input").classList.toggle("hidden", !withInput);
    $("#ask-input").value = def;
    const done = (v) => { d.close(); $("#form-ask").onsubmit = null; $("#ask-cancel").onclick = null; resolve(v); };
    $("#form-ask").onsubmit = (e) => { e.preventDefault(); done(withInput ? $("#ask-input").value : true); };
    $("#ask-cancel").onclick = () => done(withInput ? null : false);
    d.oncancel = () => done(withInput ? null : false);
    d.showModal();
    if (withInput) $("#ask-input").focus();
  });
}

// ───────── qulf ─────────
async function refreshLock() {
  const s = await invoke("vault_status");
  $("#form-init").classList.toggle("hidden", s.initialized);
  $("#form-unlock").classList.toggle("hidden", !s.initialized);
  $("#lock-sub").textContent = s.initialized ? "Davom etish uchun master parolni kiriting" : "Birinchi sozlash";
  if (s.unlocked) return enterApp();
  $("#lock").classList.remove("hidden");
  $("#app").classList.add("hidden");
  (s.initialized ? $("#unlock-pass") : $("#init-pass")).focus();
}

$("#form-init").addEventListener("submit", async (e) => {
  e.preventDefault();
  const p = $("#init-pass").value;
  if (p !== $("#init-pass2").value) return toast("Parollar mos emas", "err");
  try {
    await call("vault_init", { password: p }, "Imzolash kaliti yaratildi");
    $("#init-pass").value = $("#init-pass2").value = "";
    await enterApp();
    showPage("settings");
  } catch {}
});
$("#form-unlock").addEventListener("submit", async (e) => {
  e.preventDefault();
  try {
    await call("vault_unlock", { password: $("#unlock-pass").value });
    $("#unlock-pass").value = "";
    enterApp();
  } catch {}
});
$("#btn-lock").onclick = async () => {
  await invoke("vault_lock");
  state.customers = state.keys = [];
  refreshLock();
};

async function enterApp() {
  $("#lock").classList.add("hidden");
  $("#app").classList.remove("hidden");
  await reloadAll();
  showPage(state.page);
}

// ───────── navigatsiya ─────────
function showPage(p) {
  state.page = p;
  document.querySelectorAll(".page").forEach((s) => s.classList.toggle("hidden", s.id !== `page-${p}`));
  document.querySelectorAll(".nav").forEach((b) => b.classList.toggle("active", b.dataset.page === p));
  ({ dash: renderDash, customers: renderCustomers, keys: renderKeys, plans: renderPlans, server: loadServer, settings: loadSettings }[p] || (() => {}))();
}
document.querySelectorAll(".nav").forEach((b) => (b.onclick = () => showPage(b.dataset.page)));
document.addEventListener("click", (e) => {
  const a = e.target.closest("[data-action]");
  if (!a) return;
  const act = a.dataset.action;
  if (act === "new-key") openGen();
  if (act === "new-customer") openCustomer();
  if (act === "new-plan") openPlan();
  if (act === "goto-server") showPage("server");
});
document.querySelectorAll("[data-close]").forEach((b) => (b.onclick = () => b.closest("dialog").close()));

async function reloadAll() {
  [state.customers, state.plans, state.keys] = await Promise.all([
    invoke("list_customers"),
    invoke("list_plans"),
    invoke("list_keys", { customerId: null }),
  ]);
  const sel = $("#key-filter-customer");
  const cur = sel.value;
  sel.replaceChildren(el("option", "Barcha mijozlar"));
  sel.firstChild.value = "";
  for (const c of state.customers) {
    const o = el("option", c.name);
    o.value = c.id;
    sel.appendChild(o);
  }
  sel.value = cur;
  updateSyncInfo();
}

async function updateSyncInfo() {
  try {
    const s = await invoke("server_settings");
    $("#sync-info").textContent = s.last_sync ? `Oxirgi sinxron: ${new Date(s.last_sync * 1000).toLocaleString()}` : "Hali sinxronlanmagan";
  } catch {}
}

// ───────── boshqaruv ─────────
async function renderDash() {
  const d = await invoke("dashboard");
  const cards = [
    ["Mijozlar", d.customers, ""],
    ["Faol kalitlar", d.keys_active, "ok"],
    ["Muddati tugagan", d.keys_expired, "warn"],
    ["Bekor qilingan", d.keys_revoked, "bad"],
    ["Jami kalitlar", d.keys_total, ""],
    ["Qurilmalar", d.devices, ""],
    ["Sinxronlanmagan", d.unsynced, d.unsynced ? "warn" : ""],
    ["Server", d.server_url ? "ulangan" : "yo'q", d.server_url ? "ok" : "warn"],
  ];
  $("#dash-cards").replaceChildren(
    ...cards.map(([l, v, cls]) => {
      const c = el("div", null, `card ${cls}`);
      c.append(el("div", String(v), "v"), el("div", l, "l"));
      return c;
    })
  );
}

// ───────── mijozlar ─────────
function renderCustomers() {
  const q = $("#cust-search").value.toLowerCase();
  const rows = state.customers
    .filter((c) => !q || [c.name, c.phone, String(c.telegram_id ?? ""), c.note].some((v) => (v || "").toLowerCase().includes(q)))
    .map((c) => {
      const a = el("div", null, "actions");
      a.append(
        btn("🔑 Kalit", "", () => openGen(c.id)),
        btn("Kalitlari", "", () => { $("#key-filter-customer").value = c.id; showPage("keys"); }),
        btn("✎", "", () => openCustomer(c)),
        btn("✕", "danger", async () => {
          if (!(await ask(`"${c.name}" o'chirilsinmi?`))) return;
          try { await call("delete_customer", { id: c.id }, "O'chirildi"); await reloadAll(); renderCustomers(); } catch {}
        })
      );
      return tr([c.id, c.name, c.phone, c.telegram_id ?? "—", c.key_count, c.note, a]);
    });
  $("#cust-body").replaceChildren(...rows);
}
$("#cust-search").oninput = renderCustomers;

function openCustomer(c) {
  $("#cust-title").textContent = c ? "Mijozni tahrirlash" : "Yangi mijoz";
  $("#cust-id").value = c ? c.id : 0;
  $("#cust-name").value = c ? c.name : "";
  $("#cust-phone").value = c ? c.phone : "";
  $("#cust-tg").value = c && c.telegram_id ? c.telegram_id : "";
  $("#cust-note").value = c ? c.note : "";
  $("#dlg-customer").showModal();
}
$("#form-customer").addEventListener("submit", async (e) => {
  e.preventDefault();
  const tg = $("#cust-tg").value.trim();
  if (tg && !/^\d{3,15}$/.test(tg)) return toast("Telegram ID faqat raqam", "err");
  try {
    await call("save_customer", {
      customer: {
        id: Number($("#cust-id").value) || 0,
        name: $("#cust-name").value.trim(),
        phone: $("#cust-phone").value.trim(),
        telegram_id: tg ? Number(tg) : null,
        note: $("#cust-note").value.trim(),
      },
    }, "Saqlandi");
    $("#dlg-customer").close();
    await reloadAll();
    showPage(state.page);
  } catch {}
});

// ───────── kalitlar ─────────
function renderKeys() {
  const cust = $("#key-filter-customer").value;
  const st = $("#key-filter-status").value;
  const q = $("#key-search").value.toLowerCase();
  const now = Date.now() / 1000;
  const rows = state.keys
    .filter((k) => !cust || String(k.customer_id) === cust)
    .filter((k) => {
      if (!st) return true;
      if (st === "revoked") return k.revoked;
      if (st === "expired") return !k.revoked && k.expires_at && k.expires_at <= now;
      if (st === "active") return !k.revoked && (!k.expires_at || k.expires_at > now);
      if (st === "unsynced") return !k.synced || k.dirty;
      return true;
    })
    .filter((k) => !q || k.key_id.includes(q) || (k.note || "").toLowerCase().includes(q) || (k.customer_name || "").toLowerCase().includes(q))
    .map((k) => {
      const [stText, stCls] = keyStatus(k);
      const status = el("span", stText, `badge ${stCls}`);
      if (k.revoke_reason) status.title = k.revoke_reason;
      const sync = el("span", !k.synced ? "⬆ yuborilmagan" : k.dirty ? "⬆ o'zgargan" : k.issuer === "server" ? "🤖 bot/server" : "✓", `badge ${!k.synced || k.dirty ? "b-warn" : "b-muted"}`);
      const a = el("div", null, "actions");
      a.append(
        btn("📋", "", () => copy(k.key, "Kalit nusxalandi")),
        btn(`💻 ${k.devices.length}`, "", () => openDevices(k)),
        k.revoked
          ? btn("Tiklash", "", () => setRevoked(k, false))
          : btn("Bekor", "danger", () => setRevoked(k, true))
      );
      return tr([el("span", k.key_id, "mono"), k.customer_name || (k.user_id ? `TG ${k.user_id}` : "—"), k.plan_name, fmtDate(k.issued_at), fmtDate(k.expires_at), `${k.devices.length}/${k.max_devices}`, status, sync, a]);
    });
  $("#keys-body").replaceChildren(...rows);
}
["#key-filter-customer", "#key-filter-status"].forEach((s) => ($(s).onchange = renderKeys));
$("#key-search").oninput = renderKeys;

async function setRevoked(k, revoked) {
  let reason = "";
  if (revoked) {
    reason = await ask(`${k.key_id} bekor qilinsinmi? Sababini yozing:`, true);
    if (reason === null) return;
  }
  try {
    await call("set_revoked", { keyId: k.key_id, revoked, reason }, revoked ? "Bekor qilindi (sinxronlashda serverga yuboriladi)" : "Tiklandi");
    await reloadAll();
    renderKeys();
  } catch {}
}

function openDevices(k) {
  $("#dev-head").textContent = `${k.key_id} — ${k.plan_name} — ${k.devices.length}/${k.max_devices} qurilma (ma'lumot oxirgi sinxronlashdan)`;
  $("#dev-body").replaceChildren(
    ...k.devices.map((d) =>
      tr([d.device_name, d.app_version, fmtDate(d.first_seen), fmtDate(d.last_seen),
        btn("Bo'shatish", "danger", async () => {
          if (!(await ask("Qurilma kalitdan ajratilsinmi? (serverga ulanish kerak)"))) return;
          try {
            await call("remove_device", { keyId: k.key_id, deviceHash: d.device_hash }, "Qurilma bo'shatildi");
            await reloadAll();
            $("#dlg-devices").close();
            renderKeys();
          } catch {}
        })])
    )
  );
  if (!k.devices.length) $("#dev-body").replaceChildren(tr(["Qurilma yo'q (yoki sinxronlanmagan)", "", "", "", ""]));
  $("#dlg-devices").showModal();
}

function fillSelect(sel, items, label, value) {
  sel.replaceChildren(...items.map((i) => { const o = el("option", label(i)); o.value = value(i); return o; }));
}

function openGen(customerId) {
  if (!state.customers.length) {
    toast("Avval mijoz qo'shing", "err");
    return openCustomer();
  }
  fillSelect($("#gen-customer"), state.customers, (c) => `${c.name}${c.telegram_id ? " · TG " + c.telegram_id : ""}`, (c) => c.id);
  fillSelect($("#gen-plan"), state.plans, (p) => `${p.name} — ${p.days ? p.days + " kun" : "umrbod"}, ${p.limits.max_devices} qurilma`, (p) => p.id);
  if (customerId) $("#gen-customer").value = customerId;
  $("#gen-days").value = "";
  $("#gen-count").value = 1;
  $("#gen-note").value = "";
  $("#dlg-gen").showModal();
}
$("#form-gen").addEventListener("submit", async (e) => {
  e.preventDefault();
  const days = $("#gen-days").value.trim();
  try {
    const keys = await call("generate_keys", {
      customerId: Number($("#gen-customer").value),
      planId: Number($("#gen-plan").value),
      days: days === "" ? null : Number(days),
      count: Number($("#gen-count").value) || 1,
      note: $("#gen-note").value.trim(),
    });
    $("#dlg-gen").close();
    $("#result-keys").value = keys.map((k) => k.key).join("\n\n");
    $("#dlg-result").showModal();
    await reloadAll();
    showPage(state.page);
  } catch {}
});
$("#btn-copy-result").onclick = () => copy($("#result-keys").value, "Kalitlar nusxalandi");

// ───────── tariflar ─────────
function renderPlans() {
  $("#plans-body").replaceChildren(
    ...state.plans.map((p) => {
      const a = el("div", null, "actions");
      a.append(
        btn("✎", "", () => openPlan(p)),
        btn("✕", "danger", async () => {
          if (!(await ask(`"${p.name}" tarifi o'chirilsinmi? (berilgan kalitlar ishlashda davom etadi)`))) return;
          try { await call("delete_plan", { id: p.id }, "O'chirildi"); await reloadAll(); renderPlans(); } catch {}
        })
      );
      return tr([p.id, el("span", p.code, "mono"), p.name, p.days ? `${p.days} kun` : "umrbod", p.price, p.limits.max_devices, p.limits.max_connections, p.limits.max_concurrent, p.limits.browser_integration ? "✓" : "—", p.active ? "✓" : "—", a]);
    })
  );
}
function openPlan(p) {
  const next = Math.max(0, ...state.plans.map((x) => x.id)) + 1;
  $("#plan-id").value = p ? p.id : next;
  $("#plan-id").readOnly = !!p;
  $("#plan-code").value = p ? p.code : "";
  $("#plan-days").value = p ? p.days : 30;
  $("#plan-name").value = p ? p.name : "";
  $("#plan-price").value = p ? p.price : "";
  $("#plan-devices").value = p ? p.limits.max_devices : 1;
  $("#plan-conns").value = p ? p.limits.max_connections : 16;
  $("#plan-conc").value = p ? p.limits.max_concurrent : 5;
  $("#plan-browser").checked = p ? p.limits.browser_integration : true;
  $("#plan-active").checked = p ? p.active : true;
  $("#dlg-plan").showModal();
}
$("#form-plan").addEventListener("submit", async (e) => {
  e.preventDefault();
  try {
    await call("save_plan", {
      plan: {
        id: Number($("#plan-id").value),
        code: $("#plan-code").value.trim(),
        name: $("#plan-name").value.trim(),
        days: Number($("#plan-days").value),
        price: $("#plan-price").value.trim(),
        limits: {
          max_devices: Number($("#plan-devices").value),
          max_connections: Number($("#plan-conns").value),
          max_concurrent: Number($("#plan-conc").value),
          browser_integration: $("#plan-browser").checked,
        },
        active: $("#plan-active").checked,
      },
    }, "Tarif saqlandi");
    $("#dlg-plan").close();
    await reloadAll();
    renderPlans();
  } catch {}
});

// ───────── server ─────────
async function loadServer() {
  const s = await invoke("server_settings");
  $("#srv-url").value = s.url;
  $("#srv-token").placeholder = s.has_token ? "•••••• (saqlangan) — o'zgartirmaslik uchun bo'sh qoldiring" : "MJFG_ADMIN_TOKEN qiymati";
}
$("#form-server").addEventListener("submit", async (e) => {
  e.preventDefault();
  try {
    await call("save_server_settings", { url: $("#srv-url").value.trim(), token: $("#srv-token").value || null }, "Saqlandi");
    $("#srv-token").value = "";
    loadServer();
  } catch {}
});
$("#btn-test").onclick = async () => {
  try {
    const s = await call("test_server", {}, "Server javob berdi ✓");
    $("#srv-out").textContent = JSON.stringify(s, null, 2);
  } catch (e) {
    $("#srv-out").textContent = String(e);
  }
};
$("#btn-sync").onclick = async () => {
  const b = $("#btn-sync");
  b.disabled = true;
  b.textContent = "⟳ Sinxronlanmoqda…";
  try {
    const r = await call("sync_now");
    toast(`Sinxron: ${r.pushed} ta yuborildi, ${r.revocations} ta bekor/tiklash, ${r.pulled} ta yangilandi`, "ok");
    if (r.errors.length) toast(`Xatolar: ${r.errors.slice(0, 3).join("; ")}`, "err");
    $("#srv-out").textContent = JSON.stringify(r, null, 2);
    await reloadAll();
    showPage(state.page);
  } catch {}
  b.disabled = false;
  b.textContent = "⟳ Sinxronlash";
};

// ───────── sozlamalar ─────────
async function loadSettings() {
  $("#env-line").textContent = await invoke("issuer_env_line");
}
$("#btn-copy-env").onclick = () => copy($("#env-line").textContent);
$("#form-pass").addEventListener("submit", async (e) => {
  e.preventDefault();
  try {
    await call("change_password", { old: $("#pass-old").value, new: $("#pass-new").value }, "Parol o'zgartirildi");
    $("#pass-old").value = $("#pass-new").value = "";
  } catch {}
});
$("#btn-export").onclick = async () => { try { if (await call("export_csv")) toast("CSV saqlandi", "ok"); } catch {} };
$("#btn-backup").onclick = async () => { try { if (await call("backup_db")) toast("Zaxira nusxa saqlandi", "ok"); } catch {} };

refreshLock();
