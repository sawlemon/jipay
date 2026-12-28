// Organiser's page (tailnet only): your groups, a new group, people and their links, your UPI ID. Inside a group it's the same screens members see, acting as you.
"use strict";

const BASE = "/api";
const app = document.getElementById("app");
let data = null;

function groupCtx(g) {
  const ctx = {
    base: BASE, admin: true, state: g, me: g.owner, back: "#", appUrl: new URL(data.invite_link).origin,
    path: (sub) => `#g/${g.id}` + (sub ? "/" + sub : ""),
    menu: [["Group info", () => { location.hash = `#g/${g.id}/people`; }]],
    act: (action, body, done, after) => act(action, { group: g.id, ...body }, done, after),
    // You paid someone: a claim until they confirm they received it, the same as for any member.
    markPaid: (payer, payee, amount, expense, utr) =>
      act("payment.claim", { group: g.id, payee, amount: rupeesInput(amount), expense, utr },
        `Marked as sent. ${nameOf(g, payee)} will confirm when they receive it.`),
  };
  g.me = g.owner;
  return ctx;
}

async function act(action, body, done, after) {
  const r = await api(BASE, action, body);
  if (done) toast(done);
  if (after) after(r);
  await load();
  return r;
}

function ownerSetup() {
  const o = data.owner;
  return h("div", { class: "screen" }, topBar(o.owner_upi ? backButton("#") : null, h("h1", {}, o.owner_upi ? "Your UPI ID" : "Welcome to split")),
    h("div", { class: "body" },
      h("p", { class: "fine" }, "Your name and the UPI ID friends can pay you on. Payment claims are confirmed by whoever receives the money."),
      upiEditor({ base: BASE, name: o.owner_name, upi: o.owner_upi, checked: !!o.owner_upi, mine: true,
                  onSave: (name, upi) => act("owner.save", { name, upi }, "Saved", () => { location.hash = "#"; }) })));
}

function groupRow(g) {
  const names = g.members.filter((m) => !m.removed).map((m) => m.name).join(", ");
  const owed = g.balances[g.owner].net;
  return h("li", { "data-group-row": `${g.name} ${names}`.toLowerCase() },
    h("a", { href: `#g/${g.id}` }, groupAvatar(g.members),
      h("span", { class: "name" }, g.name, h("small", {}, names)),
      owed ? h("span", { class: "val " + (owed > 0 ? "pos" : "neg") }, rupees(Math.abs(owed)), h("small", {}, owed > 0 ? "you're owed" : "you owe")) : null));
}

let showArchived = false;
function home() {
  const active = data.groups.filter((g) => !g.archived), archived = data.groups.filter((g) => g.archived);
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
  return h("div", { class: "screen" },
    largeHeader("JiPay"),
    h("div", { class: "body" },
      h("label", { class: "searchbar" }, icon("search"), query),
      h("ul", { class: "list" },
        h("li", {}, h("a", { href: "#people" }, h("span", { class: "appbadge", style: "background:#8e8e93" }, icon("people")),
          h("span", { class: "name" }, "People", h("small", {}, `${plural(data.people.length, "account")} · signup link, PIN resets`)))),
        h("li", {}, h("a", { href: "#you" }, h("span", { class: "appbadge", style: "background:#8e8e93" }, icon("person")),
          h("span", { class: "name" }, "Your UPI ID", h("small", {}, "Name and UPI ID friends pay you on"))))),
      h("h3", { class: "sec" }, "Group chats"),
      active.length ? [h("ul", { class: "list groups" }, active.map(groupRow)), noResults] : h("p", { class: "fine" }, "No groups yet. Start one below."),
      archived.length ? h("button", { class: "btn ghost small", style: "margin:16px auto 0;display:flex", onclick: () => { showArchived = !showArchived; render(); } },
        showArchived ? "Hide archived" : `View archived (${archived.length})`) : null,
      showArchived ? [h("h3", { class: "sec" }, "Archived"), h("ul", { class: "list groups" }, archived.map(groupRow))] : null),
    h("div", { class: "tabbar" },
      h("div", { class: "glassbar" },
        h("a", { class: "tab on", href: "#" }, icon("home"), "Groups"),
        h("a", { class: "tab", href: "#people" }, icon("people"), "People")),
      h("a", { class: "fab", href: "#new", "aria-label": "New group" }, icon("plus"))));
}

