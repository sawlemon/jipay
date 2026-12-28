//! split web server (Rust port of server/split-server.py). One binary, two roles,
//! each run as its own container (SPLIT_ROLE):
//!
//!   admin   split.home.sawlemon.fyi, tailnet only, behind Caddy's login.
//!             GET  /  GET /api/state  POST /api/<action>   (see ADMIN_ACTIONS)
//!   public  split.sawlemon.fyi through the Cloudflare Tunnel.
//!             GET  / /join/<code> /g/<invite> /m/<token> /pin/<reset>   the app page
//!             GET  /api/state                          the logged-in person and their groups
//!             POST /api/<action>                       OPEN / PERSON / GROUP actions
//!           A login is an HttpOnly cookie holding a random token (only its hash is stored), kept a year.
//!
//! Both serve /static/* and /healthz. Writes must be JSON, carry X-Split: 1 and come from the
//! role's own origin (SPLIT_ORIGIN). Data is one SQLite file (SPLIT_DB) shared by both containers.

mod db;
mod ledger;
mod upi;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Map, Value};

use db::{Invalid, MemberRow, PersonRow};
use ledger::How;

const COOKIE: &str = "split_session";

struct Config {
    role: String, // "admin" | "public"
    db_path: PathBuf,
    site: PathBuf,
    origin: String,
    public_base: String,
    bind: String, // "host:port"
}

impl Config {
    fn from_env() -> Self {
        let role = std::env::var("SPLIT_ROLE").unwrap_or_else(|_| "admin".into());
        let db_path = std::env::var("SPLIT_DB")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(std::env::var("HOME").unwrap_or_default()).join("split/split.db"));
        let site = std::env::var("SPLIT_SITE")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("site"));
        let origin = std::env::var("SPLIT_ORIGIN").unwrap_or_else(|_| {
            if role == "admin" {
                "https://split.home.sawlemon.fyi".into()
            } else {
                "https://split.sawlemon.fyi".into()
            }
        });
        let public_base =
            std::env::var("SPLIT_PUBLIC_BASE").unwrap_or_else(|_| "https://split.sawlemon.fyi".into());
        let bind = std::env::var("SPLIT_BIND").unwrap_or_else(|_| "127.0.0.1:8078".into());
        Config { role, db_path, site, origin, public_base, bind }
    }
    fn is_admin(&self) -> bool {
        self.role == "admin"
    }
}

// ---------------------------------------------------------------------------
// Rate limiter: per-client budget (public role only).
// ---------------------------------------------------------------------------

struct Limiter {
    inner: Mutex<HashMap<(String, String), Vec<Instant>>>,
}

impl Limiter {
    fn new() -> Self {
        Limiter { inner: Mutex::new(HashMap::new()) }
    }
    fn allow(&self, key: (&str, &str), limit: usize, window: Duration) -> bool {
        let now = Instant::now();
        let mut hits = self.inner.lock().unwrap();
        let k = (key.0.to_string(), key.1.to_string());
        let recent: Vec<Instant> = hits
            .get(&k)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|t| now.duration_since(*t) < window)
            .collect();
        if recent.len() >= limit {
            hits.insert(k, recent);
            return false;
        }
        let mut recent = recent;
        recent.push(now);
        let over = hits.len() > 10_000;
        hits.insert(k, recent);
        if over {
            hits.retain(|_, v| {
                v.last().is_some_and(|t| now.duration_since(*t) < Duration::from_secs(3600))
            });
        }
        true
    }
}

// ---------------------------------------------------------------------------
// JSON body helpers (mirror the Python server's loose typing).
// ---------------------------------------------------------------------------

fn get_str<'a>(b: &'a Value, key: &str) -> Option<&'a str> {
    b.get(key).and_then(|v| v.as_str())
}
fn get_bool(b: &Value, key: &str) -> Option<bool> {
    b.get(key).and_then(|v| v.as_bool())
}
#[allow(dead_code)]
fn req_str(b: &Value, key: &str) -> Result<String, Invalid> {
    match b.get(key) {
        Some(Value::String(s)) => Ok(s.clone()),
        Some(Value::Null) | None => Ok(String::new()),
        Some(_) => Err(Invalid(format!("Bad request: {key} must be text"))),
    }
}
// Python ints() accepts ints, numeric strings; rejects bools/lists/floats with fractions.
fn ints(values: Vec<Value>) -> Result<Vec<i64>, Invalid> {
    let mut out = Vec::with_capacity(values.len());
    for v in &values {
        match v {
            Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    out.push(i);
                } else if let Some(u) = n.as_u64() {
                    out.push(u as i64);
                } else {
                    // float like 1.0 -> int() works in Python; 1.5 truncates too.
                    return Err(Invalid("Bad request".into()));
                }
            }
            Value::String(s) => match s.trim().parse::<i64>() {
                Ok(i) => out.push(i),
                Err(_) => return Err(Invalid("Bad request".into())),
            },
            _ => return Err(Invalid("Bad request".into())),
        }
    }
    Ok(out)
}
fn one_int(b: &Value, key: &str) -> Result<i64, Invalid> {
    let v = b.get(key).cloned().unwrap_or(Value::Null);
    Ok(ints(vec![v])?[0])
}
fn money(value: &Value) -> Result<i64, Invalid> {
    let text = match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return Err(Invalid("Bad request".into())),
    };
    match ledger::paise(&text) {
        Ok(v) => Ok(v),
        Err(e) => {
            // Python: Invalid(str(exc).capitalize())
            let mut out = String::new();
            let mut chars = e.chars();
            if let Some(f) = chars.next() {
                out.extend(f.to_uppercase());
                out.push_str(chars.as_str());
            }
            Err(Invalid(out))
        }
    }
}

