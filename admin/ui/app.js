// MJ Fast Get — oflayn admin panel (frontend).
// Faqat Tauri core API. Barcha matnlar textContent orqali (XSS himoyasi).
"use strict";

const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args);
const $ = (s) => document.querySelector(s);
const state = { customers: [], plans: [], keys: [], cards: [], contacts: [], editCard: null, editContact: null, page: "dash" };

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
  ({ dash: renderDash, customers: renderCustomers, keys: renderKeys, plans: renderPlans, orders: loadOrders, server: loadServer, settings: loadSettings }[p] || (() => {}))();
}
document.querySelectorAll(".nav").forEach((b) => (b.onclick = () => showPage(b.dataset.page)));
document.addEventListener("click", (e) => {
  const a = e.target.closest("[data-action]");
  if (!a) return;
  const act = a.dataset.action;
  if (act === "new-key") openGen();
  if (act === "new-devkey") openDevGen();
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
        btn("💻 Oflayn", "", () => openDevGen(c.id)),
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
function planCell(k) {
  if (!k.device_id) return k.plan_name;
  const c = el("span", k.plan_name);
  c.title = `Oflayn kalit · qurilma ${k.device_id}`;
  c.append(el("span", " 💻", "muted"));
  return c;
}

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
        k.device_id ? btn("💻 ID", "", () => copy(k.device_id, "Qurilma ID nusxalandi")) : btn(`💻 ${k.devices.length}`, "", () => openDevices(k)),
        k.revoked
          ? btn("Tiklash", "", () => setRevoked(k, false))
          : btn("Bekor", "danger", () => setRevoked(k, true))
      );
      return tr([el("span", k.key_id, "mono"), k.customer_name || (k.user_id ? `TG ${k.user_id}` : "—"), planCell(k), fmtDate(k.issued_at), fmtDate(k.expires_at), k.device_id ? el("span", k.device_id, "mono") : `${k.devices.length}/${k.max_devices}`, status, sync, a]);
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

// Mijoz dasturi va botda ko'rinadigan qisqa qurilma ID (xeshning boshi)
function shortDev(hash) {
  return (hash || "").slice(0, 12);
}

function openDevices(k) {
  $("#dev-head").textContent = `${k.key_id} — ${k.plan_name} — ${k.devices.length}/${k.max_devices} qurilma (ma'lumot oxirgi sinxronlashdan)`;
  $("#dev-body").replaceChildren(
    ...k.devices.map((d) =>
      tr([d.device_name, shortDev(d.device_hash), d.app_version, fmtDate(d.first_seen), fmtDate(d.last_seen),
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
  if (!k.devices.length) $("#dev-body").replaceChildren(tr(["Qurilma yo'q (yoki sinxronlanmagan)", "", "", "", "", ""]));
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
  fillSelect($("#gen-plan"), state.plans.filter((p) => p.binding !== "device"), (p) => `${p.name} — ${p.days ? p.days + " kun" : "umrbod"}, ${p.limits.max_devices} qurilma`, (p) => p.id);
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
// ───────── oflayn kalit (MJFG2) ─────────
// Qurilma ID tekshiruvi serverdagi `DeviceId::parse` bilan bir xil: CRC-8 (0x07).
function crc8(bytes) {
  let crc = 0;
  for (const b of bytes) {
    crc ^= b;
    for (let i = 0; i < 8; i++) crc = crc & 0x80 ? ((crc << 1) ^ 0x07) & 0xff : (crc << 1) & 0xff;
  }
  return crc;
}
function parseDeviceId(text) {
  let up = String(text).trim().toUpperCase();
  if (up.startsWith("MJ")) up = up.slice(2);
  const hex = up.replace(/[-\s_]/g, "").replace(/O/g, "0").replace(/[IL]/g, "1");
  if (!/^[0-9A-F]{18}$/.test(hex)) return null;
  const bytes = hex.match(/../g).map((h) => parseInt(h, 16));
  return crc8(bytes.slice(0, 8)) === bytes[8] ? hex : null;
}
function updateDevIdState() {
  const v = $("#dev-id").value.trim();
  const out = $("#dev-id-state");
  const ok = !!parseDeviceId(v);
  out.textContent = !v ? "\u00a0" : ok ? "✓ Qurilma ID to'g'ri" : "✗ ID noto'g'ri (xato yoki to'liq emas) — mijozdan qayta so'rang";
  out.style.color = !v ? "" : ok ? "var(--ok, #2e9e5b)" : "var(--bad, #d64545)";
  $("#dev-submit").disabled = !ok;
  return ok;
}
$("#dev-id").oninput = updateDevIdState;

function openDevGen(customerId) {
  if (!state.customers.length) {
    toast("Avval mijoz qo'shing", "err");
    return openCustomer();
  }
  const plans = state.plans.filter((p) => p.binding === "device");
  if (!plans.length) return toast("Oflayn tarif yo'q: Tariflar bo'limida Turi = Oflayn tarif qo'shing", "err");
  fillSelect($("#dev-customer"), state.customers, (c) => `${c.name}${c.telegram_id ? " · TG " + c.telegram_id : ""}`, (c) => c.id);
  fillSelect($("#dev-plan"), plans, (p) => `${p.name} — ${p.days ? p.days + " kun" : "umrbod"}${p.price ? ", " + p.price : ""}`, (p) => p.id);
  if (customerId) $("#dev-customer").value = customerId;
  $("#dev-id").value = "";
  $("#dev-note").value = "";
  updateDevIdState();
  $("#dlg-devgen").showModal();
}
$("#form-devgen").addEventListener("submit", async (e) => {
  e.preventDefault();
  if (!updateDevIdState()) return;
  try {
    const k = await call("generate_device_key", {
      customerId: Number($("#dev-customer").value),
      planId: Number($("#dev-plan").value),
      deviceId: $("#dev-id").value.trim(),
      note: $("#dev-note").value.trim(),
    });
    $("#dlg-devgen").close();
    $("#result-keys").value = k.key;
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
      return tr([p.id, el("span", p.code, "mono"), p.binding === "device" ? `${p.name} 💻 oflayn` : p.name, p.days ? `${p.days} kun` : "umrbod", p.price, p.limits.max_devices, p.limits.max_connections, p.limits.max_concurrent, p.limits.browser_integration ? "✓" : "—", p.active ? "✓" : "—", a]);
    })
  );
}
function syncPlanBinding() {
  const dev = $("#plan-binding").value === "device";
  // Oflayn kalit faqat bitta kompyuterga bog'lanadi.
  if (dev) $("#plan-devices").value = 1;
  $("#plan-devices").readOnly = dev;
}
$("#plan-binding").onchange = syncPlanBinding;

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
  $("#plan-binding").value = p && p.binding === "device" ? "device" : "online";
  $("#plan-binding").disabled = !!p; // turni keyin o'zgartirib bo'lmaydi: berilgan kalitlar buzilmasin
  syncPlanBinding();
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
        binding: $("#plan-binding").value,
      },
    }, "Tarif saqlandi");
    $("#dlg-plan").close();
    await reloadAll();
    renderPlans();
  } catch {}
});

