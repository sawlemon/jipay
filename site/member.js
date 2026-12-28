// The public member app. Signed-out: log in (phone + PIN), sign up (/join/<code>), join a
// group from its invite link (/g/<token>, signing up or logging in on the way), set up
// an account from an old per-group link (/m/<token>), or set a new PIN (/pin/<token>). Signed-in: your
// groups, each with the group screens from common.js, and Your details.
"use strict";

const BASE = "/api";
const app = document.getElementById("app");
const LINK = /^\/(m|join|pin|g)\/([A-Za-z0-9_-]+)$/.exec(location.pathname);
let state = null;          // { person, groups } once logged in
let installPrompt = null;  // Android's "Install app" event, kept for the button

window.addEventListener("beforeinstallprompt", (e) => { e.preventDefault(); installPrompt = e; render(); });

function pinInput(label, autocomplete) {
  return h("input", { type: "password", inputmode: "numeric", maxlength: 6, autocomplete, "aria-label": label, placeholder: "4 to 6 digits" });
}
function phoneInput(value) {
  return h("input", { type: "tel", inputmode: "tel", autocomplete: "tel", maxlength: 16, placeholder: "98765 43210", value: value || "" });
}
function pinsMatch(a, b) {
  if (!/^\d{4,6}$/.test(a.value)) throw new Error("The PIN is 4 to 6 digits");
  if (a.value !== b.value) throw new Error("The two PINs don't match");
}

// Log in, sign up, claim or reset: the server sets the login cookie; then show the app at "/".
async function enter(action, body) {
  await api(BASE, action, body);
  history.replaceState(null, "", "/" + location.hash);          // a reminder's link to a request survives logging in
  await load();
}

function plainScreen(title, back, ...body) {
  return h("div", { class: "screen" }, topBar(back ? backButton(back) : null, h("h1", {}, title)), h("div", { class: "body" }, body));
}

function loginScreen() {
  const phone = phoneInput(), pin = pinInput("PIN", "current-password");
  const go = h("button", { class: "btn", type: "button", style: "margin-top:22px" }, "Log in");
  const submit = async () => {
    go.disabled = true;
    try { await enter("login", { phone: phone.value, pin: pin.value }); } catch (e) { toast(e.message); } finally { go.disabled = false; }
  };
  go.addEventListener("click", submit);
  pin.addEventListener("keydown", (e) => e.key === "Enter" && submit());
  return h("div", { class: "screen" },
    h("div", { class: "body login-body" },
      h("p", { class: "wordmark" }, "JiPay"),
      h("p", { class: "login-sub" }, "Split bills with friends and pay with any UPI app."),
      h("label", { class: "field" }, "Phone number", phone),
      h("label", { class: "field" }, "PIN", pin), go,
      h("p", { class: "fine", style: "margin-top:20px;text-align:center" }, "Forgot your PIN? Ask the server operator for a reset link. New here? Ask them for the signup link.")));
}

function accountFields(phoneValue) {
  const phone = phoneInput(phoneValue), pin = pinInput("PIN", "new-password"), pin2 = pinInput("PIN again", "new-password");
  return { phone, pin, pin2, el: [
    h("label", { class: "field" }, "Phone number (you log in with this)", phone),
    h("label", { class: "field" }, "Choose a PIN", pin), h("label", { class: "field" }, "PIN again", pin2)] };
}

function signupScreen(code) {
  const f = accountFields();
  return plainScreen("Join JiPay", null,
    h("p", { class: "fine" }, "Your name, your phone number, the UPI ID you get paid on, and a PIN. You stay logged in on this phone."),
    upiEditor({ base: BASE, mine: true, alwaysSave: true, upiLabel: "UPI ID (where people pay you)", saveLabel: "Create account", extra: f.el,
      onSave: async (name, upi, checked) => {
        pinsMatch(f.pin, f.pin2);
        await enter("signup", { code, name, phone: f.phone.value, upi, upi_checked: checked, pin: f.pin.value });
      } }),
    h("button", { class: "btn ghost", style: "margin-top:12px", onclick: () => { history.replaceState(null, "", "/"); render(); } }, "I have an account. Log in"));
}

