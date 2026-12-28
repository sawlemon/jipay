// Shared group screens for the member app: helpers, then the group screens laid out like Google Pay's group
// split flow (chat with request cards, amount, split, request detail, pay). DOM is built with h(), never
// innerHTML, so names and messages stay plain text.
"use strict";

function h(tag, attrs, ...kids) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs || {})) {
    if (v === null || v === undefined || v === false) continue;
    if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else if (k === "class") el.className = v;
    else if (k === "style") el.style.cssText = v;      // through CSSOM: the CSP blocks style attributes, not this
    else if (v === true) el.setAttribute(k, "");
    else el.setAttribute(k, v);
  }
  for (const kid of kids.flat()) if (kid !== null && kid !== undefined && kid !== false) el.append(kid);
  return el;
}

// Theme: follow the device (prefers-color-scheme) until the user taps the sun/moon toggle,
// which stores a manual choice. The inline script in each HTML head applies it before first paint.
function isDarkNow() {
  const t = document.documentElement.dataset.theme;
  if (t === "dark") return true;
  if (t === "light") return false;
  return matchMedia("(prefers-color-scheme: dark)").matches;
}
function applyThemeMeta() {
  const dark = isDarkNow();
  document.querySelectorAll('meta[name="theme-color"]').forEach((m) => { m.setAttribute("content", dark ? "#000000" : "#f2f2f7"); });
  const bar = document.querySelector('meta[name="apple-mobile-web-app-status-bar-style"]');
  if (bar) bar.setAttribute("content", dark ? "black-translucent" : "default");
}
function syncThemeToggles() {
  applyThemeMeta();
  document.querySelectorAll(".theme-toggle").forEach((b) => {
    const dark = isDarkNow();
    b.setAttribute("aria-label", dark ? "Switch to light mode" : "Switch to dark mode");
    b.setAttribute("aria-pressed", dark ? "true" : "false");
  });
}
function themeToggleButton() {
  return h("button", { class: "icon theme-toggle", type: "button",
    "aria-label": isDarkNow() ? "Switch to light mode" : "Switch to dark mode",
    "aria-pressed": isDarkNow() ? "true" : "false",
    onclick: (e) => {
      const next = isDarkNow() ? "light" : "dark";
      document.documentElement.dataset.theme = next;
      try { localStorage.setItem("jipay-theme", next); } catch (_) {}
      syncThemeToggles();
      e.currentTarget.focus();
    } },
    h("span", { class: "moon" }, icon("moon")),
    h("span", { class: "sun" }, icon("sun")));
}
matchMedia("(prefers-color-scheme: dark)").addEventListener?.("change", () => {
  if (!document.documentElement.dataset.theme) syncThemeToggles();
});

// replaceChildren that, like h(), flattens lists and skips null/false (the DOM would print them as text).
function fill(el, ...kids) {
  el.replaceChildren(...kids.flat(Infinity).filter((k) => k !== null && k !== undefined && k !== false));
}

const ICONS = {
  back: "M15 5l-7 7 7 7", settings: "M4 7h8M16 7h4M4 17h4M12 17h8M12 5h4v4h-4zM8 15h4v4H8z", info: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 11v6M12 7h.01", profile: "M20 21a8 8 0 0 0-16 0M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8", trash: "M4 7h16M10 7V4h4v3M6 7l1 14h10l1-14M10 11v6M14 11v6", next: "M9 5l7 7-7 7", check: "M5 12.5l4.5 4.5L19 7.5",
  send: "M4 4l17 8-17 8 3-8-3-8zM7 12h14", clock: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 7v5l3 2",
  done: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM8 12.5l3 3 5-6", even: "M4.5 8a2 2 0 1 0 4 0a2 2 0 1 0-4 0M3 17.5a3.5 3.5 0 0 1 7 0M15.5 8a2 2 0 1 0 4 0a2 2 0 1 0-4 0M14 17.5a3.5 3.5 0 0 1 7 0M12 5v14",
  pie: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 3v18M12 12h9", down: "M6 9l6 6 6-6",
  plus: "M12 5v14M5 12h14", minus: "M5 12h14", share: "M4 13v6a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-6M16 7l-4-4-4 4M12 3v12",
  link: "M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1",
  archive: "M4 7h16v3H4zM5 10v9h14v-9M10 14h4",
  home: "M12 3.4 4 10.4v8.9a1.6 1.6 0 0 0 1.6 1.6h4.8v-6.4h3.2v6.4h4.8A1.6 1.6 0 0 0 20 19.3v-8.9L12 3.4z",
  person: "M12 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM5 21c1.5-3.6 4-5.4 7-5.4s5.5 1.8 7 5.4",
  search: "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-4.3-4.3",
  chevron: "M9 5l7 7-7 7",
  sliders: "M5 7h9M18 7h1M5 17h3M12 17h7M14 4v6M8 14v6",
  people: "M9 11a3.6 3.6 0 1 0 0-7.2A3.6 3.6 0 0 0 9 11zM3 20c1.3-3.2 3.4-4.8 6-4.8s4.7 1.6 6 4.8M16.5 4.5a3.6 3.6 0 0 1 0 6.8M18 15.4c1.4.7 2.4 2 3 4.1",
  gear: "M12 15.2a3.2 3.2 0 1 0 0-6.4 3.2 3.2 0 0 0 0 6.4zM19 12a7 7 0 0 0-.1-1.2l2-1.5-2-3.4-2.3 1a7 7 0 0 0-2-1.2L14.2 3h-4l-.4 2.7a7 7 0 0 0-2 1.2l-2.3-1-2 3.4 2 1.5a7 7 0 0 0 0 2.4l-2 1.5 2 3.4 2.3-1a7 7 0 0 0 2 1.2l.4 2.7h4l.4-2.7a7 7 0 0 0 2-1.2l2.3 1 2-3.4-2-1.5c.06-.4.1-.8.1-1.2z",
  sun: "M12 17a5 5 0 1 0 0-10 5 5 0 0 0 0 10zM12 2v2.2M12 19.8V22M4.2 4.2l1.6 1.6M18.2 18.2l1.6 1.6M2 12h2.2M19.8 12H22M4.2 19.8l1.6-1.6M18.2 5.8l1.6-1.6",
  moon: "M21 12.79A9 9 0 1 1 11.21 3a7 7 0 0 0 9.79 9.79z",
};

// A settings-style row: tinted squircle icon, label, optional detail, tap action.
function actionRow(iconName, label, detail, onclick, cls) {
  return h("li", {}, h("button", { class: "action" + (cls ? " " + cls : ""), type: "button", onclick },
    h("span", { class: "ico" }, icon(iconName)), h("span", { class: "name" }, label, detail ? h("small", {}, detail) : null)));
}

// Bottom sheet of actions about one person or thing: [[label, fn, "danger" | "ghost"]].
function actionSheet(title, sub, actions, extra) {
  const sheet = openSheet();
  fill(sheet.box, h("h2", {}, title), sub ? h("p", { class: "sub" }, sub) : null, extra || null,
    h("div", { class: "acts" }, actions.map(([label, fn, kind]) =>
      h("button", { class: "btn" + (kind ? " " + kind : ""), onclick: () => { sheet.close(); fn(); } }, label))));
  return sheet;
}
function icon(name) {
  const s = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  s.setAttribute("viewBox", "0 0 24 24");
  s.setAttribute("aria-hidden", "true");
  const p = document.createElementNS("http://www.w3.org/2000/svg", "path");
  p.setAttribute("d", ICONS[name]);
  s.append(p);
  return s;
}

function rupees(p) {
  const sign = p < 0 ? "-" : "";
  p = Math.abs(p);
  const whole = Math.floor(p / 100), frac = p % 100;
  let s = String(whole);
  if (s.length > 3) s = s.slice(0, -3).replace(/\B(?=(\d{2})+(?!\d))/g, ",") + "," + s.slice(-3);
  return sign + "₹" + s + (frac ? "." + String(frac).padStart(2, "0") : "");
}

function rupees2(p) {        // ₹50.00, as Google Pay lists parts
  return rupees(p - (p % 100)) + "." + String(p % 100).padStart(2, "0");
}