// ───────── buyurtmalar ─────────
function orderStatus(o) {
  if (o.status === "approved") return ["Tasdiqlangan", "b-ok"];
  if (o.status === "rejected") return ["Rad etilgan", "b-bad"];
  return o.receipt_at ? ["Chek keldi — kutmoqda", "b-warn"] : ["Chek kutilmoqda", "b-muted"];
}
async function decideOrder(o, approve) {
  const who = o.username ? `${o.customer} (@${o.username})` : o.customer;
  const q = approve
    ? `#${o.id}: ${who} — ${o.plan_name} (${o.price}). Chekni ko'rdingizmi? Tasdiqlansa kalit yaratilib mijozga yuboriladi.`
    : `#${o.id}: ${who} buyurtmasi rad etilsinmi? Mijozga xabar boradi.`;
  if (!(await ask(q))) return;
  try {
    await call("decide_order", { id: o.id, approve }, approve ? "Tasdiqlandi, kalit yaratildi" : "Rad etildi");
  } catch {}
  loadOrders();
}
async function loadOrders() {
  let list;
  try {
    list = await invoke("list_orders");
  } catch (e) {
    $("#orders-body").replaceChildren();
    $("#orders-empty").textContent = String(e);
    $("#orders-empty").classList.remove("hidden");
    return;
  }
  $("#orders-empty").textContent = "Buyurtma yo'q.";
  $("#orders-empty").classList.toggle("hidden", list.length > 0);
  $("#orders-body").replaceChildren(
    ...list.map((o) => {
      const [label, cls] = orderStatus(o);
      const actions = el("span");
      if (o.status === "pending") {
        const ok = btn("✅ Tasdiqlash", "", () => decideOrder(o, true));
        if (!o.receipt_at) {
          ok.disabled = true;
          ok.title = "Mijoz chek yubormaguncha tasdiqlab bo'lmaydi";
        }
        actions.append(ok, " ", btn("❌ Rad", "danger", () => decideOrder(o, false)));
      } else if (o.key_id) {
        actions.append(btn("Kalit", "", () => copy(o.key_id, "Key ID nusxalandi")));
      }
      return tr([
        o.id, o.customer, o.username ? `${o.tg_id} (@${o.username})` : o.tg_id,
        o.plan_name, o.price, fmtDate(o.created_at),
        o.receipt_at ? `🧾 ${fmtDate(o.receipt_at)}` : "—",
        el("span", label, `badge ${cls}`), actions,
      ]);
    })
  );
}
$("#btn-orders-refresh").onclick = loadOrders;