// A group's invite link: new people sign up and land in the group; anyone with an account logs in and joins.
async function inviteScreen(token) {
  const info = await api(BASE, "invite.info", { token });
  const join = async (action, body) => {
    const r = await api(BASE, action, { token, ...body });
    history.replaceState(null, "", `/#g/${r.group}`);
    toast(`You're in ${info.group}`);
    await load();
  };
  const head = h("p", { class: "intro" }, `You're invited to ${info.group} (${plural(info.members, "member")}).`);
  const signup = () => {
    const f = accountFields();
    show(app, plainScreen(`Join ${info.group}`, null, head,
      h("p", { class: "fine" }, "New to JiPay? Your name, phone number, the UPI ID you get paid on, and a PIN."),
      upiEditor({ base: BASE, mine: true, alwaysSave: true, upiLabel: "UPI ID (where people pay you)", saveLabel: "Join group", extra: f.el,
        onSave: async (name, upi, checked) => {
          pinsMatch(f.pin, f.pin2);
          await join("invite.signup", { name, phone: f.phone.value, upi, upi_checked: checked, pin: f.pin.value });
        } }),
      h("button", { class: "btn ghost", style: "margin-top:12px", onclick: login }, "I have an account. Log in")));
  };
  const login = () => {
    const phone = phoneInput(), pin = pinInput("PIN", "current-password");
    const go = h("button", { class: "btn", type: "button", style: "margin-top:22px" }, "Log in and join");
    const submit = async () => {
      go.disabled = true;
      try { await join("invite.login", { phone: phone.value, pin: pin.value }); } catch (e) { toast(e.message); } finally { go.disabled = false; }
    };
    go.addEventListener("click", submit);
    pin.addEventListener("keydown", (e) => e.key === "Enter" && submit());
    show(app, plainScreen(`Join ${info.group}`, null, head,
      h("label", { class: "field" }, "Phone number", phone), h("label", { class: "field" }, "PIN", pin), go,
      h("button", { class: "btn ghost", style: "margin-top:12px", onclick: signup }, "New to JiPay? Sign up")));
  };
  signup();
  return app.firstChild;
}

async function claimScreen(token) {
  const info = await api(BASE, "claim.info", { token });
  if (info.done) {
    return plainScreen("JiPay", null, h("p", { class: "intro" }, "This link is set up. Log in with your phone number and PIN to see your groups."),
      h("button", { class: "btn", onclick: () => { history.replaceState(null, "", "/"); render(); } }, "Log in"));
  }
  const f = accountFields();
  return plainScreen("Set up your account", null,
    h("p", { class: "fine" }, `You're in ${info.group}. Add your phone number and a PIN, and from now on just open this app. ` +
      "If you already have an account with this number, use your existing PIN."),
    upiEditor({ base: BASE, mine: true, alwaysSave: true, name: info.name, upi: info.upi, checked: info.upi_checked, upiLabel: "UPI ID (where people pay you)",
      saveLabel: "Continue", extra: f.el,
      onSave: async (name, upi) => {
        pinsMatch(f.pin, f.pin2);
        await enter("claim", { token, name, phone: f.phone.value, upi, pin: f.pin.value });
      } }));
}

async function resetScreen(token) {
  const info = await api(BASE, "reset.info", { token });
  const pin = pinInput("New PIN", "new-password"), pin2 = pinInput("New PIN again", "new-password");
  const go = h("button", { class: "btn", style: "margin-top:22px" }, "Set PIN");
  go.addEventListener("click", async () => {
    try { pinsMatch(pin, pin2); await enter("reset", { token, pin: pin.value }); } catch (e) { toast(e.message); }
  });
  return plainScreen("New PIN", null, h("p", { class: "fine" }, `Hi ${info.name}, choose a new PIN.`),
    h("label", { class: "field" }, "New PIN", pin), h("label", { class: "field" }, "New PIN again", pin2), go);
}

function installCard() {
  const standalone = matchMedia("(display-mode: standalone)").matches || navigator.standalone;
  if (standalone || localStorage.getItem("split-install-hidden")) return null;
  const hide = h("button", { class: "btn small ghost", onclick: () => { localStorage.setItem("split-install-hidden", "1"); render(); } }, "Not now");
  if (installPrompt) {
    return h("div", { class: "card" }, h("h4", {}, "Add JiPay to your home screen"), h("p", {}, "Opens like an app, already logged in."),
      h("div", { class: "row" }, h("button", { class: "btn small", onclick: async () => { installPrompt.prompt(); installPrompt = null; render(); } }, "Install"), hide));
  }
  if (IS_IOS) {
    return h("div", { class: "card" }, h("h4", {}, "Add JiPay to your home screen"),
      h("p", {}, "In Safari, tap Share, then Add to Home Screen. It opens like an app, already logged in."), h("div", { class: "row" }, hide));
  }
  return null;
}