fn split_values(body: &Value) -> Result<(How, Option<Vec<f64>>), Invalid> {
    let how_s = get_str(body, "how").unwrap_or("equal");
    let how = match how_s {
        "equal" => How::Equal,
        "exact" => How::Exact,
        "shares" => How::Shares,
        "percent" => How::Percent,
        other => {
            // Python passes unknown `how` through to ledger.split -> ValueError there.
            // Return a sentinel error with the same message shape.
            return Err(Invalid(format!("Unknown split '{other}'")));
        }
    };
    let values = body.get("values");
    if how == How::Equal || values.is_none() || values == Some(&Value::Null) {
        return Ok((how, None));
    }
    let values = values.unwrap();
    let arr = values.as_array().ok_or_else(|| Invalid("Bad request".into()))?;
    if how == How::Exact {
        let mut out = Vec::with_capacity(arr.len());
        for v in arr {
            let s = match v {
                Value::String(s) => s.trim().to_string(),
                Value::Number(n) => n.to_string(),
                Value::Null => String::new(),
                _ => return Err(Invalid("Bad request".into())),
            };
            if s.is_empty() || s == "0" {
                out.push(0.0);
            } else {
                out.push(money(v)? as f64);
            }
        }
        return Ok((how, Some(out)));
    }
    let mut nums = Vec::with_capacity(arr.len());
    for v in arr {
        let n = match v {
            Value::Null => 0.0,
            Value::Number(n) => n.as_f64().ok_or_else(|| Invalid("Shares and percentages are numbers".into()))?,
            Value::String(s) => {
                if s.trim().is_empty() {
                    0.0
                } else {
                    s.trim().parse::<f64>().map_err(|_| Invalid("Shares and percentages are numbers".into()))?
                }
            }
            Value::Bool(_) => return Err(Invalid("Shares and percentages are numbers".into())),
            _ => return Err(Invalid("Shares and percentages are numbers".into())),
        };
        nums.push(n);
    }
    if nums.iter().any(|n| !n.is_finite()) {
        return Err(Invalid("Shares and percentages must be finite numbers".into()));
    }
    Ok((how, Some(nums)))
}

fn expense_ref(body: &Value) -> Result<Option<i64>, Invalid> {
    match body.get("expense") {
        None | Some(Value::Null) => Ok(None),
        Some(v) if v.as_str() == Some("") => Ok(None),
        Some(_) => Ok(Some(one_int(body, "expense")?)),
    }
}

fn vpa_check(body: &Value) -> Value {
    let raw = body.get("upi").and_then(|v| v.as_str()).unwrap_or("");
    let (vpa, error, warning) = upi::check_vpa(raw);
    json!({
        "vpa": vpa,
        "error": error,
        "warning": warning,
        "check_link": vpa.as_ref().map(|v| upi::check_link(v)),
    })
}

// ---------------------------------------------------------------------------
// State views (JSON). Mirrors db.py member_view / person_state / admin_state.
// ---------------------------------------------------------------------------

fn balance_json(b: &ledger::Balance) -> Value {
    json!({
        "paid": b.paid, "share": b.share, "sent": b.sent, "received": b.received,
        "pending_out": b.pending_out, "pending_in": b.pending_in, "net": b.net,
    })
}

fn member_full_json(m: &MemberRow) -> Value {
    json!({
        "id": m.id, "group_id": m.group_id, "name": m.name, "upi": m.upi,
        "upi_checked": m.upi_checked as i64, "bank_name": m.bank_name,
        "token": m.token, "is_owner": m.is_owner as i64, "removed": m.removed as i64,
        "person_id": m.person_id, "created_at": m.created_at,
    })
}

fn public_member_json(m: &MemberRow, creator: bool) -> Value {
    json!({
        "id": m.id, "name": m.name, "upi": m.upi,
        "upi_checked": m.upi_checked as i64, "bank_name": m.bank_name,
        "is_owner": m.is_owner as i64, "removed": m.removed as i64,
        "person_id": m.person_id, "creator": creator,
    })
}

#[allow(dead_code)]
fn expense_json(e: &db::ExpenseRow, group_id: i64) -> Value {
    let shares: Map<String, Value> =
        e.shares.iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
    let status: Map<String, Value> = e
        .status
        .iter()
        .map(|(k, (paid, pending))| {
            (k.to_string(), json!({"paid": paid, "pending": pending}))
        })
        .collect();
    json!({
        "id": e.id, "group_id": group_id, "description": e.description,
        "amount": e.amount, "paid_by": e.paid_by, "spent_on": e.spent_on,
        "how": e.how, "created_by": e.created_by, "created_at": e.created_at,
        "deleted": 0, "shares": shares, "status": status,
    })
}

#[allow(dead_code)]
fn payment_json(p: &db::PaymentRow, group_id: i64) -> Value {
    json!({
        "id": p.id, "group_id": group_id, "payer": p.payer,
        "payee": p.payee, "amount": p.amount, "status": p.status, "utr": p.utr,
        "source": p.source, "bank_ref": null, "expense_id": p.expense_id,
        "created_at": p.created_at, "updated_at": p.updated_at,
    })
}