function rupeesInput(p) {
  return (p / 100).toFixed(2).replace(/\.00$/, "");
}

function toast(text) {
  document.querySelectorAll(".toast").forEach((t) => t.remove());
  const t = h("div", { class: "toast", role: "status" }, text);
  document.body.append(t);
  setTimeout(() => t.remove(), 3200);
}

// POST a JSON action. Throws Error(message).
async function api(base, action, body) {
  const res = await fetch(`${base}/${action}`, {
    method: "POST",
    headers: { "Content-Type": "application/json", "X-Split": "1" },
    body: JSON.stringify(body || {}),
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data.error || `Something went wrong (${res.status})`);
  return data;
}

async function getState(base) {
  const res = await fetch(`${base}/state`, { headers: { "X-Split": "1" } });
  if (!res.ok) throw new Error(res.status === 404 ? "This link doesn't work any more. Ask for a new one." : `Couldn't load (${res.status})`);
  return res.json();
}

const IS_IOS = /iPad|iPhone|iPod/.test(navigator.userAgent) || (navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1);
const IS_PHONE = IS_IOS || /Android/i.test(navigator.userAgent);

// The phone's own share sheet (Signal, Messages, whatever is installed); where there is none, copy instead.
async function shareOrCopy(text) {
  if (navigator.share) {
    try { await navigator.share({ text }); return; } catch (e) { if (e.name === "AbortError") return; }
  }
  navigator.clipboard.writeText(text).then(() => toast("Copied. Paste it into any chat."), () => toast("Couldn't copy"));
}

function plural(n, word, many) {
  return `${n} ${n === 1 ? word : many || word + "s"}`;
}

function when(iso) {
  return new Date(iso.length === 10 ? iso + "T00:00:00" : iso);
}
function dayLabel(iso) {
  return when(iso).toLocaleDateString("en-IN", { day: "numeric", month: "short" });
}
function timeLabel(iso) {
  return when(iso).toLocaleTimeString("en-IN", { hour: "numeric", minute: "2-digit" }).replace(/\s/g, "").toLowerCase();
}
function sepLabel(iso) {
  const d = when(iso);
  return d.toDateString() === new Date().toDateString() ? timeLabel(iso) : `${dayLabel(iso)}, ${timeLabel(iso)}`;
}

const COLORS = ["#fa715c", "#bf5af2", "#0a84ff", "#64d2ff", "#30d158", "#ff9f0a", "#ac8e68", "#98989f", "#ff375f", "#5e5ce6"];
function colorOf(m) {
  return COLORS[(m ? m.id : 0) % COLORS.length];
}
function avatar(m, cls, done) {
  return h("span", { class: "av" + (cls ? " " + cls : ""), style: `background:${colorOf(m)}`, "aria-hidden": "true" },
    m ? [...m.name.trim()][0] || "?" : "?", done ? h("span", { class: "ok" }, icon("check")) : null);
}
function groupAvatar(members) {
  const two = members.filter((m) => !m.removed).slice(0, 2);
  return h("span", { class: "gav", "aria-hidden": "true" },
    two.map((m) => h("span", { style: `background:${colorOf(m)}` }, [...m.name.trim()][0] || "?")));
}

function nameOf(state, id, you) {
  if (you && id === state.me) return "You";
  const m = state.members.find((x) => x.id === id);
  return m ? m.name : "someone";
}

// Position the menu beside its trigger, not beside the browser window on wide screens.
function openMenu(trigger, items) {
  const shade = h("div", { class: "shade clear" });
  const box = h("div", { class: "menu", role: "menu" }, items.map(([label, fn]) =>
    h("button", { role: "menuitem", onclick: () => { close(); fn(); } }, label)));
  function close() {
    shade.remove(); box.remove();
    trigger.setAttribute("aria-expanded", "false");
    trigger.focus();
  }
  box.addEventListener("keydown", (ev) => { if (ev.key === "Escape") close(); });
  shade.addEventListener("click", close);
  document.body.append(shade, box);
  const rect = trigger.getBoundingClientRect();
  box.style.left = `${Math.max(8, Math.min(rect.right - box.offsetWidth, innerWidth - box.offsetWidth - 8))}px`;
  box.style.top = `${Math.max(8, Math.min(rect.bottom + 4, innerHeight - box.offsetHeight - 8))}px`;
  trigger.setAttribute("aria-expanded", "true");
  box.querySelector("button").focus();
}

function openSheet() {
  const shade = h("div", { class: "shade" });
  const box = h("div", { class: "sheet", role: "dialog", "aria-modal": "true" });
  const prevFocus = document.activeElement;
  const sheet = { box, closed: false, close() {
    sheet.closed = true;
    shade.remove(); box.remove();
    document.removeEventListener("keydown", onKey, true);
    if (prevFocus && prevFocus.focus) prevFocus.focus();
  } };
  function onKey(ev) {
    if (ev.key === "Escape") { ev.preventDefault(); sheet.close(); return; }
    if (ev.key !== "Tab") return;
    const focusables = [...box.querySelectorAll('button, a[href], input, select, textarea, [tabindex]:not([tabindex="-1"])')]
      .filter((el) => !el.disabled && el.offsetParent !== null);
    if (!focusables.length) return;
    const first = focusables[0], last = focusables[focusables.length - 1];
    if (ev.shiftKey && document.activeElement === first) { ev.preventDefault(); last.focus(); }
    else if (!ev.shiftKey && document.activeElement === last) { ev.preventDefault(); first.focus(); }
  }
  document.addEventListener("keydown", onKey, true);
  shade.addEventListener("click", () => sheet.close());
  document.body.append(shade, box);
  const first = box.querySelector("input, button, a[href], [tabindex]");
  if (first) first.focus();
  return sheet;
}

function topBar(left, middle, right) {
  return h("div", { class: "top" }, left || h("span", { class: "spacer" }), middle, right === undefined ? themeToggleButton() : (right || h("span", { class: "spacer" })));
}

function largeHeader(title, right) {
  // left spacer balances the right button so the title stays truly centered
  return h("div", { class: "large-head" }, h("span", { class: "spacer" }), h("h1", { class: "large-title" }, title), right === undefined ? themeToggleButton() : (right || h("span", { class: "spacer" })));
}
function backButton(href) {
  return h("a", { class: "icon", href, "aria-label": "Back" }, icon("back"));
}
function menuButton(items, symbol, label) {
  return items.length ? h("button", { class: "icon", type: "button", "aria-label": label, "aria-haspopup": "menu", "aria-expanded": "false",
    onclick: (ev) => openMenu(ev.currentTarget, items) }, icon(symbol)) : null;
}

// Name + UPI ID editor with live format check, "check the name in my UPI app" and the confirm checkbox.
// opts: { base, name, upi, checked, bankName, mine, onSave(name, upi, checked), extra: [elements before Save],
//         saveLabel, upiLabel, noName, alwaysSave }
// With existing values (edit forms), Save starts disabled and only enables once a field
// differs from its starting value, so tapping Save with no changes is a true no-op.
// Creation forms pass alwaysSave: true (there is nothing to compare against yet).
function upiEditor(opts) {
  const nameIn = h("input", { type: "text", value: opts.name || "", maxlength: 40, autocomplete: "name" });
  const upiIn = h("input", { type: "text", value: opts.upi || "", placeholder: "name@okaxis", autocapitalize: "none",
                             autocomplete: "off", spellcheck: "false", inputmode: "email" });
  const msg = h("p", { class: "say", hidden: true });
  // iPhones have no app chooser for upi:// (it goes to whichever app claimed it, often WhatsApp), so they
  // get a button per app, like the Pay sheet.
  const checkLink = h("div", { class: "apps", hidden: true, style: "margin-top:12px" });
  const checkHelp = h("p", { class: "fine", hidden: true });
  const box = h("input", { type: "checkbox" });
  box.checked = !!opts.checked;
  const boxLabel = h("label", { class: "check", hidden: true }, h("span", {}, opts.mine ? "The name my UPI app shows is mine" : "The name shown matches this person"), box);
  const verified = h("p", { class: "say ok", hidden: !opts.bankName }, opts.bankName ? `Bank-verified name: ${opts.bankName}` : "");
  const save = h("button", { class: "btn", type: "button", style: "margin-top:18px" }, opts.saveLabel || "Save");
  let lastGood = opts.upi || null;
  const startName = nameIn.value;
  const startUpi = upiIn.value.trim();
  const startChecked = box.checked;
  const extraInputs = () => {
    const root = opts.extra || [];
    const list = Array.isArray(root) ? root : [root];
    const found = [];
    for (const node of list) {
      if (!node || typeof node !== "object") continue;
      if (node.tagName === "INPUT" || node.tagName === "SELECT" || node.tagName === "TEXTAREA") found.push(node);
      if (node.querySelectorAll) found.push(...node.querySelectorAll("input, select, textarea"));
    }
    return [...new Set(found)];
  };
  const extras = extraInputs();
  const startExtras = extras.map((el) => el.type === "checkbox" || el.type === "radio" ? el.checked : el.value);
  let saving = false;
  function syncSave() {
    if (saving) { save.disabled = true; return; }
    if (opts.alwaysSave) { save.disabled = false; return; }
    const dirty =
      nameIn.value !== startName ||
      upiIn.value.trim() !== startUpi ||
      box.checked !== startChecked ||
      extras.some((el, i) => (el.type === "checkbox" || el.type === "radio" ? el.checked : el.value) !== startExtras[i]);
    save.disabled = !dirty;
  }
  nameIn.addEventListener("input", syncSave);
  upiIn.addEventListener("input", syncSave);
  box.addEventListener("change", syncSave);
  extras.forEach((el) => { el.addEventListener("input", syncSave); el.addEventListener("change", syncSave); });
  syncSave();

  async function check() {
    const value = upiIn.value.trim();
    if (!value) { msg.hidden = true; checkLink.hidden = checkHelp.hidden = boxLabel.hidden = true; lastGood = null; return null; }
    const r = await api(opts.base, "upi.check", { upi: value });
    msg.hidden = false;
    if (r.error) {
      msg.className = "say err"; msg.textContent = r.error;
      checkLink.hidden = checkHelp.hidden = boxLabel.hidden = true; lastGood = null;
      return null;
    }
    msg.className = r.warning ? "say warn" : "say ok";
    msg.textContent = r.warning || "Looks like a valid UPI ID";
    fill(checkLink, ...(IS_IOS ? upiAppButtons(r.check_link, "Check in ")
      : [h("a", { class: "btn ghost", href: r.check_link }, "Check the name in my UPI app")]),
      copyRow("UPI ID", r.vpa, r.vpa));
    checkLink.hidden = !IS_PHONE;
    checkHelp.hidden = false;
    checkHelp.textContent = IS_PHONE
      ? `Opens ${IS_IOS ? "that" : "your"} UPI app with no amount. It shows the name registered to this ID; read it, then go back without paying.`
      : `To see the name behind ${r.vpa}, start a payment to it in any UPI app and cancel before paying.`;
    boxLabel.hidden = false;
    if (r.vpa !== lastGood) box.checked = false;
    lastGood = r.vpa;
    syncSave();
    return r.vpa;
  }
  let timer = null;
  const soon = () => { clearTimeout(timer); timer = setTimeout(() => check().catch((e) => toast(e.message)), 400); };
  upiIn.addEventListener("input", soon);
  upiIn.addEventListener("change", soon);
  save.addEventListener("click", async () => {
    if (saving) return;
    saving = true;
    syncSave();
    try {
      if (upiIn.value.trim() && !(await check())) return;
      await opts.onSave(nameIn.value, upiIn.value.trim(), box.checked);
    } catch (e) { toast(e.message); } finally { saving = false; syncSave(); }
  });
  if (opts.upi) check().catch(() => {});
  return h("div", {},
    opts.noName ? null : h("label", { class: "field" }, "Name", nameIn),
    h("label", { class: "field" }, opts.upiLabel || (opts.mine ? "UPI ID to get paid on" : "UPI ID (optional; they can add it themselves)"), upiIn),
    msg, checkLink, checkHelp, boxLabel, verified, opts.extra || null, save);
}

// Paise from what someone typed ("1,234.5"), or null. Mirrors ledger.paise for the live numbers only.
function typedPaise(text) {
  const t = String(text || "").replace(/[₹,\s]/g, "");
  if (!/^\d{1,9}(\.\d{1,2})?$/.test(t)) return null;
  const [w, f = ""] = t.split(".");
  return Number(w) * 100 + Number((f + "00").slice(0, 2));
}

// Split total paise by weights, largest remainder (same rule as ledger._proportional).
function proportional(total, weights) {
  const whole = weights.reduce((a, b) => a + b, 0);
  if (!whole) return null;
  const parts = weights.map((w) => Math.floor((total * w) / whole));
  const order = weights.map((w, i) => i).sort((a, b) => ((total * weights[b]) % whole) - ((total * weights[a]) % whole) || a - b);
  for (const i of order.slice(0, total - parts.reduce((a, b) => a + b, 0))) parts[i] += 1;
  return parts;
}

// upi://pay link, same shape as upi.pay_link on the server. iPhones get each app's own scheme instead.
function payLink(vpa, name, amount, note) {
  return "upi://pay?" + [["pa", vpa], ["pn", name.slice(0, 40)], ["am", (amount / 100).toFixed(2)], ["cu", "INR"], ["tn", note.slice(0, 50)]]
    .map(([k, v]) => `${k}=${encodeURIComponent(v)}`).join("&");
}
// The UPI apps someone picked in Your details (Google Pay if they haven't); the page sets MY_APPS on load.
const UPI_APPS = [["gpay", "Google Pay", "gpay://upi/pay?"], ["phonepe", "PhonePe", "phonepe://pay?"], ["paytm", "Paytm", "paytmmp://pay?"]];
let MY_APPS = ["gpay"];

// One button per app in MY_APPS for a upi://pay link. iPhones have no app chooser for upi:// (it goes to
// whichever app claimed it, often WhatsApp), so each app's own scheme carries the same query.
function upiAppButtons(link, prefix, onclick) {
  const query = link.split("?")[1];
  return UPI_APPS.filter(([key]) => MY_APPS.includes(key))
    .map(([, app, scheme]) => h("a", { class: "btn", href: scheme + query, onclick }, (prefix || "") + app));
}

// A group's invite link: share or copy it; whoever opens it joins (signing up first if they're new).
// getLink(rotate) -> Promise<{ link }>; canRotate: may turn the old link off.
async function inviteSheet(groupName, getLink, canRotate) {
  let link;
  try { link = (await getLink(false)).link; } catch (e) { return toast(e.message); }
  const text = () => `Join ${groupName} on JiPay to split bills and pay with any UPI app: ${link}`;
  actionSheet("Invite with link", "Anyone with this link can join the group", [
    ["Share link", () => shareOrCopy(text())],
    ["Copy link", () => navigator.clipboard.writeText(link).then(() => toast("Link copied"), () => toast("Couldn't copy")), "ghost"],
    canRotate ? ["Turn off this link", () => confirm("Make a new link? The old one stops working.") &&
      getLink(true).then(() => toast("New link made. The old one doesn't work any more."), (e) => toast(e.message)), "danger"] : null,
  ].filter(Boolean), h("p", { class: "linkbox" }, link));
}

// "UPI ID  sowmy@okaxis  [Copy]": for paying from any app by pasting.
function copyRow(label, shown, value, onCopy) {
  return h("div", { class: "copyrow" }, h("span", {}, h("small", {}, label), shown),
    h("button", { class: "btn small ghost", type: "button", onclick: () => navigator.clipboard.writeText(value)
      .then(() => { toast(`${label} copied`); if (onCopy) onCopy(); }, () => toast("Couldn't copy")) }, "Copy"));
}

// --- group screens -------------------------------------------------------------------------------------
// ctx: { base, state, me, appUrl, path(sub) -> "#...", back (href or null), menu: [[label, fn]],
//        act(action, body, done) -> reloads and re-renders, markPaid(payer, payee, amount, expense, utr) }

function people(state) {
  return state.members.filter((m) => !m.removed);
}

// One request (expense) the way Google Pay shows a split request: who has paid their part, what's left.
function requestInfo(e, state) {
  const rows = Object.entries(e.shares).map(([id, share]) => {
    id = Number(id);
    if (id === e.paid_by) return { id, share, paid: share, pending: 0, done: true, payer: true };
    // Only money the payer confirmed counts as paid; every unpaid request stays payable on its own.
    const st = e.status[id] || { paid: 0, pending: 0 };
    return { id, share, paid: st.paid, pending: st.pending, done: st.paid >= share };
  });
  if (!rows.some((r) => r.payer)) rows.unshift({ id: e.paid_by, share: 0, paid: 0, pending: 0, done: true, payer: true, only: true });
  const counted = rows.filter((r) => !r.only);
  const left = counted.reduce((s, r) => s + r.share - r.paid, 0);
  return { rows, left, paid: e.amount - left, count: counted.filter((r) => r.done).length, of: counted.length,
           mine: rows.find((r) => r.id === state.me && !r.payer) };
}

function canDelete(ctx, e) {
  return e.created_by === ctx.me;
}

function requestCard(ctx, e) {
  const { state } = ctx;
  const info = requestInfo(e, state);
  const due = info.mine ? info.mine.share - info.mine.paid - info.mine.pending : 0;
  const open = () => { location.hash = ctx.path(`r/${e.id}`); };
  const card = h("div", { class: "req", role: "link", tabindex: "0", onclick: open, onkeydown: (ev) => ev.key === "Enter" && open() },
    h("div", { class: "what" }, e.description ? `Requested for '${e.description}'` : "Split request"),
    h("div", { class: "amt" }, rupees(e.amount)),
    e.paid_by !== ctx.me ? h("div", { class: "by" }, `${nameOf(state, e.paid_by)} paid` +
      (e.created_by && e.created_by !== e.paid_by ? ` · added by ${nameOf(state, e.created_by, true)}` : "")) : null,
    h("div", { class: "stack" }, info.rows.filter((r) => !r.only).slice(0, 6).map((r) => avatar(state.members.find((m) => m.id === r.id), "sm"))),
    info.left > 0 ? h("div", { class: "bar" }, h("div", { class: "track" }, h("i", { style: `width:${Math.round((info.paid / e.amount) * 100)}%` })),
      h("span", {}, `${rupees(info.left)} left`)) : null,
    h("div", { class: "foot" }, icon(info.left > 0 ? "clock" : "done"),
      h("span", {}, info.left > 0 ? `${info.count} of ${info.of} paid · ${timeLabel(e.created_at)}` : "All paid"), icon("next")));
  if (due > 0) {
    card.append(h("button", { class: "btn", type: "button", onclick: (ev) => {
      ev.stopPropagation();
      paySheet(ctx, state.members.find((m) => m.id === e.paid_by), due, e.id);
    } }, `Pay ${rupees(due)}`));
  }
  return card;
}

function paymentLine(ctx, p) {
  const { state } = ctx;
  const who = nameOf(state, p.payer, true), to = p.payee === ctx.me ? "you" : nameOf(state, p.payee);
  const note = p.status === "claimed" ? " · waiting for recipient" : p.status === "rejected" ? " · not received" : "";
  return h("p", { class: "event" }, `${who} paid ${to} `, h("b", {}, rupees(p.amount)), note);
}

function confirmCard(ctx, p) {
  const { state } = ctx;
  const to = p.payee === ctx.me ? "you" : nameOf(state, p.payee);
  return h("div", { class: "confirm" },
    h("p", {}, `${nameOf(state, p.payer)} says they paid ${to} `, h("b", {}, rupees(p.amount)), ". Did it arrive?"),
    p.utr ? h("p", { class: "fine" }, `UPI ref ${p.utr}`) : null,
    h("div", { class: "row" },
      h("button", { class: "btn small", onclick: () => ctx.act("payment.status", { id: p.id, status: "confirmed" }, "Receipt confirmed").catch((e) => toast(e.message)) }, "Yes, I received it"),
      h("button", { class: "btn small ghost", onclick: () => ctx.act("payment.status", { id: p.id, status: "rejected" }, "Marked as not received").catch((e) => toast(e.message)) }, "No")));
}

function groupTop(ctx) {
  const n = people(ctx.state).length;
  // The info/settings button is also mirrored to the thumb zone (bottom bar) by
  // groupHomeScreen, so reaching group settings never needs the top-right corner.
  return topBar(ctx.back ? backButton(ctx.back) : null,
    h("div", { class: "title" }, groupAvatar(ctx.state.members),
      h("div", { style: "min-width:0" }, h("b", {}, ctx.state.name), h("small", {}, `${n} ${n === 1 ? "member" : "members"}`))),
    menuButton(ctx.menu, "info", "Group info"));
}

function tabs(ctx, on, onSwitch) {
  const link = (sub, label, active) => h("a", { href: ctx.path(sub), class: active ? "on" : "",
    role: "tab", "aria-selected": active ? "true" : "false", tabindex: active ? "0" : "-1",
    onclick: (e) => { e.preventDefault(); if (onSwitch) onSwitch(label === "Expenses" ? "expenses" : "chat"); } }, label);
  return h("nav", { class: "tabs", role: "tablist", "aria-label": "Group sections" },
    link("", "Chat", on === "chat"), link("expenses", "Expenses", on === "expenses"));
}

function chatPaneContent(ctx) {
  const { state } = ctx;
  const items = [
    ...state.messages.map((m) => ({ t: m.created_at, el: () => messageEl(ctx, m), who: m.member_id })),
    ...state.expenses.map((e) => ({ t: e.created_at, el: () => requestCard(ctx, e), who: e.paid_by, card: true })),
    ...state.payments.map((p) => ({ t: p.created_at, el: () => paymentLine(ctx, p) })),
  ].sort((a, b) => (a.t < b.t ? -1 : a.t > b.t ? 1 : 0));
  const feed = [h("p", { class: "intro" }, "Split bills, chat, and keep track of who owes what in one place.")];
  let last = null, lastWho = null;
  for (const it of items) {
    if (!last || when(it.t) - when(last) > 3600e3 || when(it.t).toDateString() !== when(last).toDateString()) {
      feed.push(h("div", { class: "sep" }, sepLabel(it.t)));
      lastWho = null;
    }
    const el = it.el();
    if (it.card) {
      const wrap = h("div", { class: "msg " + (it.who === ctx.me ? "me" : "other") });
      if (it.who !== ctx.me) wrap.append(h("div", { class: "who" }, avatar(state.members.find((m) => m.id === it.who)), nameOf(state, it.who)));
      wrap.append(el);
      feed.push(wrap);
      lastWho = null;
    } else {
      if (el.classList.contains("msg") && el.firstChild.classList.contains("who") && lastWho === it.who) el.firstChild.remove();
      feed.push(el);
      lastWho = it.who ?? null;
    }
    last = it.t;
  }
  const claims = state.payments.filter((p) => p.status === "claimed" && p.payee === ctx.me);
  feed.push(...claims.map((p) => confirmCard(ctx, p)));

  return feed;
}

// (The message input lives in composerBar below; chatPaneContent only builds the feed.)
function composerBar(ctx) {
  const text = h("input", { type: "text", placeholder: "Message...", maxlength: 500, "aria-label": "Message", enterkeyhint: "send" });
  const send = async () => {
    if (!text.value.trim()) return;
    const body = text.value;
    text.value = "";
    try { await ctx.act("message.send", { body }); } catch (e) { text.value = body; toast(e.message); }
  };
  text.addEventListener("keydown", (ev) => { if (ev.key === "Enter") { ev.preventDefault(); send(); } });
  return h("div", { class: "composerbar floating" },
    h("button", { class: "pillbtn", onclick: () => { draft = null; location.hash = ctx.path("split"); } }, "Split expense"),
    h("div", { class: "composer" }, text, h("button", { class: "icon", "aria-label": "Send", onclick: send }, icon("send"))));
}

function groupHomeScreen(ctx, startTab) {
  // One mounted screen for both tabs: the header and tab bar stay put, only the pane below swaps.
  let current = startTab === "expenses" ? "expenses" : "chat";
  const chatPane = h("div", { class: "pane" });
  const expPane = h("div", { class: "pane" });
  const composer = composerBar(ctx);
  const infoBtn = (ctx.menu && ctx.menu.length)
    ? h("button", { class: "icon thumb-info", type: "button", "aria-label": "Group info", "aria-haspopup": "menu", "aria-expanded": "false",
        onclick: (ev) => openMenu(ev.currentTarget, ctx.menu) }, icon("info"))
    : null;
  // Chat keeps its composer; Expenses gets the floating bar. Both stay in the thumb zone.
  const bottomBar = h("div", { class: "bottom thumb-bar" },
    infoBtn,
    h("a", { class: "btn", href: ctx.path("split"), onclick: () => { draft = null; } }, "Split expense"));
  const nav = tabs(ctx, current, (tab) => switchTab(tab));
  const panes = h("div", { class: "panes" }, chatPane, expPane);
  const screen = h("div", { class: "screen has-tabs" }, groupTop(ctx), nav, panes);
  let chatBuilt = false, expBuilt = false;

  function buildChat() {
    if (chatBuilt) return;
    chatBuilt = true;
    const feed = chatPaneContent(ctx);
    fill(chatPane, h("div", { class: "pane-body feed-body", id: "feed" }, feed));
  }
  function buildExpenses() {
    if (expBuilt) return;
    expBuilt = true;
    fill(expPane, expensesContent(ctx));
  }
  function switchTab(tab) {
    if (tab === current) return;
    const dir = tab === "expenses" ? 1 : -1;
    current = tab;
    nav.querySelectorAll("a").forEach((a, i) => a.classList.toggle("on", (i === 0) === (tab === "chat")));
    if (tab === "chat") buildChat(); else buildExpenses();
    expPane.hidden = tab !== "expenses";
    chatPane.hidden = tab !== "chat";
    composer.hidden = tab !== "chat";
    bottomBar.hidden = tab !== "expenses";
    panes.classList.remove("slide-left", "slide-right");
    void panes.offsetWidth;
    panes.classList.add(dir > 0 ? "slide-left" : "slide-right");
    history.replaceState(null, "", ctx.path(tab === "expenses" ? "expenses" : ""));
    if (tab === "expenses") window.scrollTo(0, 0);
    else { const f = chatPane.querySelector("#feed"); window.scrollTo(0, f ? f.scrollHeight : 0); }
  }
  chatBuilt = false;
  buildChat();
  if (current === "expenses") buildExpenses();
  expPane.hidden = current !== "expenses";
  chatPane.hidden = current !== "chat";
  composer.hidden = current !== "chat";
  bottomBar.hidden = current !== "expenses";
  screen.append(composer, bottomBar);
  return screen;
}

function messageEl(ctx, m) {
  const mine = m.member_id === ctx.me;
  const who = ctx.state.members.find((x) => x.id === m.member_id);
  return h("div", { class: "msg " + (mine ? "me" : "other") },
    mine ? null : h("div", { class: "who" }, avatar(who), who ? who.name : "someone"),
    h("div", { class: "bubble", title: sepLabel(m.created_at) }, m.body));
}

function expensesContent(ctx) {
  const { state } = ctx;
  const me = state.members.find((m) => m.id === ctx.me);
  const cards = [];
  if (!me.upi) {
    cards.push(h("div", { class: "card" }, h("h4", {}, "Add your UPI ID"),
      h("p", {}, "So people can pay you with one tap when they owe you."),
      h("a", { class: "btn", href: ctx.path("me") }, "Add UPI ID")));
  }
  // Action cards only. Passive "X owes you" facts already live in Balances below,
  // so they are not repeated here; a card appears only when you must act:
  // you owe money (Settle up), or money is waiting for your confirmation.
  for (const t of state.transfers) {
    const due = t.amount - t.pending;
    if (t.payer === ctx.me && due > 0) {
      const payee = state.members.find((m) => m.id === t.payee);
      cards.push(h("div", { class: "card" }, h("p", {}, `You owe ${payee.name}`), h("div", { class: "big" }, rupees(due)),
        t.pending ? h("p", {}, `${rupees(t.pending)} marked paid, waiting for confirmation.`) : null,
        h("button", { class: "btn", onclick: () => paySheet(ctx, payee, due, null) }, "Settle up")));
    }
  }
  for (const p of state.payments.filter((x) => x.status === "claimed" && x.payee === ctx.me)) {
    const payer = state.members.find((m) => m.id === p.payer);
    cards.push(h("div", { class: "card" }, h("p", {}, `${payer.name} says they paid you`),
      h("div", { class: "big pos" }, rupees(p.amount)),
      h("p", {}, "Confirm in Chat once the money is in your account.")));
  }
  const settled = people(state).every((m) => !state.balances[m.id] || state.balances[m.id].net === 0)
    && !state.payments.some((p) => p.status === "claimed" && (p.payer === ctx.me || p.payee === ctx.me));
  if (!cards.length && settled) {
    cards.push(h("div", { class: "card" }, h("h4", {}, "All square"), h("p", {}, "You don't owe anyone here, and no one owes you.")));
  }
  return h("div", { class: "pane-body" }, cards,
      h("h3", { class: "sec" }, "Balances"),
      h("ul", { class: "list balances" }, people(state).map((m) => {
        const net = state.balances[m.id].net;
        return h("li", {}, h("div", { class: "item" }, avatar(m), h("span", { class: "name" }, m.id === ctx.me ? `${m.name} (you)` : m.name),
          h("span", { class: "val " + (net > 0 ? "pos" : net < 0 ? "neg" : "muted") }, net > 0 ? `gets ${rupees(net)}` : net < 0 ? `owes ${rupees(-net)}` : "settled")));
      })),
      h("h3", { class: "sec" }, "Requests"),
      state.expenses.length ? h("ul", { class: "list" }, state.expenses.map((e) => {
        const info = requestInfo(e, state);
        return h("li", {}, h("a", { href: ctx.path(`r/${e.id}`) }, avatar(state.members.find((m) => m.id === e.paid_by)),
          h("span", { class: "name" }, e.description || "Split request", h("small", {}, `${nameOf(state, e.paid_by, true)} paid · ${dayLabel(e.spent_on)}`)),
          h("span", { class: "val" }, rupees(e.amount), h("small", {}, info.left > 0 ? `${info.count} of ${info.of} paid` : "All paid"))));
      })) : h("p", { class: "fine" }, "No requests yet. Tap Split expense in Chat."));
}

// The split being entered, kept across the amount and split screens.
let draft = null;

function amountScreen(ctx) {
  const input = h("input", { type: "text", inputmode: "decimal", autocomplete: "off", "aria-label": "Amount to split",
                             value: draft && draft.amount ? rupeesInput(draft.amount) : "" });
  const next = h("button", { class: "btn", type: "button" }, "Next");
  const size = () => {
    input.style.width = Math.max(1, input.value.length || 1) + 0.3 + "ch";
    next.disabled = !(typedPaise(input.value) > 0);
  };
  input.addEventListener("input", () => { input.value = input.value.replace(/[^\d.]/g, "").replace(/(\..*)\./g, "$1"); size(); });
  const go = () => {
    const amount = typedPaise(input.value);
    if (!(amount > 0)) return;
    draft = Object.assign(draft || { desc: "", payer: ctx.me, how: "equal", picked: new Set(people(ctx.state).map((m) => m.id)), values: {} }, { amount });
    location.hash = ctx.path("split/2");
  };
  input.addEventListener("keydown", (ev) => ev.key === "Enter" && go());
  next.addEventListener("click", go);
  size();
  setTimeout(() => input.focus(), 50);
  return h("div", { class: "screen" }, topBar(backButton(ctx.path("")), h("span", { style: "flex:1" })),
    h("div", { class: "body amount-wrap" }, h("p", {}, "Enter amount to split"), h("div", { class: "amount-in" }, h("span", {}, "₹"), input)),
    h("div", { class: "bottom" }, next));
}

const MODES = [
  ["equal", "Split evenly", () => icon("even")], ["exact", "Split by exact amounts", () => "123"],
  ["shares", "Split by shares", () => icon("pie")], ["percent", "Split by percentage", () => "%"],
];

function splitScreen(ctx) {
  const { state } = ctx;
  if (!draft || !draft.amount) { location.hash = ctx.path("split"); return h("div"); }
  const d = draft;
  const all = people(state);
  const label = (m) => (m.id === ctx.me ? "You" : m.name);
  const desc = h("input", { class: "forpill", type: "text", maxlength: 80, placeholder: "What's this for?", value: d.desc, "aria-label": "What's this for?" });
  desc.addEventListener("input", () => { d.desc = desc.value; });
  const payerBtn = h("button", { class: "paidby", type: "button" });
  const modeLabel = h("p", { class: "mode-label" });
  const list = h("ul", { class: "people" });
  const note = h("p", { class: "note", "aria-live": "polite" });
  const send = h("button", { class: "btn", type: "button" }, "Send request");
  const modeBtns = MODES.map(([key, , face]) => h("button", { type: "button", "aria-label": MODES.find((x) => x[0] === key)[1],
    onclick: () => { d.how = key; build(); } }, face()));
  const cells = {};

  function calc() {
    const ids = all.filter((m) => d.picked.has(m.id)).map((m) => m.id);
    const vals = d.values[d.how] || {};
    let parts = null, msg = "", hint = "", ok = ids.length > 0;
    const auto = new Set();
    const pct = {};
    if (!ids.length) msg = "Pick who it's for.";
    else if (d.how === "equal") parts = proportional(d.amount, ids.map(() => 1));
    else if (d.how === "exact") {
      const fixed = {};
      let bad = false;
      for (const id of ids) {
        const raw = vals[id];
        const trimmed = raw === undefined || raw === null ? "" : String(raw).trim();
        if (trimmed === "") auto.add(id);
        else {
          const p = typedPaise(trimmed);
          if (p === null) bad = true; else fixed[id] = p;
        }
      }
      const fixedSum = Object.values(fixed).reduce((a, b) => a + b, 0);
      const left = d.amount - fixedSum;
      if (bad) { ok = false; msg = "Use plain numbers."; parts = ids.map((id) => fixed[id] || 0); }
      else if (left < 0) { ok = false; msg = `${rupees(-left)} over the total`; parts = ids.map((id) => fixed[id] || 0); }
      else if (!auto.size && left > 0) { ok = false; msg = `${rupees(left)} left to assign`; parts = ids.map((id) => fixed[id] || 0); }
      else {
        if (auto.size) hint = "Blank amounts split the rest equally.";
        const autoIds = [...auto];
        const autoParts = proportional(left, autoIds.map(() => 1)) || autoIds.map(() => 0);
        parts = ids.map((id) => (fixed[id] !== undefined ? fixed[id] : autoParts[autoIds.indexOf(id)]));
      }
    } else if (d.how === "percent") {
      const entered = {};
      let bad = false;
      for (const id of ids) {
        const raw = vals[id];
        const trimmed = raw === undefined || raw === null ? "" : String(raw).trim();
        if (trimmed === "") auto.add(id);
        else {
          const n = Number(trimmed);
          if (!Number.isFinite(n) || n < 0) bad = true; else entered[id] = n;
        }
      }
      if (bad) { ok = false; msg = "Use plain numbers."; parts = ids.map(() => 0); }
      else {
        // Match the server tolerance exactly (1e-6) so the client never enables a split Rust rejects.
        const enteredSum = Object.values(entered).reduce((a, b) => a + b, 0);
        const remaining = 100 - enteredSum;
        const overBy = -remaining;
        const fmtPct = (n) => `${+n.toFixed(4)}%`;
        if (overBy > 1e-6) {
          ok = false;
          msg = `${fmtPct(overBy)} over 100%`;
          parts = proportional(d.amount, ids.map((id) => Math.round((entered[id] || 0) * 10000))) || ids.map(() => 0);
        } else if (!auto.size && Math.abs(remaining) > 1e-6) {
          ok = false;
          msg = `${fmtPct(Math.abs(remaining))} left to assign`;
          parts = proportional(d.amount, ids.map((id) => Math.round((entered[id] || 0) * 10000))) || ids.map(() => 0);
        } else {
          if (auto.size) hint = "Blank percentages split the rest equally.";
          const autoPct = auto.size ? Math.max(0, remaining) / auto.size : 0;
          const weights = ids.map((id) => (entered[id] !== undefined ? entered[id] : autoPct));
          ids.forEach((id, i) => { pct[id] = weights[i]; });
          parts = proportional(d.amount, weights.map((w) => Math.round(w * 10000)));
        }
      }
    } else {
      const w = ids.map((id) => Number(vals[id] ?? (d.how === "shares" ? 1 : 0)));
      if (w.some((x) => !Number.isFinite(x) || x < 0)) { ok = false; msg = "Use plain numbers."; }
      else parts = proportional(d.amount, w.map((x) => Math.round(x * 10000)));
      if (!parts && ok) { ok = false; msg = "Give someone a share."; }
    }
    const amounts = {};
    ids.forEach((id, i) => { amounts[id] = parts ? parts[i] : 0; });
    if (ok && parts && ids.every((id) => id === d.payer || !amounts[id])) {
      ok = false;
      msg = `No one owes anything: ${label(all.find((m) => m.id === d.payer))} paid, and it's only their share. Pick who it was for.`;
    }
    return { ids, amounts, ok, msg, hint, auto, pct };
  }

  function update() {
    const c = calc();
    for (const m of all) {
      const cell = cells[m.id];
      cell.tick.classList.toggle("on", d.picked.has(m.id));
      cell.tick.setAttribute("aria-checked", String(d.picked.has(m.id)));
      if (cell.out) cell.out.textContent = d.picked.has(m.id) ? rupees2(c.amounts[m.id] || 0) : "";
      if (cell.sub) {
        if (d.how === "percent" && c.pct && c.pct[m.id] !== undefined) cell.sub.textContent = d.picked.has(m.id) ? `${+c.pct[m.id].toFixed(2)}%` : "";
        else if (d.how === "exact" && c.auto && c.auto.has(m.id)) cell.sub.textContent = d.picked.has(m.id) && c.ok ? rupees2(c.amounts[m.id] || 0) : "";
        else cell.sub.textContent = d.picked.has(m.id) && d.how !== "exact" && c.amounts[m.id] !== undefined && c.ok ? rupees2(c.amounts[m.id]) : "";
      }
      if (cell.shareVal) cell.shareVal.textContent = String((d.values.shares || {})[m.id] ?? "1");
      if (cell.shareMinus) cell.shareMinus.disabled = Number((d.values.shares || {})[m.id] || 0) <= 0;
    }
    note.textContent = c.msg || c.hint || "";
    note.className = "note" + (c.msg ? " warn" : "");
    send.disabled = !c.ok;
    return c;
  }

  function build() {
    const payer = all.find((m) => m.id === d.payer);
    fill(payerBtn, "Paid by ", h("b", {}, label(payer)), icon("down"));
    modeBtns.forEach((b, i) => b.classList.toggle("on", MODES[i][0] === d.how));
    modeLabel.textContent = MODES.find((x) => x[0] === d.how)[1];
    if (d.how === "shares") {
      d.values.shares = d.values.shares || {};
      for (const m of all) {
        if (d.values.shares[m.id] === undefined || d.values.shares[m.id] === "") d.values.shares[m.id] = "1";
      }
    }
    fill(list, all.map((m) => {
      const tick = h("button", { class: "tick", type: "button", role: "checkbox", "aria-label": label(m) }, h("i", {}, icon("check")));
      tick.addEventListener("click", () => {
        if (d.picked.has(m.id)) d.picked.delete(m.id);
        else {
          d.picked.add(m.id);
          if (d.how === "shares") {
            const vals = d.values.shares = d.values.shares || {};
            if (vals[m.id] === undefined || vals[m.id] === "" || Number(vals[m.id]) <= 0) vals[m.id] = "1";
          }
        }
        update();
      });
      const cell = cells[m.id] = { tick };
      let right;
      if (d.how === "equal") right = cell.out = h("span", { class: "val" });
      else if (d.how === "shares") {
        const vals = d.values[d.how] = d.values[d.how] || {};
        if (vals[m.id] === undefined || vals[m.id] === "") vals[m.id] = "1";
        const showVal = h("span", { class: "step-val" }, String(vals[m.id]));
        const minus = h("button", { class: "step", type: "button", "aria-label": `Fewer shares for ${label(m)}` }, icon("minus"));
        const plus = h("button", { class: "step", type: "button", "aria-label": `More shares for ${label(m)}` }, icon("plus"));
        const setShares = (n) => {
          const v = Math.max(0, Math.floor(n));
          vals[m.id] = String(v);
          if (v > 0) d.picked.add(m.id); else d.picked.delete(m.id);
          showVal.textContent = String(v);
          minus.disabled = v <= 0;
          update();
        };
        minus.addEventListener("click", () => setShares(Number(vals[m.id] || 1) - 1));
        plus.addEventListener("click", () => setShares(Number(vals[m.id] || 1) + 1));
        minus.disabled = Number(vals[m.id]) <= 0;
        cell.shareVal = showVal; cell.shareMinus = minus;
        right = h("span", { class: "stepper" }, minus, showVal, plus);
      } else {
        const vals = d.values[d.how] = d.values[d.how] || {};
        const inp = h("input", { class: "part", type: "text", inputmode: "decimal", "aria-label": `${m.id === ctx.me ? "Your" : m.name + "'s"} ${d.how === "exact" ? "amount" : "percent"}`,
          placeholder: d.how === "exact" ? "₹0" : "%", value: vals[m.id] ?? "" });
        inp.addEventListener("input", () => {
          vals[m.id] = inp.value;
          if (inp.value.trim() && Number(inp.value) !== 0) d.picked.add(m.id);
          update();
        });
        right = inp;
      }
      cell.sub = d.how !== "equal" ? h("small", {}) : null;
      return h("li", {}, tick, avatar(m), h("span", { class: "name" }, label(m), cell.sub), right);
    }));
    update();
  }

  payerBtn.addEventListener("click", () => {
    const sheet = openSheet();
    fill(sheet.box, h("h2", {}, "Who paid?"), h("p", { class: "sub" }, rupees(d.amount)),
      h("ul", { class: "people" }, all.map((m) => h("li", {},
        h("button", { class: "item payer-pick", type: "button", "aria-label": label(m),
          onclick: () => { d.payer = m.id; sheet.close(); build(); } },
          h("span", { class: "tick" + (m.id === d.payer ? " on" : "") }, h("i", {}, icon("check"))), avatar(m), h("span", { class: "name" }, label(m)))))));
  });

  send.addEventListener("click", async () => {
    const c = update();
    if (!c.ok) return;
    // Exact/percent blanks are resolved to final amounts/percentages here, so the
    // server still receives a complete exact/percent split (unchanged contract).
    const body = { description: d.desc, amount: rupeesInput(d.amount), how: d.how, members: c.ids, paid_by: d.payer };
    if (d.how === "exact") body.values = c.ids.map((id) => rupeesInput(c.amounts[id] || 0));
    else if (d.how === "percent") body.values = c.ids.map((id) => c.pct[id] ?? 0);
    else if (d.how === "shares") body.values = c.ids.map((id) => (d.values[d.how] || {})[id] ?? "1");
    send.disabled = true;
    try {
      await ctx.act("expense.add", body, "Request sent", () => { draft = null; location.hash = ctx.path(""); });
    } catch (e) { toast(e.message); send.disabled = false; }
  });

  build();
  return h("div", { class: "screen" }, topBar(backButton(ctx.path("split")), h("span", { style: "flex:1" })),
    h("div", { class: "body" },
      h("div", { class: "amount-wrap compact" }, h("p", {}, "Enter amount to split"),
        h("a", { class: "amount-in", href: ctx.path("split"), style: "color:inherit;text-decoration:none" }, h("span", {}, "₹"), h("b", {}, rupees(d.amount).slice(1))),
        h("div", {}, desc), payerBtn),
      h("div", { class: "modes", role: "tablist" }, modeBtns), modeLabel, list, note),
    h("div", { class: "bottom" }, send));
}

function requestScreen(ctx, eid) {
  const { state } = ctx;
  const e = state.expenses.find((x) => x.id === eid);
  if (!e) return h("div", { class: "screen" }, topBar(backButton(ctx.path("")), h("span", { style: "flex:1" })),
    h("div", { class: "body" }, h("p", { class: "intro" }, "This request was deleted.")));
  const info = requestInfo(e, state);
  const payer = state.members.find((m) => m.id === e.paid_by);
  const iAmPayer = e.paid_by === ctx.me;
  const deleteButton = canDelete(ctx, e) ? h("button", { class: "icon", type: "button", "aria-label": "Delete request", onclick: () =>
    confirm("Delete this request for everyone?") &&
    ctx.act("expense.delete", { id: e.id }, "Deleted", () => { location.hash = ctx.path(""); }).catch((err) => toast(err.message)) }, icon("trash")) : null;
  const unpaid = info.rows.filter((r) => !r.done);
  // The message links straight to this request in the app (log in first if needed, then Pay). Someone with
  // no account yet gets their setup link too. The text is copied, then the share sheet opens.
  const remind = () => {
    const what = e.description ? `'${e.description}'` : "our split";
    const lines = unpaid.filter((r) => r.share > r.paid)
      .map((r) => `${nameOf(state, r.id)}: ${rupees(r.share - r.paid)}`).join(", ") || "nothing left";
    const setup = unpaid.map((r) => state.members.find((m) => m.id === r.id)).filter((m) => m && !m.person_id && m.link);
    const url = `${ctx.appUrl}/#g/${state.id}/r/${e.id}`;
    const text = `Reminder for ${what} in ${state.name} (${payer.name} paid ${rupees(e.amount)}). Still to pay: ${lines}.\n` +
      `Pay here: ${url}` + setup.map((m) => `\n${m.name}, set up your account first: ${m.link}`).join("");
    navigator.clipboard.writeText(text).catch(() => {});
    shareOrCopy(text);
  };
  const due = info.mine ? info.mine.share - info.mine.paid - info.mine.pending : 0;
  return h("div", { class: "screen" }, topBar(backButton(ctx.path("")), h("span", { style: "flex:1" }), deleteButton),
    h("div", { class: "body" },
      h("div", { class: "total" }, avatar(payer, "big"),
        h("h2", {}, `Total: ${rupees(e.amount)}`),
        h("p", { class: "for" }, [e.description ? `for '${e.description}'` : null, `${iAmPayer ? "You" : payer.name} paid · ${dayLabel(e.spent_on)}`,
          e.created_by && e.created_by !== e.paid_by ? `added by ${nameOf(state, e.created_by, true)}` : null].filter(Boolean).join(" · ")),
        h("div", { class: "bar" }, h("div", { class: "track" }, h("i", { style: `width:${Math.round((info.paid / e.amount) * 100)}%` })))),
      h("div", { class: "ends" }, h("span", {}, `${rupees(info.paid)} paid`), h("span", {}, info.left ? `${rupees(info.left)} left` : "All paid")),
      h("hr"),
      h("div", { class: "head-row" }, h("span", {}, `${info.count} of ${info.of} paid`),
        unpaid.length && iAmPayer ? h("button", { class: "link", onclick: remind }, "Send reminder") : null),
      h("ul", { class: "people" }, info.rows.map((r) => {
        const m = state.members.find((x) => x.id === r.id);
        const status = r.payer ? (e.created_by === r.id || !e.created_by ? "Sent this request" : "Paid the bill")
          : r.done ? "Paid" : r.pending ? `${r.id === ctx.me ? "You marked" : "Marked"} ${rupees(r.pending)} paid · waiting for confirmation`
          : r.paid ? `Paid ${rupees(r.paid)} so far` : "Unpaid";
        return h("li", {}, avatar(m, "", r.done && !r.only),
          h("span", { class: "name" }, r.id === ctx.me ? "You" : m.name, h("small", {}, status)),
          h("span", { class: "val" }, r.only ? "" : rupees2(r.share)));
      }))),
    due > 0 ? h("div", { class: "bottom" }, h("button", { class: "btn", onclick: () => paySheet(ctx, payer, due, e.id) }, `Pay ${rupees(due)}`)) : null);
}

// Pay someone with a UPI app, then say whether it went through. Only the recipient confirms the claim.
const UPI_CAP = 10000000;          // ₹1,00,000 in paise

function paySheet(ctx, payee, amount, eid) {
  const { state } = ctx;
  const sheet = openSheet();
  const e = eid ? state.expenses.find((x) => x.id === eid) : null;
  const note = `${e && e.description ? e.description : state.name} via JiPay`;
  let waiting = false;
  const back = () => {
    if (waiting && document.visibilityState === "visible" && !sheet.closed) { waiting = false; ask(); }
  };
  document.addEventListener("visibilitychange", back);
  const close = sheet.close;
  sheet.close = () => { document.removeEventListener("visibilitychange", back); close(); };

  // UPI apps take about ₹1 lakh per payment (many banks also per day), so a big amount is paid in parts:
  // the amount is editable, starts at the cap, and whatever isn't paid stays due.
  let part = Math.min(amount, UPI_CAP);
  function choose() {
    const head = [h("h2", {}, `Pay ${payee.name}`), h("p", { class: "sub" }, rupees(amount) + (payee.upi ? ` to ${payee.upi}` : ""))];
    const already = h("button", { class: "btn ghost", style: "margin-top:10px", onclick: ask }, "Already paid? Mark as paid");
    if (!payee.upi) {
      return fill(sheet.box, head, h("p", { class: "say warn" }, `${payee.name} hasn't added a UPI ID yet. Pay them another way, then mark it as paid.`), already);
    }
    const tapped = () => { waiting = true; };
    const amountIn = h("input", { type: "text", inputmode: "decimal", value: rupeesInput(part), autocomplete: "off" });
    const err = h("p", { class: "say err", hidden: true });
    const apps = h("div", { class: "apps", style: "margin-top:14px" });
    const copies = h("div", { class: "copies", hidden: IS_PHONE });
    const other = h("button", { class: "btn ghost", type: "button", style: "margin-top:10px", hidden: !IS_PHONE,
      onclick: () => { copies.hidden = false; other.hidden = true; } }, "Other UPI app");
    const draw = () => {
      const p = typedPaise(amountIn.value);
      const ok = p !== null && p > 0 && p <= amount;
      err.hidden = ok;
      if (!ok) {
        err.textContent = p > amount ? `That's more than the ${rupees(amount)} due` : "Enter an amount";
        fill(apps); fill(copies);
        return;
      }
      part = p;
      const link = payLink(payee.upi, payee.name, p, note);
      fill(apps, ...(IS_IOS ? upiAppButtons(link, `Pay ${rupees(p)} with `, tapped)
        : IS_PHONE ? [h("a", { class: "btn", href: link, onclick: tapped }, `Pay ${rupees(p)}`)] : []));
      fill(copies, h("p", { class: "fine" }, IS_PHONE ? "Paste these into any UPI app:" : "Open any UPI app on your phone and paste these:"),
        copyRow("UPI ID", payee.upi, payee.upi, tapped), copyRow("Amount", rupees2(p), rupeesInput(p), tapped));
    };
    amountIn.addEventListener("input", draw);
    draw();
    fill(sheet.box, head, h("label", { class: "field" }, "Amount to pay now", amountIn), err,
      amount > UPI_CAP ? h("p", { class: "fine" }, `UPI apps allow about ${rupees(UPI_CAP)} per payment, and many banks the same per day. ` +
        "Pay in parts: whatever's left stays due here.") : null,
      apps, other, copies, already);
  }

  function ask() {
    const utr = h("input", { type: "text", inputmode: "numeric", maxlength: 12, placeholder: "Optional" });
    const yes = h("button", { class: "btn", style: "margin-top:16px" }, "Yes, I paid");
    yes.addEventListener("click", async () => {
      yes.disabled = true;
      try {
        await ctx.markPaid(ctx.me, payee.id, part, eid, utr.value.trim());
        sheet.close();
      } catch (err) { toast(err.message); yes.disabled = false; }
    });
    fill(sheet.box, h("h2", {}, "Did the payment go through?"), h("p", { class: "sub" }, `${rupees(part)} to ${payee.name}`),
      h("label", { class: "field" }, "UPI reference (12 digits, in your UPI app's payment details)", utr), yes,
      h("button", { class: "btn ghost", style: "margin-top:10px", onclick: () => sheet.close() }, "No, not yet"));
  }
  choose();
}

// Archived groups open read-only: banner + Restore (creator only, enforced
// server-side too). ctx.restore() is supplied by the page (member.js).
function archivedScreen(ctx) {
  const btn = h("button", { class: "btn", type: "button", style: "margin-top:18px" }, "Restore group");
  btn.addEventListener("click", async () => {
    btn.disabled = true;
    try { await ctx.restore(); } catch (e) { toast(e.message); btn.disabled = false; }
  });
  return h("div", { class: "screen" }, groupTop(ctx),
    h("div", { class: "body" },
      h("div", { class: "card" },
        h("h4", {}, "This group is archived"),
        h("p", {}, "Archived groups are read-only. Restore it to chat and split bills again."),
        btn)));
}

// Route inside one group. sub is what follows the group's prefix: "", "expenses", "split", "split/2", "r/<id>".
// "" and "expenses" are tabs of one screen (groupHomeScreen); the rest are pushed screens.
function groupScreen(ctx, sub) {
  if (ctx.state.archived) return archivedScreen(ctx);
  if (sub === "expenses") return groupHomeScreen(ctx, "expenses");
  if (sub === "split") return amountScreen(ctx);
  if (sub === "split/2") return splitScreen(ctx);
  const r = /^r\/(\d+)$/.exec(sub);
  if (r) return requestScreen(ctx, Number(r[1]));
  return groupHomeScreen(ctx, "chat");
}

// Re-render without losing the chat position: the feed opens at the newest item.
// Direction comes from the hash depth: deeper routes slide in from the right (push),
// shallower routes slide in from the left (pop), same-depth changes just fade in place.
let lastRouteDepth = -1;
function routeDepth() {
  const hash = location.hash.replace(/^#/, "");
  if (hash === "me" || hash === "new" || hash === "people" || hash === "archived") return 1;
  const parts = hash.split("/").filter(Boolean);
  return parts.length;
}
function show(app, screen) {
  document.querySelectorAll(".sheet, .shade, .menu").forEach((el) => el.remove());   // a new screen closes what was open
  const depth = routeDepth();
  const sameRoute = lastRouteDepth >= 0 && depth === lastRouteDepth && location.hash === (show._hash || "");
  if (sameRoute) {
    // Background refresh of the screen already on show: swap content without replaying
    // the slide, and keep scroll where the user left it (chat still opens at the newest item).
    const prevScroll = window.scrollY;
    fill(app, screen);
    const feed = screen.querySelector("#feed");
    const expActive = screen.querySelector('.tabs a[aria-selected="true"]')?.textContent === "Expenses";
    if (feed && !expActive) window.scrollTo(0, document.body.scrollHeight);
    else window.scrollTo(0, prevScroll);
    return;
  }
  if (lastRouteDepth >= 0 && depth < lastRouteDepth) screen.classList.add("back");
  lastRouteDepth = depth;
  show._hash = location.hash;
  fill(app, screen);
  const feed = screen.querySelector("#feed");
  const expActive = screen.querySelector('.tabs a[aria-selected="true"]')?.textContent === "Expenses";
  if (feed && !expActive) window.scrollTo(0, document.body.scrollHeight);
  else window.scrollTo(0, 0);
}