function groupRow(g, archivedPage) {
  const net = g.balances[g.me].net;
  return h("li", { "data-group-row": `${g.name} ${people(g).map((m) => (m.id === g.me ? "You" : m.name)).join(" ")}`.toLowerCase() },
    h("a", { href: `#g/${g.id}` }, groupAvatar(g.members),
      h("span", { class: "name" }, g.name, h("small", {}, archivedPage ? "Archived" : people(g).map((m) => (m.id === g.me ? "You" : m.name)).join(", "))),
      !archivedPage && net ? h("span", { class: "val " + (net > 0 ? "pos" : "neg") }, rupees(Math.abs(net)), h("small", {}, net > 0 ? "you're owed" : "you owe")) : null));
}

function homeScreen() {
  const active = state.groups.filter((g) => !g.archived);
  const archivedCount = state.groups.length - active.length;
  const query = h("input", { type: "search", placeholder: "Search groups", "aria-label": "Search groups" });
  const noResults = h("p", { class: "intro", hidden: true }, "No groups match your search.");
  query.addEventListener("input", () => {
    const q = query.value.trim().toLowerCase();
    let visible = 0;
    document.querySelectorAll("[data-group-row]").forEach((row) => {
      row.hidden = !!q && !row.dataset.groupRow.includes(q);
      if (!row.hidden) visible++;
    });
    noResults.hidden = !(q && active.length && visible === 0);
  });
  const groupRows = () => active.map((g) => groupRow(g, false));
  return h("div", { class: "screen" },
    largeHeader("JiPay"),
    h("div", { class: "body" },
      h("label", { class: "searchbar" }, icon("search"), query),
      installCard(),
      (state.invitations || []).map((i) => h("div", { class: "card" },
        h("h4", {}, `Join ${i.group}?`), h("p", {}, i.by ? `${i.by} invited you.` : "You're invited."),
        h("div", { class: "row" },
          h("button", { class: "btn small", onclick: () => api(BASE, "invitation.accept", { id: i.id })
            .then((r) => { location.hash = `#g/${r.group}`; return load(); }).catch((e) => toast(e.message)) }, "Join"),
          h("button", { class: "btn small ghost", onclick: () => api(BASE, "invitation.decline", { id: i.id })
            .then(() => load()).catch((e) => toast(e.message)) }, "Decline")))),
      h("h3", { class: "sec" }, "Group chats"),
      active.length ? [h("ul", { class: "list groups" }, groupRows()), noResults] : h("p", { class: "intro" }, archivedCount ? "No active groups. Archived groups are behind the Archived button below." : "No groups yet. Start one, or wait for someone to add you.")),
    archivedCount ? h("div", { class: "archived-entry" },
      h("a", { class: "btn ghost pill", href: "#archived" }, `Archived · ${archivedCount}`)) : null,
    h("div", { class: "tabbar" },
      h("div", { class: "glassbar" },
        h("a", { class: "tab on", href: "#" }, icon("home"), "Groups"),
        h("a", { class: "tab", href: "#me" }, icon("person"), "Profile")),
      h("a", { class: "fab", href: "#new", "aria-label": "New group" }, icon("plus"))));
}

// All archived groups on their own page; tapping one opens it read-only.
function archivedScreenPage() {
  const archived = state.groups.filter((g) => g.archived);
  return plainScreen("Archived", "#",
    archived.length
      ? h("ul", { class: "list groups" }, archived.map((g) => groupRow(g, true)))
      : h("p", { class: "intro" }, "No archived groups."));
}