/// Build the group_state JSON exactly as Python's dict(row) did (all columns),
/// optionally hiding member tokens (member_view) and adding links (admin_state).
fn group_state_json(
    conn: &Connection,
    gid: i64,
    public_base: &str,
    mode: ViewMode,
    me: Option<&MemberRow>,
) -> Result<Value, Invalid> {
    let st = db::group_state(conn, gid)?;
    let g = &st.group;

    let names: HashMap<i64, &MemberRow> = st.members.iter().map(|m| (m.id, m)).collect();

    let mut out = Map::new();
    out.insert("id".into(), json!(g.id));
    out.insert("name".into(), json!(g.name));
    out.insert("archived".into(), json!(g.archived));
    out.insert("created_at".into(), json!(g.created_at));
    out.insert("owner".into(), json!(st.owner));
    out.insert("created_by".into(), json!(g.created_by));

    // members
    let members: Vec<Value> = match mode {
        ViewMode::Admin => st
            .members
            .iter()
            .map(|m| {
                let mut v = member_full_json(m);
                if let Value::Object(ref mut map) = v {
                    let token = map.remove("token").and_then(|t| t.as_str().map(|s| s.to_string()));
                    if let Some(tok) = token {
                        map.insert("link".into(), json!(format!("{public_base}/m/{tok}")));
                    }
                }
                v
            })
            .collect(),
        ViewMode::Member => {
            let creator = g.created_by;
            st.members
                .iter()
                .map(|m| public_member_json(m, creator.is_some() && m.person_id == creator))
                .collect()
        }
        ViewMode::Raw => st.members.iter().map(member_full_json).collect(),
    };
    out.insert("members".into(), Value::Array(members));

    // expenses: Python dict(row) -> all expense columns + shares + status.
    let expenses: Vec<Value> = st
        .expenses
        .iter()
        .map(|e| {
            let shares: Map<String, Value> =
                e.shares.iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
            let status: Map<String, Value> = e
                .status
                .iter()
                .map(|(k, (paid, pending))| (k.to_string(), json!({"paid": paid, "pending": pending})))
                .collect();
            json!({
                "id": e.id, "group_id": g.id, "description": e.description,
                "amount": e.amount, "paid_by": e.paid_by, "spent_on": e.spent_on,
                "how": e.how, "created_by": e.created_by, "created_at": e.created_at,
                "deleted": 0, "shares": shares, "status": status,
            })
        })
        .collect();
    out.insert("expenses".into(), Value::Array(expenses));

    let payments: Vec<Value> = st
        .payments
        .iter()
        .map(|p| {
            json!({
                "id": p.id, "group_id": g.id, "payer": p.payer, "payee": p.payee,
                "amount": p.amount, "status": p.status, "utr": p.utr, "source": p.source,
                "bank_ref": null, "expense_id": p.expense_id,
                "created_at": p.created_at, "updated_at": p.updated_at,
            })
        })
        .collect();
    out.insert("payments".into(), Value::Array(payments));

    let messages: Vec<Value> = st
        .messages
        .iter()
        .map(|m| {
            json!({
                "id": m.id, "group_id": g.id, "member_id": m.member_id,
                "body": m.body, "created_at": m.created_at,
            })
        })
        .collect();
    out.insert("messages".into(), Value::Array(messages));

    let balances: Map<String, Value> =
        st.balances.iter().map(|(k, v)| (k.to_string(), balance_json(v))).collect();
    out.insert("balances".into(), Value::Object(balances));

    // transfers (with member pay links when applicable)
    let transfers: Vec<Value> = st
        .transfers
        .iter()
        .map(|(payer, payee, amount, pending)| {
            let mut t = json!({
                "payer": payer, "payee": payee, "amount": amount, "pending": pending,
            });
            if mode == ViewMode::Member {
                if let Some(me_row) = me {
                    let payee_row = names.get(payee);
                    let due = amount - pending;
                    let pay_link = match payee_row {
                        Some(pr) if *payer == me_row.id && pr.upi.is_some() && due > 0 => Some(upi::pay_link(
                            pr.upi.as_deref().unwrap_or(""),
                            &pr.name,
                            Some(due),
                            Some(&format!("{} via JiPay", g.name)),
                        )),
                        _ => None,
                    };
                    let ios_links: Vec<Value> = match &pay_link {
                        Some(link) => upi::app_links(link)
                            .into_iter()
                            .map(|(app, l)| json!([app, l]))
                            .collect(),
                        None => vec![],
                    };
                    if let Value::Object(ref mut map) = t {
                        map.insert("pay_link".into(), json!(pay_link));
                        map.insert("ios_links".into(), Value::Array(ios_links));
                    }
                }
            }
            t
        })
        .collect();
    out.insert("transfers".into(), Value::Array(transfers));

    let invited: Vec<Value> = st
        .invited
        .iter()
        .map(|(id, phone)| json!({"id": id, "phone": phone}))
        .collect();
    out.insert("invited".into(), Value::Array(invited));

    if mode == ViewMode::Member {
        if let Some(me_row) = me {
            out.insert("me".into(), json!(me_row.id));
            let mine = g.created_by.is_some() && me_row.person_id == g.created_by;
            out.insert("mine".into(), json!(mine));
            let check_link = names
                .get(&me_row.id)
                .and_then(|r| r.upi.as_ref())
                .map(|u| upi::check_link(u));
            out.insert("check_link".into(), json!(check_link));
        }
    }

    Ok(Value::Object(out))
}

#[derive(Clone, Copy, PartialEq)]
enum ViewMode {
    Raw,
    Member,
    Admin,
}

fn public_person_json(p: &PersonRow) -> Value {
    let apps = p
        .apps
        .clone()
        .unwrap_or_else(|| "gpay".into())
        .split(',')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect::<Vec<_>>();
    json!({
        "id": p.id, "name": p.name, "phone": p.phone, "upi": p.upi,
        "upi_checked": p.upi_checked as i64, "apps": apps,
    })
}

fn person_state(conn: &Connection, p: &PersonRow, public_base: &str) -> Result<Value, Invalid> {
    let memberships = db::memberships(conn, p.id);
    let mut groups = Vec::new();
    for m in &memberships {
        groups.push(group_state_json(conn, m.group_id, public_base, ViewMode::Member, Some(m))?);
    }
    let invitations: Vec<Value> = db::my_invitations(conn, p)
        .into_iter()
        .map(|(id, group, by)| json!({"id": id, "group": group, "by": by}))
        .collect();
    Ok(json!({
        "person": public_person_json(p),
        "groups": groups,
        "invitations": invitations,
    }))
}

fn admin_state(conn: &Connection, public_base: &str) -> Result<Value, Invalid> {
    // Organiser's groups only (those with an owner member row).
    let gids: Vec<i64> = {
        let mut stmt = conn
            .prepare(
                "SELECT id FROM groups g WHERE EXISTS (SELECT 1 FROM members WHERE group_id=g.id AND is_owner=1) \
                 ORDER BY archived, id DESC",
            )
            .unwrap();
        let rows = stmt.query_map([], |r| r.get::<_, i64>(0)).unwrap();
        rows.filter_map(|r| r.ok()).collect()
    };
    let mut groups = Vec::new();
    for gid in gids {
        groups.push(group_state_json(conn, gid, public_base, ViewMode::Admin, None)?);
    }

    let people_rows: Vec<PersonRow> = {
        let mut stmt = conn
            .prepare("SELECT * FROM people ORDER BY name COLLATE NOCASE")
            .unwrap();
        let rows = stmt.query_map([], PersonRow::from_row_public).unwrap();
        rows.filter_map(|r| r.ok()).collect()
    };
    let mut people = Vec::new();
    for p in &people_rows {
        let mut row = public_person_json(p);
        let gnames: Vec<String> = {
            let mut stmt = conn
                .prepare(
                    "SELECT g.name FROM members m JOIN groups g ON g.id=m.group_id WHERE m.person_id=? AND m.removed=0 ORDER BY g.id",
                )
                .unwrap();
            let rows = stmt
                .query_map(rusqlite::params![p.id], |r| r.get::<_, String>(0))
                .unwrap();
            rows.filter_map(|r| r.ok()).collect()
        };
        let locked: bool = conn
            .query_row(
                "SELECT failed, locked_until FROM pin_tries WHERE phone=?",
                rusqlite::params![p.phone],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?)),
            )
            .optional()
            .ok()
            .flatten()
            .is_some_and(|(failed, locked_until)| failed >= 20 || locked_until > now_ts());
        if let Value::Object(ref mut map) = row {
            map.insert("groups".into(), json!(gnames));
            map.insert("locked".into(), json!(locked));
        }
        people.push(row);
    }

    let mut owner: Map<String, Value> = db::settings(conn)
        .into_iter()
        .filter(|(k, _)| k != "invite_code")
        .map(|(k, v)| (k, json!(v)))
        .collect();
    // Python: settings values are strings; {} if empty.
    let _ = &mut owner;

    Ok(json!({
        "owner": Value::Object(owner),
        "groups": groups,
        "people": people,
        "invite_link": format!("{public_base}/join/{}", db::invite_code(conn, false)),
    }))
}

fn now_ts() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

// ---------------------------------------------------------------------------
// HTTP plumbing
// ---------------------------------------------------------------------------

struct Ctx {
    cfg: Arc<Config>,
    limiter: Arc<Limiter>,
}