function nameGroup() {
  const me = { id: 0, name: data.owner.owner_name || "You" };
  const name = h("input", { class: "underline", type: "text", maxlength: 30, placeholder: "Enter group name", "aria-label": "Group name" });
  const next = h("button", { class: "btn", type: "button", disabled: true }, "Next");
  name.addEventListener("input", () => {
    document.querySelector(".name-count")?.replaceChildren(`${name.value.length}/30`);
    next.disabled = !name.value.trim();
  });
  const go = () => !next.disabled && act("group.create", { name: name.value }, null, (r) => { location.hash = `#g/${r.id}/people`; })
    .catch((e) => toast(e.message));
  name.addEventListener("keydown", (ev) => ev.key === "Enter" && go());
  next.addEventListener("click", go);
  setTimeout(() => name.focus(), 50);
  return h("div", { class: "screen" }, topBar(backButton("#"), h("h1", {}, "Name your group")),
    h("div", { class: "body" },
      h("div", { class: "group-field" }, name),
      h("p", { class: "name-count" }, `${name.value.length}/30`),
      h("p", { style: "margin-top:28px" }, "1 member"), h("div", { class: "members" }, h("div", {}, avatar(me), me.name)),
      h("p", { class: "fine" }, "Next, add people by name and UPI ID. Each gets a private link.")),
    h("div", { class: "bottom" }, next));
}