// "Name your group", then Group info to add people. Groups people make run on trust: whoever is paid confirms it.
function newGroupScreen() {
  const name = h("input", { class: "underline", type: "text", maxlength: 30, placeholder: "Enter group name", "aria-label": "Group name" });
  const next = h("button", { class: "btn", type: "button", disabled: true }, "Next");
  name.addEventListener("input", () => {
    document.querySelector(".name-count")?.replaceChildren(`${name.value.length}/30`);
    next.disabled = !name.value.trim();
  });
  const go = async () => {
    if (next.disabled) return;
    next.disabled = true;
    try {
      const r = await api(BASE, "group.create", { name: name.value });
      await load();
      location.hash = `#g/${r.id}/info`;
    } catch (e) { toast(e.message); next.disabled = false; }
  };
  name.addEventListener("keydown", (ev) => ev.key === "Enter" && go());
  next.addEventListener("click", go);
  setTimeout(() => name.focus(), 50);
  return h("div", { class: "screen" }, topBar(backButton("#"), h("h1", {}, "Name your group")),
    h("div", { class: "body" },
      h("div", { class: "group-field" }, name),
      h("p", { class: "name-count" }, `${name.value.length}/30`),
      h("p", { style: "margin-top:28px" }, "1 member"), h("div", { class: "members" }, h("div", {}, avatar(state.person), "You"))),
    h("div", { class: "bottom" }, next));
}

// Group info: who's in it; in groups people made, Add members (and remove, for whoever made it).
function infoScreen(g) {
  const ctx = groupCtx(g);
  const members = people(g);
  // Add members: people you already share a group with, or an invitation to a phone number. Nobody sees a
  // list of everyone on JiPay, and an invitation never says whether the number has an account.
  const addMembers = async () => {
    let list;
    try { list = (await api(BASE, "people.list", {})).people; } catch (e) { return toast(e.message); }
    const here = new Set(members.map((m) => m.person_id));
    const others = list.filter((p) => !here.has(p.id));
    const sheet = openSheet();
    const phone = phoneInput();
    const byPhone = h("button", { class: "btn small", type: "button", onclick: async () => {
      byPhone.disabled = true;
      try { await ctx.act("invite.phone", { phone: phone.value }, "Invited. They'll see it when they open JiPay."); sheet.close(); }
      catch (e) { toast(e.message); } finally { byPhone.disabled = false; }
    } }, "Invite");
    phone.addEventListener("keydown", (e) => e.key === "Enter" && byPhone.click());
    const picked = new Set();
    const add = h("button", { class: "btn", disabled: true, onclick: async () => {
      sheet.close();
      await ctx.act("member.add", { people: [...picked] }, "Added").catch((e) => toast(e.message));
    } }, "Add");
    fill(sheet.box, h("h2", {}, "Add members"),
      h("label", { class: "field" }, "Invite by phone number", h("div", { class: "inline" }, phone, byPhone)),
      others.length ? [h("h3", { class: "sec" }, "From your groups"),
        h("ul", { class: "people" }, others.map((p) => {
          const tick = h("span", { class: "tick" }, h("i", {}, icon("check")));
          return h("li", { role: "checkbox", "aria-checked": "false", "aria-label": p.name, style: "cursor:pointer", onclick: (e) => {
            picked.has(p.id) ? picked.delete(p.id) : picked.add(p.id);
            tick.classList.toggle("on", picked.has(p.id));
            e.currentTarget.setAttribute("aria-checked", String(picked.has(p.id)));
            add.disabled = !picked.size;
            add.textContent = picked.size ? `Add ${plural(picked.size, "person", "people")}` : "Add";
          } }, tick, avatar(p), h("span", { class: "name" }, p.name, h("small", {}, p.upi)));
        })), add] : null,
      h("p", { class: "fine", style: "margin-top:14px" }, "They join when they accept. Not on JiPay yet? Send them the invite link."));
  };
  const invite = () => inviteSheet(g.name, (rotate) => api(BASE, "invite.link", { group: g.id, rotate }), g.created_by === state.person.id);
  const invited = (g.invited || []).map((i) => h("li", {}, h("button", { class: "item", type: "button", onclick: () =>
    actionSheet(i.phone, "Invited, hasn't joined yet", [["Cancel invitation", () =>
      ctx.act("invite.cancel", { id: i.id }, "Invitation cancelled").catch((e) => toast(e.message)), "danger"]]) },
    h("span", { class: "appbadge pending" }, icon("clock")), h("span", { class: "name" }, i.phone, h("small", {}, "Invited")))));
  const tap = (m) => {
    if (!g.mine || m.id === g.me) return;
    actionSheet(m.name, m.upi, [["Remove from group", () => confirm(`Remove ${m.name} from ${g.name}?`) &&
      ctx.act("member.remove", { id: m.id }, "Removed").catch((e) => toast(e.message)), "danger"]]);
  };
  const friends = !!g.created_by;
  return h("div", { class: "screen" }, topBar(backButton(ctx.path("")), h("span", { style: "flex:1" })),
    h("div", { class: "body" },
      h("div", { class: "info-head" }, groupAvatar(g.members), h("h2", {}, g.name), h("p", {}, plural(members.length, "member"))),
      h("ul", { class: "list" },
        friends ? actionRow("plus", "Add members", null, addMembers) : null,
        friends ? actionRow("link", "Invite with link", "They join from it, signing up if they're new", invite) : null,
        members.map((m) => h("li", {}, h("button", { class: "item", type: "button", onclick: () => tap(m) }, avatar(m),
          h("span", { class: "name" }, m.id === g.me ? "You" : m.name,
            m.creator ? h("span", { class: "tag" }, "Made the group") : null,
            h("small", {}, m.upi || "No UPI ID"))))), invited),
      h("p", { class: "fine", style: "margin-top:18px" }, friends
        ? "Pay each other directly. When someone says they paid you, confirm it once the money is in your account."
        : "Pay the person owed directly. Only the person receiving money can confirm a payment.")));
}