#[derive(Clone, Copy, PartialEq)]
enum Role {
    Admin,
    Public,
}

struct Request {
    method: String,
    path: String, // without query
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    remote: String,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    fn client_ip(&self) -> String {
        self.header("CF-Connecting-IP")
            .unwrap_or(&self.remote)
            .to_string()
    }
    fn cookie(&self) -> Option<String> {
        let raw = self.header("Cookie")?;
        for part in raw.split(';') {
            let part = part.trim();
            if let Some(v) = part.strip_prefix(&format!("{COOKIE}=")) {
                // SimpleCookie semantics: strip surrounding quotes if present.
                let v = v.trim_matches('"');
                return Some(v.to_string());
            }
        }
        None
    }
}

struct Response {
    status: u16,
    body: Vec<u8>,
    content_type: String,
    extra_headers: Vec<(String, String)>,
}

impl Response {
    fn json(status: u16, value: &Value) -> Self {
        Response {
            status,
            body: serde_json::to_vec(value).unwrap_or_default(),
            content_type: "application/json".into(),
            extra_headers: vec![],
        }
    }
    fn text(status: u16, body: Vec<u8>, content_type: &str) -> Self {
        Response { status, body, content_type: content_type.into(), extra_headers: vec![] }
    }
    fn error(status: u16, msg: &str) -> Self {
        Response::json(status, &json!({"error": msg}))
    }
}

const SECURITY_HEADERS: [(&str, &str); 5] = [
    (
        "Content-Security-Policy",
        "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; \
         connect-src 'self'; manifest-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
    ),
    ("Referrer-Policy", "no-referrer"),
    ("X-Content-Type-Options", "nosniff"),
    ("X-Robots-Tag", "noindex, nofollow"),
    ("Cache-Control", "no-store"),
];

fn send_response(stream: &mut std::net::TcpStream, req_method: &str, resp: Response, cfg: &Config) {
    let reason = match resp.status {
        200 => "OK",
        201 => "Created",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        413 => "Payload Too Large",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        _ => "OK",
    };
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\n",
        resp.status, reason, resp.content_type, resp.body.len()
    );
    if cfg.origin.starts_with("https://") {
        head.push_str("Strict-Transport-Security: max-age=31536000\r\n");
    }
    for (k, v) in SECURITY_HEADERS {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    for (k, v) in &resp.extra_headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    let _ = stream.write_all(head.as_bytes());
    if req_method != "HEAD" {
        let _ = stream.write_all(&resp.body);
    }
    let _ = stream.flush();
}

fn session_cookie(cfg: &Config, token: &str, days: i64) -> (String, String) {
    let secure = if cfg.origin.starts_with("https://") { "; Secure" } else { "" };
    (
        "Set-Cookie".into(),
        format!("{COOKIE}={token}; Path=/; Max-Age={}; HttpOnly; SameSite=Lax{secure}", days * 86400),
    )
}