// Group info, like Google Pay's: the group, Add members, who's in it, settings. Tap someone for their actions.
function peopleScreen(g) {
  const ctx = groupCtx(g);
  const members = g.members.filter((m) => !m.removed);
  const inGroup = new Set(members.filter((m) => m.person_id).map((m) => m.person_id));
  const others = data.people.filter((p) => !inGroup.has(p.id));

  const addMembers = () => {
    if (!others.length) {
      return actionSheet("Add members", data.people.length ? "Everyone with an account is already here." : "No one has an account yet.",
        [["Share signup link", () => shareOrCopy(`Join me on JiPay to share bills and pay with any UPI app: ${data.invite_link}`)]]);
    }
    const picked = new Set();
    const sheet = openSheet();
    const add = h("button", { class: "btn", disabled: true, onclick: () => { sheet.close();
      act("member.add", { group: g.id, people: [...picked] }, "Added").catch((e) => toast(e.message)); } }, "Add");
    fill(sheet.box, h("h2", {}, "Add members"),
      h("ul", { class: "people" }, others.map((p) => {
        const tick = h("span", { class: "tick" }, h("i", {}, icon("check")));
        return h("li", { role: "checkbox", "aria-checked": "false", "aria-label": p.name, style: "cursor:pointer", onclick: (e) => {
          picked.has(p.id) ? picked.delete(p.id) : picked.add(p.id);
          tick.classList.toggle("on", picked.has(p.id));
          e.currentTarget.setAttribute("aria-checked", String(picked.has(p.id)));
          add.disabled = !picked.size;
          add.textContent = picked.size ? `Add ${plural(picked.size, "person", "people")}` : "Add";
        } }, tick, avatar(p), h("span", { class: "name" }, p.name, h("small", {}, p.upi)));
      })),
      add,
      h("button", { class: "btn ghost", style: "margin-top:10px", onclick: () => shareOrCopy(`Join me on JiPay to share bills and pay with any UPI app: ${data.invite_link}`) },
        "Someone new? Share signup link"));
  };

  const memberActions = (m) => {
    if (m.is_owner) return;
    const legacy = !m.person_id;
    const actions = [];
    if (legacy) {
      actions.push(["Send setup link", () => shareOrCopy(`Set up your JiPay account for ${g.name}, then just open split.sawlemon.fyi: ${m.link}`)]);
      actions.push(["Edit name and UPI ID", () => {
        const sheet = openSheet();
        fill(sheet.box, h("h2", {}, m.name), upiEditor({ base: BASE, name: m.name, upi: m.upi, checked: m.upi_checked, bankName: m.bank_name,
          onSave: async (name, upi, checked) => { await act("member.update", { id: m.id, name, upi, upi_checked: checked }, "Saved"); sheet.close(); } }));
      }, "ghost"]);
    }
    actions.push(["Remove from group", () => confirm(`Remove ${m.name} from ${g.name}?`) &&
      act("member.remove", { id: m.id }, "Removed").catch((e) => toast(e.message)), "danger"]);
    actionSheet(m.name, legacy ? "Hasn't set up an account yet" : m.upi, actions);
  };

  const inviteByPhone = () => {
    const sheet = openSheet();
    const phone = h("input", { type: "tel", inputmode: "tel", maxlength: 16, placeholder: "98765 43210" });
    const go = h("button", { class: "btn small", type: "button", onclick: async () => {
      go.disabled = true;
      try { await act("invite.phone", { group: g.id, phone: phone.value }, "Invited. They'll see it when they open JiPay."); sheet.close(); }
      catch (e) { toast(e.message); } finally { go.disabled = false; }
    } }, "Invite");
    fill(sheet.box, h("h2", {}, "Invite by phone number"),
      h("label", { class: "field" }, "Phone number", h("div", { class: "inline" }, phone, go)),
      h("p", { class: "fine" }, "If they have a JiPay account they'll see the invitation and can join. If not, send them the invite link."));
  };
  const invite = () => inviteSheet(g.name, (rotate) => api(BASE, "invite.link", { group: g.id, rotate }), true);
  const invited = (g.invited || []).map((i) => h("li", {}, h("button", { class: "item", type: "button", onclick: () =>
    actionSheet(i.phone, "Invited, hasn't joined yet", [["Cancel invitation", () =>
      act("invite.cancel", { group: g.id, id: i.id }, "Invitation cancelled").catch((e) => toast(e.message)), "danger"]]) },
    h("span", { class: "appbadge pending" }, icon("clock")), h("span", { class: "name" }, i.phone, h("small", {}, "Invited")))));

  return h("div", { class: "screen" }, topBar(backButton(ctx.path("")), h("span", { style: "flex:1" })),
    h("div", { class: "body" },
      h("div", { class: "info-head" }, groupAvatar(g.members), h("h2", {}, g.name), h("p", {}, plural(members.length, "member"))),
      h("ul", { class: "list" },
        actionRow("plus", "Add members", null, addMembers),
        actionRow("send", "Invite by phone number", null, inviteByPhone),
        actionRow("link", "Invite with link", "They join from it, signing up if they're new", invite),
        members.map((m) => h("li", {}, h("button", { class: "item", type: "button", onclick: () => memberActions(m) }, avatar(m),
          h("span", { class: "name" }, m.is_owner ? "You" : m.name, !m.is_owner && !m.person_id ? h("span", { class: "tag" }, "Not set up") : null,
            h("small", {}, m.upi || "No UPI ID"))))), invited),
      h("h3", { class: "sec" }, "Settings"),
      h("ul", { class: "list" }, actionRow("archive", g.archived ? "Restore group" : "Archive group", null, () =>
        act("group.update", { id: g.id, archived: !g.archived }, g.archived ? "Restored" : "Archived", () => { location.hash = "#"; })
          .catch((e) => toast(e.message)), g.archived ? "" : "danger"))));
}

// Everyone with an account. Tap someone to edit them or reset a forgotten PIN.
const isMe = (p) => String(p.id) === String(data.owner.owner_person || "");