function meScreen() {
  const p = state.person;
  const oldPin = pinInput("Current PIN", "current-password"), pin = pinInput("New PIN", "new-password"), pin2 = pinInput("New PIN again", "new-password");
  const change = h("button", { class: "btn ghost", style: "margin-top:14px" }, "Change PIN");
  change.addEventListener("click", async () => {
    try {
      pinsMatch(pin, pin2);
      await api(BASE, "pin.change", { old_pin: oldPin.value, pin: pin.value });
      oldPin.value = pin.value = pin2.value = "";
      toast("PIN changed");
    } catch (e) { toast(e.message); }
  });
  // The UPI apps on this phone, as Group info-style switch rows: Pay shows a button for each switched on
  // (Google Pay until someone changes it), plus copying for any other app.
  const rows = UPI_APPS.map(([key, app]) => {
    const sw = h("input", { type: "checkbox", class: "switch", "aria-label": app });
    sw.checked = p.apps.includes(key);
    sw.addEventListener("change", async () => {
      const apps = UPI_APPS.map(([k]) => k).filter((k, i) => rows[i].sw.checked);
      if (!apps.length) { sw.checked = true; return toast("Keep at least one app on"); }
      try { await api(BASE, "me.update", { apps }); toast(sw.checked ? `${app} added to Pay` : `${app} removed from Pay`); await load(); }
      catch (e) { sw.checked = !sw.checked; toast(e.message); }
    });
    return { sw, el: h("li", {}, h("label", { class: "switch-row" }, h("span", { class: `appbadge ${key}` }, app[0]),
      h("span", { class: "name" }, app), sw)) };
  });
  return plainScreen("Profile", "#",
    upiEditor({ base: BASE, name: p.name, upi: p.upi, checked: p.upi_checked, mine: true, upiLabel: "UPI ID (where people pay you)",
      onSave: async (name, upi, checked) => { await api(BASE, "me.update", { name, upi, upi_checked: checked }); toast("Saved"); await load(); } }),
    h("h3", { class: "sec" }, "UPI apps on this phone"), h("ul", { class: "list" }, rows.map((r) => r.el)),
    h("p", { class: "fine" }, "Pay shows a button for each. For any other app, Pay lets you copy the UPI ID and amount."),
    h("h3", { class: "sec" }, "Phone number"),
    h("label", { class: "field" }, "Your login",
      h("input", { type: "tel", class: "locked", value: p.phone.replace(/(\d{5})(\d{5})/, "$1 $2"), readonly: true, tabindex: "-1" })),
    h("p", { class: "fine" }, "This is how JiPay knows it's you. To change it, ask the server operator."),
    h("h3", { class: "sec" }, "PIN"),
    h("label", { class: "field" }, "Current PIN", oldPin), h("label", { class: "field" }, "New PIN", pin), h("label", { class: "field" }, "New PIN again", pin2), change,
    h("div", { class: "danger-zone" },
      h("p", { class: "fine" }, "Deleting removes your login. Your groups, expenses and history stay for everyone else. Open money still has to be settled first."),
      h("button", { class: "btn delete-account", onclick: deleteAccount }, "Delete account"),
      h("button", { class: "btn danger", style: "margin-top:10px", onclick: logout }, "Log out")));
}

async function logout() {
  await api(BASE, "logout", {}).catch(() => {});
  state = null;
  location.hash = "";
  render();
}

