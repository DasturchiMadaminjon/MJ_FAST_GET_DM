// MJ Fast Get DM — brauzer kengaytmasi (Manifest V3, Chrome/Edge).
//
// Vazifa: brauzer boshlagan yuklashni ushlab, native host orqali dasturga
// uzatish. Dastur javob bermasa — yuklash brauzerning o'ziga qaytariladi,
// foydalanuvchi hech narsa yo'qotmaydi.
"use strict";

const HOST = "uz.mjfastget.dm";

const DEFAULTS = {
  enabled: true,
  minSizeMB: 2,
  extensions: [
    "zip", "rar", "7z", "tar", "gz", "xz", "bz2", "iso", "exe", "msi", "apk", "dmg", "deb", "rpm",
    "mp4", "mkv", "avi", "mov", "webm", "flv", "wmv", "m4v", "mp3", "flac", "wav", "aac", "m4a", "ogg",
    "pdf", "epub", "djvu", "torrent", "bin", "img",
  ],
};

// O'zimiz qayta boshlagan yuklashlar (cheksiz siklni oldini olish)
const bypass = new Set();

async function getSettings() {
  const s = await chrome.storage.sync.get(DEFAULTS);
  return { ...DEFAULTS, ...s };
}

function extOf(url, filename) {
  const name = (filename || "").split(/[\\/]/).pop() || (() => {
    try { return decodeURIComponent(new URL(url).pathname.split("/").pop() || ""); } catch { return ""; }
  })();
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot + 1).toLowerCase() : "";
}

async function cookieHeader(url) {
  try {
    const list = await chrome.cookies.getAll({ url });
    return list.map((c) => `${c.name}=${c.value}`).join("; ") || null;
  } catch {
    return null;
  }
}

async function sendToApp(url, referrer, fileName) {
  const msg = {
    cmd: "add",
    url,
    referrer: referrer || null,
    file_name: fileName || null,
    cookies: await cookieHeader(url),
    user_agent: navigator.userAgent,
  };
  try {
    const resp = await chrome.runtime.sendNativeMessage(HOST, msg);
    return !!(resp && resp.ok);
  } catch (e) {
    console.warn("[MJFG] native host xatosi:", e);
    return false;
  }
}

async function flagError() {
  await chrome.action.setBadgeBackgroundColor({ color: "#ef4444" });
  await chrome.action.setBadgeText({ text: "!" });
  setTimeout(() => chrome.action.setBadgeText({ text: "" }), 8000);
}

chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.create({
    id: "mjfg-download",
    title: "MJ Fast Get bilan yuklash",
    contexts: ["link", "video", "audio", "image"],
  });
});

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  const url = info.linkUrl || info.srcUrl;
  if (!url || !/^https?:/i.test(url)) return;
  const ok = await sendToApp(url, tab && tab.url);
  if (!ok) await flagError();
});

chrome.downloads.onCreated.addListener(async (item) => {
  const url = item.finalUrl || item.url;
  if (!url || !/^https?:/i.test(url)) return; // blob:, data: — brauzerning o'zi
  if (bypass.has(url)) {
    bypass.delete(url);
    return;
  }

  const s = await getSettings();
  if (!s.enabled) return;

  const ext = extOf(url, item.filename);
  const bigEnough = item.totalBytes > 0 && item.totalBytes >= s.minSizeMB * 1024 * 1024;
  if (!s.extensions.includes(ext) && !bigEnough) return;

  try {
    await chrome.downloads.cancel(item.id);
    await chrome.downloads.erase({ id: item.id });
  } catch {
    return; // allaqachon tugagan bo'lishi mumkin
  }

  const name = (item.filename || "").split(/[\\/]/).pop() || null;
  const ok = await sendToApp(url, item.referrer, name);
  if (!ok) {
    // Zaxira: brauzerning o'zi yuklasin
    bypass.add(url);
    chrome.downloads.download({ url });
    await flagError();
  }
});

// Popup uchun: ulanishni tekshirish
chrome.runtime.onMessage.addListener((msg, _sender, reply) => {
  if (msg && msg.type === "ping") {
    chrome.runtime
      .sendNativeMessage(HOST, { cmd: "ping", url: "" })
      .then((r) => reply({ ok: !!(r && r.ok) }))
      .catch((e) => reply({ ok: false, error: String(e && e.message ? e.message : e) }));
    return true;
  }
  return false;
});