// ───────── bot sozlamalari ─────────
function parseIds(text) {
  const parts = text.split(/[\s,;]+/).filter(Boolean);
  const ids = parts.map(Number);
  if (ids.some((n) => !Number.isSafeInteger(n) || n <= 0)) throw new Error("Telegram ID faqat musbat raqam bo'lishi kerak");
  return ids;
}
function fmtCard(n) {
  return (n || "").replace(/(\d{4})(?=\d)/g, "$1 ");
}
function fmtPhone(p) {
  const m = /^\+998(\d{2})(\d{3})(\d{2})(\d{2})$/.exec(p || "");
  return m ? `+998 ${m[1]} ${m[2]} ${m[3]} ${m[4]}` : p;
}
function visibleToggle(active, onchange) {
  const chk = document.createElement("input");
  chk.type = "checkbox";
  chk.checked = active;
  chk.onchange = () => onchange(chk.checked);
  return chk;
}

// Qo'shish / tahrirlash / o'chirish / ko'rinishni o'zgartirish serverga darhol yoziladi.
// Server dagi hozirgi qiymatlar olinib, faqat o'zgargan ro'yxat almashtiriladi
// (izoh va adminlar maydonlariga tegmaydi).
async function saveBot(patch, okMsg) {
  try {
    const s = await call("bot_settings");
    const r = await call(
      "save_bot_settings",
      { paymentInfo: s.payment_info, adminIds: s.admin_ids, cards: s.cards, contacts: s.contacts, ...patch },
      okMsg
    );
    state.cards = r.cards;
    state.contacts = r.contacts;
    renderCards();
    renderContacts();
    return true;
  } catch {
    renderCards();
    renderContacts();
    return false;
  }
}