fn is_link_path(path: &str) -> bool {
    // ^/(m|join|pin|g)/([A-Za-z0-9_-]{8,64})$
    let rest = match path.strip_prefix('/') {
        Some(r) => r,
        None => return false,
    };
    let Some((kind, token)) = rest.split_once('/') else { return false };
    matches!(kind, "m" | "join" | "pin" | "g")
        && (8..=64).contains(&token.len())
        && token.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn safe_log_path(path: &str) -> String {
    let decoded = percent_decode(path.split('?').next().unwrap_or(path));
    let cleaned: String = decoded
        .chars()
        .map(|c| if c.is_control() || c.is_whitespace() { '?' } else { c })
        .collect();
    // Redact /(m|join|pin|g)/<token...>
    for kind in ["m", "join", "pin", "g"] {
        let needle = format!("/{kind}/");
        if let Some(idx) = cleaned.find(&needle) {
            let mut out = cleaned[..idx].to_string();
            out.push_str(&format!("/{kind}/<redacted>"));
            // Keep anything after the token segment? Python LOG_LINK.sub replaces /(kind)/.* entirely.
            return out;
        }
    }
    cleaned
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            ) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---------------------------------------------------------------------------
// Routing
// ---------------------------------------------------------------------------

fn handle(ctx: &Arc<Ctx>, req: Request) -> Response {
    let method = req.method.clone();
    let log_path = safe_log_path(&req.path);
    let resp = dispatch(ctx, &req);
    eprintln!(
        "{} {} {} {}",
        chrono::Local::now().format("%Y-%m-%dT%H:%M:%S"),
        method,
        log_path,
        resp.status
    );
    resp
}

fn dispatch(ctx: &Arc<Ctx>, req: &Request) -> Response {
    let cfg = &ctx.cfg;
    let path = req.path.as_str();
    let method = req.method.as_str();

    // Rate limit (public only, all methods) — Python checks in do_GET/do_POST.
    if !cfg.is_admin() {
        if !ctx.limiter.allow(("all", &req.client_ip()), 120, Duration::from_secs(60)) {
            return Response::error(429, "slow down");
        }
    }

    // Parse body for POST (limit handled in do_post after header checks, like Python).
    match method {
        "GET" | "HEAD" => do_get(ctx, req),
        "POST" => do_post(ctx, req),
        _ => Response::error(404, "not found"),
    }
}

fn do_get(ctx: &Arc<Ctx>, req: &Request) -> Response {
    let cfg = &ctx.cfg;
    let path = req.path.as_str();

    if path == "/healthz" {
        return Response::json(200, &json!({"ok": true}));
    }
    if let Some(name) = path.strip_prefix("/static/") {
        let allowed: &[&str] = if cfg.is_admin() {
            &["style.css", "admin.js", "common.js", "theme-init.js"]
        } else {
            &["style.css", "member.js", "common.js", "theme-init.js", "icon-180.png", "icon-192.png", "icon-512.png"]
        };
        if allowed.contains(&name) {
            return serve_file(cfg, name);
        }
        return Response::error(404, "not found");
    }
    if cfg.is_admin() {
        if path == "/" {
            return serve_file(cfg, "admin.html");
        }
        if path == "/api/state" {
            return with_conn(ctx, |conn| match admin_state(conn, &cfg.public_base) {
                Ok(v) => Response::json(200, &v),
                Err(e) => Response::error(400, &e.0),
            });
        }
        return Response::error(404, "not found");
    }
    // public
    if path == "/" || is_link_path(path) {
        return serve_file(cfg, "member.html");
    }
    if path == "/manifest.json" {
        let mut r = serve_file(cfg, "manifest.json");
        r.content_type = "application/manifest+json".into();
        return r;
    }
    if path == "/api/state" {
        return with_person(ctx, req, |conn, person| {
            match person_state(conn, person, &cfg.public_base) {
                Ok(v) => Response::json(200, &v),
                Err(e) => Response::error(400, &e.0),
            }
        });
    }
    Response::error(404, "not found")
}

fn serve_file(cfg: &Config, name: &str) -> Response {
    let ctype = match Path::new(name).extension().and_then(|e| e.to_str()) {
        Some("css") => "text/css; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("html") => "text/html; charset=utf-8",
        Some("png") => "image/png",
        _ => "application/octet-stream",
    };
    match std::fs::read(cfg.site.join(name)) {
        Ok(bytes) => Response::text(200, bytes, ctype),
        Err(_) => Response::error(404, "not found"),
    }
}

fn with_conn<F: FnOnce(&Connection) -> Response>(ctx: &Arc<Ctx>, f: F) -> Response {
    let conn = db::connect(&ctx.cfg.db_path);
    f(&conn)
}

fn with_person<F>(ctx: &Arc<Ctx>, req: &Request, f: F) -> Response
where
    F: FnOnce(&Connection, &PersonRow) -> Response,
{
    let token = req.cookie();
    let conn = db::connect(&ctx.cfg.db_path);
    let person = db::session_person(&conn, token.as_deref());
    match person {
        None => Response::error(401, "login"),
        Some(p) => f(&conn, &p),
    }
}

const ADMIN_ACTIONS: &[&str] = &[
    "owner.save", "group.create", "group.update", "member.add", "member.update", "member.remove",
    "expense.add", "expense.delete", "message.send", "payment.claim", "payment.status",
    "person.update", "person.reset", "invite.rotate", "owner.link", "invite.link",
    "invite.phone", "invite.cancel", "upi.check",
];
const OPEN_ACTIONS: &[&str] = &[
    "signup", "login", "claim.info", "claim", "reset.info", "reset", "upi.check", "invite.info",
    "invite.signup", "invite.login",
];
const PERSON_ACTIONS: &[&str] = &[
    "me.update", "me.delete", "pin.change", "group.create", "invite.join", "invitation.accept",
    "invitation.decline", "people.list",
];
const GROUP_ACTIONS: &[&str] = &[
    "expense.add", "expense.delete", "payment.claim", "payment.status", "message.send",
    "member.add", "member.remove", "group.rename", "invite.link", "invite.phone", "invite.cancel",
];
const GUARDED: &[&str] = &[
    "signup", "login", "claim.info", "claim", "reset.info", "reset", "invite.info",
    "invite.signup", "invite.login",
];

fn do_post(ctx: &Arc<Ctx>, req: &Request) -> Response {
    let cfg = &ctx.cfg;
    let path = req.path.as_str();
    let action = path.strip_prefix("/api/").unwrap_or("");
    let is_admin = cfg.is_admin();

    let known = if is_admin {
        ADMIN_ACTIONS.contains(&action)
    } else {
        OPEN_ACTIONS.contains(&action)
            || PERSON_ACTIONS.contains(&action)
            || GROUP_ACTIONS.contains(&action)
            || action == "logout"
    };
    if !known {
        return Response::error(404, "not found");
    }
    // Writes must be JSON, carry X-Split: 1 and come from the role's own origin.
    let ct = req.header("Content-Type").unwrap_or("");
    if req.header("X-Split") != Some("1")
        || req.header("Origin") != Some(cfg.origin.as_str())
        || !ct.starts_with("application/json")
    {
        return Response::error(403, "forbidden");
    }
    if req.body.len() > 16384 {
        return Response::error(413, "too large");
    }
    let body: Value = if req.body.is_empty() {
        json!({})
    } else {
        match serde_json::from_slice::<Value>(&req.body) {
            Ok(Value::Object(_)) => serde_json::from_slice(&req.body).unwrap(),
            Ok(_) => return Response::error(400, "bad request"),
            Err(_) => return Response::error(400, "bad request"),
        }
    };

    if is_admin {
        return with_conn(ctx, |conn| match admin_action(conn, action, &body, cfg) {
            Ok(v) => Response::json(200, &v),
            Err(e) => Response::error(400, &e.0),
        });
    }

    // public
    if OPEN_ACTIONS.contains(&action) {
        if GUARDED.contains(&action)
            && !ctx.limiter.allow(("guess", &req.client_ip()), 30, Duration::from_secs(3600))
        {
            return Response::error(429, "Too many tries from here. Wait an hour.");
        }
        return with_conn(ctx, |conn| match open_action(conn, action, &body, cfg) {
            Ok((pid, out)) => {
                let mut resp = Response::json(200, &out);
                if let Some(pid) = pid {
                    let _ = db::end_sessions(conn, pid);
                    if let Ok(token) = db::new_session(conn, pid) {
                        resp.extra_headers.push(session_cookie(cfg, &token, db::SESSION_DAYS));
                    }
                }
                resp
            }
            Err(e) => Response::error(400, &e.0),
        });
    }

    if action == "logout" {
        return with_conn(ctx, |conn| {
            db::end_session(conn, req.cookie().as_deref());
            let mut resp = Response::json(200, &json!({"ok": true}));
            resp.extra_headers.push(session_cookie(cfg, "", 0));
            resp
        });
    }

    if action == "pin.change" {
        if !ctx.limiter.allow(("guess", &req.client_ip()), 30, Duration::from_secs(3600)) {
            return Response::error(429, "Too many tries from here. Wait an hour.");
        }
        return with_person(ctx, req, |conn, person| {
            let token = req.cookie();
            match person_pin(conn, person, &body, token.as_deref()) {
                Ok(v) => Response::json(200, &v),
                Err(e) => Response::error(400, &e.0),
            }
        });
    }

    if matches!(action, "invite.phone" | "invite.join") {
        if !ctx.limiter.allow(("guess", &req.client_ip()), 30, Duration::from_secs(3600)) {
            return Response::error(429, "Too many tries from here. Wait an hour.");
        }
    }

    if PERSON_ACTIONS.contains(&action) {
        return with_person(ctx, req, |conn, person| {
            match person_action(conn, person, action, &body, cfg) {
                Ok(v) => Response::json(200, &v),
                Err(e) => Response::error(400, &e.0),
            }
        });
    }

    // GROUP_ACTIONS: membership resolved from body.group
    with_person(ctx, req, |conn, person| {
        let gid = match one_int(&body, "group") {
            Ok(v) => v,
            Err(e) => return Response::error(400, &e.0),
        };
        let me = match db::membership(conn, person.id, gid) {
            Ok(m) => m,
            Err(e) => return Response::error(400, &e.0),
        };
        match group_action(conn, &me, action, &body, cfg) {
            Ok(v) => Response::json(200, &v),
            Err(e) => Response::error(400, &e.0),
        }
    })
}

// --- admin actions -----------------------------------------------------------

fn owner_of(conn: &Connection, gid: i64) -> Result<Option<i64>, Invalid> {
    let st = db::group_state(conn, gid)?;
    Ok(st.owner)
}

fn owner_member(conn: &Connection, body: &Value) -> Result<MemberRow, Invalid> {
    let gid = one_int(body, "group")?;
    let owner = owner_of(conn, gid)?.ok_or_else(|| Invalid("No such group".into()))?;
    db::member(conn, owner)
}

fn invite_link_json(conn: &Connection, gid: i64, rotate: bool, cfg: &Config) -> Result<Value, Invalid> {
    let token = db::group_invite(conn, gid, rotate)?;
    Ok(json!({"link": format!("{}/g/{}", cfg.public_base, token)}))
}

fn admin_action(conn: &Connection, action: &str, b: &Value, cfg: &Config) -> Result<Value, Invalid> {
    match action {
        "owner.save" => {
            db::save_owner(conn, get_str(b, "name"), get_str(b, "upi"))?;
            Ok(json!({"ok": true}))
        }
        "group.create" => {
            let id = db::create_group(conn, get_str(b, "name"), None, &[])?;
            Ok(json!({"id": id}))
        }
        "group.update" => {
            db::update_group(conn, one_int(b, "id")?, get_str(b, "name"), get_bool(b, "archived"))?;
            Ok(json!({"ok": true}))
        }
        "member.add" => {
            let gid = one_int(b, "group")?;
            let people = ints(b.get("people").and_then(|v| v.as_array()).cloned().unwrap_or_default())?;
            let ids = db::add_people_to_group(conn, gid, &people, true)?;
            Ok(json!({"ids": ids}))
        }
        "member.update" => {
            db::update_member(
                conn,
                one_int(b, "id")?,
                get_str(b, "name"),
                get_str(b, "upi"),
                get_bool(b, "upi_checked"),
            )?;
            Ok(json!({"ok": true}))
        }
        "member.remove" => {
            db::remove_member(conn, one_int(b, "id")?)?;
            Ok(json!({"ok": true}))
        }
        "expense.add" => {
            let (how, values) = split_values(b)?;
            let gid = one_int(b, "group")?;
            let paid_by = one_int(b, "paid_by")?;
            let members = ints(b.get("members").and_then(|v| v.as_array()).cloned().unwrap_or_default())?;
            let created_by = owner_of(conn, gid)?;
            let id = db::add_expense(
                conn, gid, get_str(b, "description"), money(b.get("amount").unwrap_or(&Value::Null))?,
                paid_by, &members, how, values.as_deref(), get_str(b, "spent_on"), created_by,
            )?;
            Ok(json!({"id": id}))
        }
        "expense.delete" => {
            db::delete_expense(conn, one_int(b, "id")?, None)?;
            Ok(json!({"ok": true}))
        }
        "message.send" => {
            let gid = one_int(b, "group")?;
            let owner = owner_of(conn, gid)?.ok_or_else(|| Invalid("No such group".into()))?;
            let id = db::add_message(conn, gid, owner, get_str(b, "body"))?;
            Ok(json!({"id": id}))
        }
        "payment.claim" => {
            let me = owner_member(conn, b)?;
            member_claim(conn, &me, b)
        }
        "payment.status" => {
            let me = owner_member(conn, b)?;
            member_status(conn, &me, b)
        }
        "person.update" => {
            db::update_person(
                conn, one_int(b, "id")?, get_str(b, "name"), get_str(b, "upi"),
                get_bool(b, "upi_checked"), get_str(b, "phone"), None,
            )?;
            Ok(json!({"ok": true}))
        }
        "person.reset" => {
            let token = db::reset_link_token(conn, one_int(b, "id")?)?;
            Ok(json!({"link": format!("{}/pin/{}", cfg.public_base, token)}))
        }
        "invite.rotate" => {
            let code = db::invite_code(conn, true);
            Ok(json!({"link": format!("{}/join/{}", cfg.public_base, code)}))
        }
        "owner.link" => {
            db::link_owner(conn, one_int(b, "id")?)?;
            Ok(json!({"ok": true}))
        }
        "invite.link" => {
            let gid = one_int(b, "group")?;
            let rotate = get_bool(b, "rotate").unwrap_or(false);
            invite_link_json(conn, gid, rotate, cfg)
        }
        "invite.phone" => {
            let gid = one_int(b, "group")?;
            let owner = owner_of(conn, gid)?.ok_or_else(|| Invalid("No such group".into()))?;
            db::invite_phone(conn, gid, owner, get_str(b, "phone"))?;
            Ok(json!({"ok": true}))
        }
        "invite.cancel" => {
            db::cancel_invitation(conn, one_int(b, "group")?, one_int(b, "id")?)?;
            Ok(json!({"ok": true}))
        }
        "upi.check" => Ok(vpa_check(b)),
        _ => Err(Invalid("unknown action".into())),
    }
}

// --- member (group) actions --------------------------------------------------

fn member_claim(conn: &Connection, me: &MemberRow, b: &Value) -> Result<Value, Invalid> {
    let id = db::add_payment(
        conn,
        me.group_id,
        me.id,
        one_int(b, "payee")?,
        money(b.get("amount").unwrap_or(&Value::Null))?,
        "claimed",
        "member",
        get_str(b, "utr"),
        expense_ref(b)?,
    )?;
    Ok(json!({"id": id}))
}

fn member_status(conn: &Connection, me: &MemberRow, b: &Value) -> Result<Value, Invalid> {
    let status = get_str(b, "status").unwrap_or("");
    db::set_payment_status(conn, one_int(b, "id")?, status, me)?;
    Ok(json!({"ok": true}))
}

fn friends_group(conn: &Connection, me: &MemberRow, creator_only: bool) -> Result<db::GroupRow, Invalid> {
    let g = db::group(conn, me.group_id)?;
    let mine = g.created_by.is_some_and(|c| Some(c) == me.person_id);
    if g.created_by.is_none() || (creator_only && !mine) {
        let msg = if g.created_by.is_none() {
            "The organiser manages this group"
        } else {
            "Only the person who made this group can do that"
        };
        return Err(Invalid(msg.into()));
    }
    Ok(g)
}

fn group_action(
    conn: &Connection,
    me: &MemberRow,
    action: &str,
    b: &Value,
    cfg: &Config,
) -> Result<Value, Invalid> {
    match action {
        "expense.add" => {
            let (how, values) = split_values(b)?;
            let paid_by = match b.get("paid_by") {
                None | Some(Value::Null) => me.id,
                Some(_) => one_int(b, "paid_by")?,
            };
            let members = ints(b.get("members").and_then(|v| v.as_array()).cloned().unwrap_or_default())?;
            let id = db::add_expense(
                conn, me.group_id, get_str(b, "description"),
                money(b.get("amount").unwrap_or(&Value::Null))?, paid_by, &members,
                how, values.as_deref(), get_str(b, "spent_on"), Some(me.id),
            )?;
            Ok(json!({"id": id}))
        }
        "expense.delete" => {
            db::delete_expense(conn, one_int(b, "id")?, Some(me))?;
            Ok(json!({"ok": true}))
        }
        "payment.claim" => member_claim(conn, me, b),
        "payment.status" => member_status(conn, me, b),
        "message.send" => {
            let id = db::add_message(conn, me.group_id, me.id, get_str(b, "body"))?;
            Ok(json!({"id": id}))
        }
        "member.add" => {
            let g = friends_group(conn, me, false)?;
            let known: HashSet<i64> = db::directory(conn, me.person_id.unwrap_or(-1))
                .into_iter().map(|(id, _, _)| id).collect();
            let ids = ints(b.get("people").and_then(|v| v.as_array()).cloned().unwrap_or_default())?;
            if !ids.iter().all(|i| known.contains(i)) {
                return Err(Invalid("Invite them by phone number or with the group's link".into()));
            }
            let restore = g.created_by.is_some() && g.created_by == me.person_id;
            let added = db::add_people_to_group(conn, me.group_id, &ids, restore)?;
            Ok(json!({"ids": added}))
        }
        "invite.phone" => {
            friends_group(conn, me, false)?;
            db::invite_phone(conn, me.group_id, me.id, get_str(b, "phone"))?;
            Ok(json!({"ok": true}))
        }
        "invite.cancel" => {
            friends_group(conn, me, false)?;
            db::cancel_invitation(conn, me.group_id, one_int(b, "id")?)?;
            Ok(json!({"ok": true}))
        }
        "invite.link" => {
            let g = friends_group(conn, me, false)?;
            let rotate = get_bool(b, "rotate").unwrap_or(false);
            if (rotate || g.invite.is_none()) && g.created_by != me.person_id {
                return Err(Invalid("Only the person who made this group can create or turn off the invite link".into()));
            }
            invite_link_json(conn, me.group_id, rotate, cfg)
        }
        "member.remove" => {
            friends_group(conn, me, true)?;
            let target_id = one_int(b, "id")?;
            let target = db::member(conn, target_id)?;
            if target.group_id != me.group_id || target.id == me.id {
                return Err(Invalid("No such person".into()));
            }
            db::remove_member(conn, target.id)?;
            Ok(json!({"ok": true}))
        }
        "group.rename" => {
            friends_group(conn, me, true)?;
            db::update_group(conn, me.group_id, get_str(b, "name"), None)?;
            Ok(json!({"ok": true}))
        }
        _ => Err(Invalid("unknown action".into())),
    }
}

// --- person actions ----------------------------------------------------------

fn person_pin(conn: &Connection, person: &PersonRow, b: &Value, token: Option<&str>) -> Result<Value, Invalid> {
    let pin = get_str(b, "pin").unwrap_or("");
    let old_pin = get_str(b, "old_pin").unwrap_or("");
    db::set_pin(conn, person.id, pin, Some(old_pin), token)?;
    Ok(json!({"ok": true}))
}

fn person_action(
    conn: &Connection,
    person: &PersonRow,
    action: &str,
    b: &Value,
    _cfg: &Config,
) -> Result<Value, Invalid> {
    match action {
        "me.update" => {
            // Python: p_update uses b.get(...) -> None when absent. apps may be a bad type -> Invalid inside.
            let apps_raw = b.get("apps");
            let apps: Option<Vec<String>> = match apps_raw {
                None | Some(Value::Null) => None,
                Some(Value::Array(a)) => {
                    let mut v = Vec::new();
                    for x in a {
                        match x.as_str() {
                            Some(s) => v.push(s.to_string()),
                            None => return Err(Invalid("Pick at least one UPI app".into())),
                        }
                    }
                    Some(v)
                }
                Some(_) => return Err(Invalid("Pick at least one UPI app".into())),
            };
            db::update_person(
                conn, person.id, get_str(b, "name"), get_str(b, "upi"),
                get_bool(b, "upi_checked"), None, apps.as_deref(),
            )?;
            Ok(json!({"ok": true}))
        }
        "me.delete" => {
            db::delete_person(conn, person.id, get_str(b, "pin").unwrap_or(""))?;
            Ok(json!({"ok": true}))
        }
        "pin.change" => unreachable!(), // handled in do_post with cookie token
        "group.create" => {
            let people = ints(b.get("people").and_then(|v| v.as_array()).cloned().unwrap_or_default())?;
            let known: HashSet<i64> = db::directory(conn, person.id).into_iter().map(|(id, _, _)| id).collect();
            if !people.iter().all(|i| known.contains(i)) {
                return Err(Invalid("Invite them by phone number or with the group's link".into()));
            }
            let id = db::create_group(conn, get_str(b, "name"), Some(person.id), &people)?;
            Ok(json!({"id": id}))
        }
        "invite.join" => {
            let gid = db::join_by_invite(conn, get_str(b, "token").unwrap_or(""), person.id)?;
            Ok(json!({"group": gid}))
        }
        "invitation.accept" => {
            let gid = db::answer_invitation(conn, person.id, one_int(b, "id")?, true)?;
            Ok(json!({"group": gid}))
        }
        "invitation.decline" => {
            db::answer_invitation(conn, person.id, one_int(b, "id")?, false)?;
            Ok(json!({"ok": true}))
        }
        "people.list" => {
            let people: Vec<Value> = db::directory(conn, person.id)
                .into_iter()
                .map(|(id, name, upi)| json!({"id": id, "name": name, "upi": upi}))
                .collect();
            Ok(json!({"people": people}))
        }
        _ => Err(Invalid("unknown action".into())),
    }
}

// --- open (pre-login) actions ------------------------------------------------

fn open_action(conn: &Connection, action: &str, b: &Value, _cfg: &Config) -> Result<(Option<i64>, Value), Invalid> {
    match action {
        "signup" => {
            if !db::invite_ok(conn, get_str(b, "code").unwrap_or("")) {
                return Err(Invalid("This signup link is no longer active. Ask for a new one.".into()));
            }
            let pid = db::create_person(
                conn, get_str(b, "name"), get_str(b, "phone"), get_str(b, "upi"),
                get_str(b, "pin").unwrap_or(""), get_bool(b, "upi_checked").unwrap_or(false),
            )?;
            Ok((Some(pid), json!({})))
        }
        "login" => {
            let p = db::login(conn, get_str(b, "phone"), get_str(b, "pin").unwrap_or(""))?;
            Ok((Some(p.id), json!({})))
        }
        "claim.info" => {
            let token = get_str(b, "token").unwrap_or("");
            let m = db::member_by_token(conn, token)
                .filter(|m| !m.is_owner)
                .ok_or_else(|| Invalid("This link doesn't work any more. Ask for a new one.".into()))?;
            if m.person_id.is_some() {
                return Ok((None, json!({"done": true})));
            }
            let g = db::group(conn, m.group_id)?;
            Ok((None, json!({
                "name": m.name, "upi": m.upi,
                "upi_checked": m.upi_checked,
                "group": g.name, "done": false,
            })))
        }
        "claim" => {
            let pid = db::claim_member(
                conn, get_str(b, "token").unwrap_or(""), get_str(b, "name"),
                get_str(b, "phone"), get_str(b, "upi"), get_str(b, "pin").unwrap_or(""),
            )?;
            Ok((Some(pid), json!({})))
        }
        "reset.info" => {
            let p = db::person_by_reset(conn, get_str(b, "token").unwrap_or(""))
                .ok_or_else(|| Invalid("This reset link has been used or replaced. Ask for a new one.".into()))?;
            Ok((None, json!({"name": p.name})))
        }
        "reset" => {
            let p = db::person_by_reset(conn, get_str(b, "token").unwrap_or(""))
                .ok_or_else(|| Invalid("This reset link has been used or replaced. Ask for a new one.".into()))?;
            db::set_pin(conn, p.id, get_str(b, "pin").unwrap_or(""), None, None)?;
            Ok((Some(p.id), json!({})))
        }
        "upi.check" => Ok((None, vpa_check(b))),
        "invite.info" => {
            let g = db::group_by_invite(conn, get_str(b, "token").unwrap_or(""))?;
            let n = db::active_members(conn, g.id).len();
            Ok((None, json!({"group": g.name, "members": n})))
        }
        "invite.signup" => {
            let g = db::group_by_invite(conn, get_str(b, "token").unwrap_or(""))?;
            let pid = db::create_person(
                conn, get_str(b, "name"), get_str(b, "phone"), get_str(b, "upi"),
                get_str(b, "pin").unwrap_or(""), get_bool(b, "upi_checked").unwrap_or(false),
            )?;
            let gid = db::join_by_invite(conn, get_str(b, "token").unwrap_or(""), pid).unwrap_or(g.id);
            Ok((Some(pid), json!({"group": gid})))
        }
        "invite.login" => {
            let g = db::group_by_invite(conn, get_str(b, "token").unwrap_or(""))?;
            let p = db::login(conn, get_str(b, "phone"), get_str(b, "pin").unwrap_or(""))?;
            let gid = db::join_by_invite(conn, get_str(b, "token").unwrap_or(""), p.id).unwrap_or(g.id);
            Ok((Some(p.id), json!({"group": gid})))
        }
        _ => Err(Invalid("unknown action".into())),
    }
}

// ---------------------------------------------------------------------------
// tiny_http-free hand-rolled HTTP/1.1 server (thread per connection).
// ---------------------------------------------------------------------------

fn read_request(stream: &mut std::net::TcpStream) -> Option<Request> {
    let remote = stream.peer_addr().map(|a| a.ip().to_string()).unwrap_or_default();
    let mut reader = std::io::BufReader::new(stream.try_clone().ok()?);
    let mut line = String::new();
    use std::io::BufRead;
    if reader.read_line(&mut line).ok()? == 0 {
        return None;
    }
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();
    let mut headers: Vec<(String, String)> = Vec::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line).ok()?;
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            headers.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    let path = target.split('?').next().unwrap_or("/").to_string();

    let mut body: Vec<u8> = Vec::new();
    // Content-Length handling mirrors Python: negative -> 400 handled by caller via sentinel.
    let clen_raw = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("Content-Length"))
        .map(|(_, v)| v.clone());
    let mut negative_length = false;
    if let Some(raw) = &clen_raw {
        match raw.trim().parse::<i64>() {
            Ok(n) if n < 0 => negative_length = true,
            Ok(n) => {
                let n = (n as usize).min(1_000_000);
                body.resize(n, 0);
                if n > 0 {
                    let _ = reader.read_exact(&mut body);
                }
            }
            Err(_) => {}
        }
    }
    if negative_length {
        // Signal via a marker header the dispatcher rejects as 400.
        headers.push(("X-Bad-Length".into(), "1".into()));
    }
    Some(Request { method, path, headers, body, remote })
}