async function deleteAccount() {
  const pin = prompt("Enter your PIN to delete your account. This cannot be undone. Your groups and history stay for everyone else.");
  if (pin === null) return;
  try {
    await api(BASE, "me.delete", { pin });
  } catch (e) {
    return toast(e.message);
  }
  state = null;
  location.hash = "";
  render();
  toast("Account deleted");
}

function groupCtx(g) {
  const ctx = {
    base: BASE, state: g, me: g.me, back: "#", appUrl: location.origin,
    path: (sub) => `#g/${g.id}` + (sub ? "/" + sub : ""),
    menu: [["Group info", () => { location.hash = `#g/${g.id}/info`; }], ["Profile", () => { location.hash = "#me"; }]],
    async act(action, body, done, after) {
      try {
        await api(BASE, action, { group: g.id, ...body });
      } catch (e) {
        if (e.message === "login") { state = null; render(); }
        throw e;
      }
      if (done) toast(done);
      if (after) after();
      await load();
    },
    restore: async () => {
      await api(BASE, "group.unarchive", { group: g.id });
      toast("Group restored");
      await load();
    },
    // The sender records a claim; only the recipient can confirm it after checking their account.
    markPaid(payer, payee, amount, expense, utr) {
      if (payer !== g.me) return Promise.reject(new Error("Only the sender can mark a payment sent"));
      return ctx.act("payment.claim", { amount: rupeesInput(amount), expense, payee, utr },
        `Marked as sent. ${nameOf(g, payee)} will confirm when they receive it.`);
    },
  };
  return ctx;
}

async function render() {
  try {
    if (!state) {
      if (LINK && location.pathname !== "/") {
        const [, kind, token] = LINK;
        if (kind === "g") return void (await inviteScreen(token));
        return show(app, kind === "join" ? signupScreen(token) : kind === "m" ? await claimScreen(token) : await resetScreen(token));
      }
      return show(app, loginScreen());
    }
    const hash = location.hash.replace(/^#/, "");
    const m = /^g\/(\d+)(?:\/(.*))?$/.exec(hash);
    const g = m && state.groups.find((x) => x.id === Number(m[1]));
    if (hash === "me" || (g && m[2] === "me")) return show(app, meScreen());
    if (hash === "archived") return show(app, archivedScreenPage());
    if (hash === "new") return show(app, newGroupScreen());
    if (!g) return show(app, homeScreen());
    if (g.archived) return show(app, groupScreen(groupCtx(g), m[2] || ""));
    if (m[2] === "info") return show(app, infoScreen(g));
    show(app, groupScreen(groupCtx(g), m[2] || ""));
  } catch (e) {
    show(app, plainScreen("JiPay", null, h("p", { class: "intro" }, e.message),
      h("button", { class: "btn", onclick: () => { history.replaceState(null, "", "/"); render(); } }, "Go to login")));
  }
}

async function load(quiet) {
  const res = await fetch(`${BASE}/state`, { headers: { "X-Split": "1" } }).catch(() => null);
  if (!res) { if (!quiet) toast("Can't reach JiPay. Check your connection."); return; }
  if (res.status === 401) { state = null; if (!quiet) render(); return; }
  const fresh = await res.json();
  if (quiet && JSON.stringify(fresh) === JSON.stringify(state)) return;
  state = fresh;
  MY_APPS = state.person.apps;
  // A group invite opened while logged in: join it and open the group.
  if (LINK && LINK[1] === "g" && location.pathname !== "/") {
    try {
      const r = await api(BASE, "invite.join", { token: LINK[2] });
      history.replaceState(null, "", `/#g/${r.group}`);
      return load();
    } catch (e) { history.replaceState(null, "", "/"); toast(e.message); }
  }
  // An old link or signup link opened while already logged in: go straight to the app.
  if (LINK && location.pathname !== "/" && LINK[1] !== "pin") history.replaceState(null, "", "/");
  render();
}

syncThemeToggles();
window.addEventListener("hashchange", render);
// New messages and payments show up without a reload, as long as nothing is being typed or open.
setInterval(() => {
  const busy = document.querySelector(".sheet, .menu") || ["INPUT", "SELECT"].includes(document.activeElement.tagName);
  if (state && document.visibilityState === "visible" && !busy && !/split|new/.test(location.hash)) load(true);
}, 20000);
load();