// ── kartalar ──
function renderCards() {
  $("#cards-empty").classList.toggle("hidden", state.cards.length > 0);
  $("#cards-body").replaceChildren(
    ...state.cards.map((c) => {
      const actions = el("span");
      actions.append(
        btn("Tahrirlash", "", () => editCard(c)),
        " ",
        btn("O'chirish", "danger", async () => {
          if (!(await ask(`Karta ${fmtCard(c.number)} o'chirilsinmi?`))) return;
          if (state.editCard === c.id) resetCardForm();
          saveBot({ cards: state.cards.filter((x) => x.id !== c.id) }, "Karta o'chirildi");
        })
      );
      return tr([
        c.id, c.label || "Karta", fmtCard(c.number), c.holder,
        visibleToggle(c.active, (on) =>
          saveBot({ cards: state.cards.map((x) => (x.id === c.id ? { ...x, active: on } : x)) }, on ? "Karta mijozlarga ko'rinadi" : "Karta yashirildi")
        ),
        actions,
      ]);
    })
  );
}
function resetCardForm() {
  state.editCard = null;
  $("#card-number").value = $("#card-holder").value = $("#card-label").value = "";
  $("#card-submit").textContent = "＋ Karta qo'shish";
  $("#card-cancel").classList.add("hidden");
}
function editCard(c) {
  state.editCard = c.id;
  $("#card-number").value = fmtCard(c.number);
  $("#card-holder").value = c.holder;
  $("#card-label").value = c.label;
  $("#card-submit").textContent = `💾 Karta #${c.id} ni saqlash`;
  $("#card-cancel").classList.remove("hidden");
  $("#card-number").focus();
}
$("#card-cancel").onclick = resetCardForm;
$("#form-card").addEventListener("submit", async (e) => {
  e.preventDefault();
  const fields = { number: $("#card-number").value, holder: $("#card-holder").value.trim(), label: $("#card-label").value.trim() };
  if (!fields.holder) return toast("Karta egasini kiriting", "err");
  const editing = state.editCard;
  const cards = editing
    ? state.cards.map((x) => (x.id === editing ? { ...x, ...fields } : x))
    : [...state.cards, { id: 0, active: true, ...fields }];
  if (await saveBot({ cards }, editing ? "Karta yangilandi" : "Karta qo'shildi")) resetCardForm();
});

// ── aloqa ──
function renderContacts() {
  $("#contacts-empty").classList.toggle("hidden", state.contacts.length > 0);
  $("#contacts-body").replaceChildren(
    ...state.contacts.map((c) => {
      const actions = el("span");
      actions.append(
        btn("Tahrirlash", "", () => editContact(c)),
        " ",
        btn("O'chirish", "danger", async () => {
          if (!(await ask(`Aloqa ${c.value} o'chirilsinmi?`))) return;
          if (state.editContact === c.id) resetContactForm();
          saveBot({ contacts: state.contacts.filter((x) => x.id !== c.id) }, "Aloqa o'chirildi");
        })
      );
      return tr([
        c.id, c.label || "—", c.kind === "phone" ? "📞 Telefon" : "✈️ Telegram",
        c.kind === "phone" ? fmtPhone(c.value) : c.value,
        visibleToggle(c.active, (on) =>
          saveBot({ contacts: state.contacts.map((x) => (x.id === c.id ? { ...x, active: on } : x)) }, on ? "Aloqa mijozlarga ko'rinadi" : "Aloqa yashirildi")
        ),
        actions,
      ]);
    })
  );
}
function resetContactForm() {
  state.editContact = null;
  $("#contact-value").value = $("#contact-label").value = "";
  $("#contact-submit").textContent = "＋ Aloqa qo'shish";
  $("#contact-cancel").classList.add("hidden");
}
function editContact(c) {
  state.editContact = c.id;
  $("#contact-value").value = c.kind === "phone" ? fmtPhone(c.value) : c.value;
  $("#contact-label").value = c.label;
  $("#contact-submit").textContent = `💾 Aloqa #${c.id} ni saqlash`;
  $("#contact-cancel").classList.remove("hidden");
  $("#contact-value").focus();
}
$("#contact-cancel").onclick = resetContactForm;
$("#form-contact").addEventListener("submit", async (e) => {
  e.preventDefault();
  const fields = { value: $("#contact-value").value.trim(), label: $("#contact-label").value.trim() };
  if (!fields.value) return toast("Telegram havola yoki telefon raqamini kiriting", "err");
  const editing = state.editContact;
  const contacts = editing
    ? state.contacts.map((x) => (x.id === editing ? { ...x, ...fields } : x))
    : [...state.contacts, { id: 0, kind: "", active: true, ...fields }];
  if (await saveBot({ contacts }, editing ? "Aloqa yangilandi" : "Aloqa qo'shildi")) resetContactForm();
});
async function loadBotSettings() {
  try {
    const s = await invoke("bot_settings");
    state.cards = s.cards || [];
    state.contacts = s.contacts || [];
    renderCards();
    renderContacts();
    $("#bot-pay").value = s.payment_info;
    $("#bot-admins").value = s.admin_ids.join(", ");
    $("#bot-env-admins").textContent = s.env_admin_ids.length
      ? `Serverning .env faylidagi adminlar (bu yerda o'chirib bo'lmaydi): ${s.env_admin_ids.join(", ")}`
      : "";
  } catch (e) {
    $("#bot-env-admins").textContent = `Bot sozlamalarini olib bo'lmadi: ${e}`;
  }
}
$("#btn-bot-load").onclick = loadBotSettings;
$("#form-bot").addEventListener("submit", async (e) => {
  e.preventDefault();
  try {
    const ids = parseIds($("#bot-admins").value);
    await call("save_bot_settings", { paymentInfo: $("#bot-pay").value, adminIds: ids, cards: state.cards, contacts: state.contacts }, "Botga saqlandi");
    loadBotSettings();
  } catch (err) {
    if (err instanceof Error) toast(err.message, "err");
  }
});