fn main() {
    let cfg = Arc::new(Config::from_env());
    // Create schema before the first request (like Python main()).
    {
        let conn = db::connect(&cfg.db_path);
        drop(conn);
    }
    let limiter = Arc::new(Limiter::new());
    let ctx = Arc::new(Ctx { cfg: cfg.clone(), limiter });

    // Bind: SPLIT_BIND is "host:port".
    let listener = TcpListener::bind(&cfg.bind).expect("bind SPLIT_BIND");
    eprintln!("split ({}) listening on {}", cfg.role, cfg.bind);

    let running = Arc::new(AtomicBool::new(true));
    let running2 = running.clone();
    ctrlc_handler(running2);

    for stream in listener.incoming() {
        if !running.load(Ordering::SeqCst) {
            break;
        }
        let mut stream = match stream {
            Ok(s) => s,
            Err(_) => continue,
        };
        let ctx2 = ctx.clone();
        thread::spawn(move || {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
            if let Some(mut req) = read_request(&mut stream) {
                if req.header("X-Bad-Length").is_some() {
                    let resp = Response::error(400, "bad request");
                    send_response(&mut stream, &req.method, resp, &ctx2.cfg);
                    return;
                }
                // Drain the marker so it never leaks into handlers.
                req.headers.retain(|(k, _)| !k.eq_ignore_ascii_case("X-Bad-Length"));
                let resp = handle(&ctx2, req.clone_for_dispatch());
                send_response(&mut stream, &req.method, resp, &ctx2.cfg);
            }
        });
    }
}

impl Request {
    fn clone_for_dispatch(&self) -> Request {
        Request {
            method: self.method.clone(),
            path: self.path.clone(),
            headers: self.headers.clone(),
            body: self.body.clone(),
            remote: self.remote.clone(),
        }
    }
}

fn ctrlc_handler(running: Arc<AtomicBool>) {
    // Minimal SIGINT/SIGTERM handling without extra deps: poll flag only.
    // tiny_http-style graceful shutdown is not required; the process manager
    // (Docker) sends SIGTERM and we exit on next connection. To actually stop,
    // set the flag via signal-hook equivalent: we install a tiny handler using
    // libc signal through std::os::unix is not available portably, so we rely
    // on process termination. Keep the flag for future use.
    let _ = running;
    // No-op: Docker stop kills the process; in-flight requests are short.
}