function allPeopleScreen() {
  const invite = data.invite_link;
  const share = () => shareOrCopy(`Join me on JiPay to share bills and pay with any UPI app: ${invite}`);
  const personActions = (p) => actionSheet(p.name, `${p.phone.replace(/(\d{5})(\d{5})/, "$1 $2")} · ${p.upi}`, [
    ["Edit details", () => {
      const sheet = openSheet();
      const phone = h("input", { type: "tel", inputmode: "tel", value: p.phone });
      fill(sheet.box, h("h2", {}, p.name), upiEditor({ base: BASE, name: p.name, upi: p.upi, checked: p.upi_checked, upiLabel: "UPI ID",
        extra: [h("label", { class: "field" }, "Phone number (their login)", phone)],
        onSave: async (name, upi, checked) => { await act("person.update", { id: p.id, name, upi, upi_checked: checked, phone: phone.value }, "Saved"); sheet.close(); } }));
    }],
    ["Reset PIN", () => confirm(`Reset ${p.name}'s PIN? They're logged out until they set a new one.`) &&
      act("person.reset", { id: p.id }, null).then((r) => shareOrCopy(`Set a new JiPay PIN here: ${r.link}`)).catch((e) => toast(e.message)), "ghost"],
    // The organiser's own phone account: links it to them in every group they run, so they can log in on
    // their phone with their number and PIN like anyone else.
    isMe(p) ? null : ["This is me", () => confirm(`Use ${p.name}'s account as you in all your groups? You can then log in on your phone with that number and PIN.`) &&
      act("owner.link", { id: p.id }, "Linked. Log in on your phone with that number.").catch((e) => toast(e.message)), "ghost"],
  ].filter(Boolean));
  return h("div", { class: "screen" }, topBar(backButton("#"), h("h1", {}, "People")),
    h("div", { class: "body" },
      h("ul", { class: "list" },
        actionRow("share", "Share signup link", "Anyone with it can make an account", share),
        actionRow("link", "Copy signup link", null, () => navigator.clipboard.writeText(invite).then(() => toast("Link copied"), () => toast("Couldn't copy")))),
      h("h3", { class: "sec" }, plural(data.people.length, "person", "people")),
      data.people.length ? h("ul", { class: "list" }, data.people.map((p) => h("li", {},
        h("button", { class: "item", type: "button", onclick: () => personActions(p) }, avatar(p),
          h("span", { class: "name" }, p.name, isMe(p) ? h("span", { class: "tag" }, "You") : null, p.locked ? h("span", { class: "tag" }, "Locked") : null,
            h("small", {}, p.groups.length ? p.groups.join(", ") : "Not in a group yet"))))))
        : h("p", { class: "fine" }, "No one yet. Share the signup link."),
      h("ul", { class: "list", style: "margin-top:12px" }, actionRow("archive", "Turn off signup link", "Makes a new one; the old link stops working", () =>
        confirm("Make a new signup link? The old one stops working.") && act("invite.rotate", {}, "New link made").catch((e) => toast(e.message)), "danger"))));
}

function render() {
  if (!data) return;
  const hash = location.hash.replace(/^#/, "");
  if (!data.owner.owner_upi || hash === "you") return show(app, ownerSetup());
  if (hash === "new") return show(app, nameGroup());
  if (hash === "people") return show(app, allPeopleScreen());
  const m = /^g\/(\d+)(?:\/(.*))?$/.exec(hash);
  const g = m && data.groups.find((x) => x.id === Number(m[1]));
  if (!g) return show(app, home());
  if (m[2] === "people") return show(app, peopleScreen(g));
  show(app, groupScreen(groupCtx(g), m[2] || ""));
}

async function load(quiet) {
  try {
    const fresh = await getState(BASE);
    if (quiet && JSON.stringify(fresh) === JSON.stringify(data)) return;
    data = fresh;
    // Once linked ("This is me"), the organiser's own pick of UPI apps.
    MY_APPS = (data.people.find((p) => String(p.id) === String(data.owner.owner_person || "")) || {}).apps || ["gpay"];
    render();
  } catch (e) { if (!quiet) fill(app, h("p", { class: "intro" }, e.message)); }
}

syncThemeToggles();
window.addEventListener("hashchange", render);
setInterval(() => {
  const busy = document.querySelector(".sheet, .menu") || ["INPUT", "SELECT"].includes(document.activeElement.tagName);
  if (document.visibilityState === "visible" && !busy && !/split|new|you|people/.test(location.hash)) load(true);
}, 20000);
load();