// ───────── server ─────────
// ───────── bot: token + ishga tushirish ─────────
function renderBotState(b) {
  const out = $("#bot-state");
  out.replaceChildren();
  const badge = el("span", b.running ? "ISHLAYAPTI" : "TO'XTAGAN", `badge ${b.running ? "b-ok" : "b-muted"}`);
  out.append(badge);
  if (b.running) out.append(` @${b.username} · manba: ${b.source === "env" ? "server muhiti (.env)" : "panel"}`);
  else if (!b.has_saved_token && !b.has_env_token) out.append(" token kiritilmagan");
  else out.append(" token saqlangan, bot yoqilmagan");
  if (b.last_error) out.append(el("div", `⚠ ${b.last_error}`, "small"));
  $("#bot-stop").disabled = !b.running;
  $("#bot-forget").disabled = !b.has_saved_token;
}
async function loadBotState() {
  try {
    renderBotState(await invoke("bot_status"));
  } catch (e) {
    $("#bot-state").textContent = `Holatni olib bo'lmadi: ${e}`;
  }
}
$("#form-bot-token").addEventListener("submit", async (e) => {
  e.preventDefault();
  const token = $("#bot-token").value.trim();
  const b = $("#bot-save");
  b.disabled = true;
  try {
    // Token bo'sh bo'lsa — serverda saqlangan token bilan yoqiladi.
    const st = await call("bot_start", { token: token || null }, token ? "Saqlandi, bot ishga tushdi ✓" : "Bot ishga tushdi ✓");
    $("#bot-token").value = ""; // token ekranda qolmasin
    renderBotState(st);
  } catch {
    loadBotState();
  } finally {
    b.disabled = false;
  }
});
$("#bot-stop").onclick = async () => {
  try { renderBotState(await call("bot_stop", {}, "Bot to'xtatildi")); } catch {}
};
$("#bot-forget").onclick = async () => {
  if (!(await ask("Serverdagi saqlangan bot tokeni o'chirilsin va bot to'xtatilsinmi?"))) return;
  try { renderBotState(await call("bot_forget", {}, "Token o'chirildi")); } catch {}
};

async function loadServer() {
  loadBotState();
  loadBotSettings();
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
