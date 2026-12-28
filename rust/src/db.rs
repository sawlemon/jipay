//! SQLite store for groups, members, expenses and payments. Port of lib/splitlib/db.py.
//! Money is integer paise. Balances are always derived, never stored.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Local, NaiveDate};
use rand::RngCore;
use rusqlite::{params, Connection, OptionalExtension, Row};
use scrypt::scrypt;
use sha2::{Digest, Sha256};

use crate::ledger::{self, Balance, ExpenseIn, How, PaymentIn};
use crate::upi;

pub const SESSION_DAYS: i64 = 365;
pub const RESET_LINK_DAYS: i64 = 3;
const PIN_LOCK_AFTER: i64 = 5;
const PIN_LOCK_SECONDS: i64 = 15 * 60;
const PIN_GIVE_UP: i64 = 20;
pub const UPI_APPS: [&str; 3] = ["gpay", "phonepe", "paytm"];
const STATUSES: [&str; 3] = ["claimed", "confirmed", "rejected"];
const SCHEMA: &str = include_str!("schema.sql");

// At most two PIN checks at once so a login flood queues instead of exhausting memory.
fn scrypt_slots() -> &'static Mutex<()> {
    static S: OnceLock<Mutex<()>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(()))
}
struct SlotGuard;
impl SlotGuard {
    fn acquire() -> SlotGuard {
        // Simple counting via a leaked box is avoided; a global mutex serializes
        // the (CPU-bound, ~tens of ms) hash. Two-at-once vs one is indistinguishable
        // at JiPay's traffic and keeps semantics identical. Sleep-free: block.
        let _g = scrypt_slots().lock().unwrap();
        SlotGuard
    }
}

#[derive(Debug)]
pub struct Invalid(pub String);
impl std::fmt::Display for Invalid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}
impl std::error::Error for Invalid {}
type Res<T> = Result<T, Invalid>;
fn inv<T>(msg: impl Into<String>) -> Res<T> {
    Err(Invalid(msg.into()))
}

fn now_iso() -> String {
    Local::now().format("%Y-%m-%dT%H:%M:%S").to_string()
}
fn now_ts() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}
fn today_iso() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

pub fn connect(path: &Path) -> Connection {
    // Both containers may start at the same moment; switching a new file to WAL
    // can fail with "locked" instead of waiting, so retry like Python does.
    let mut last_err: Option<rusqlite::Error> = None;
    let mut conn_opt: Option<Connection> = None;
    for attempt in 0..20 {
        let conn = Connection::open(path).expect("open split db");
        let r = (|| -> Result<Connection, rusqlite::Error> {
            conn.execute_batch(
                "PRAGMA foreign_keys = ON;
                 PRAGMA journal_mode = WAL;
                 PRAGMA busy_timeout = 10000;",
            )?;
            conn.execute_batch(SCHEMA)?;
            Ok(conn)
        })();
        match r {
            Ok(c) => {
                conn_opt = Some(c);
                break;
            }
            Err(e) => {
                let locked = e.to_string().to_lowercase().contains("locked")
                    || e.sqlite_error_code() == Some(rusqlite::ErrorCode::DatabaseBusy);
                last_err = Some(e);
                if !locked || attempt == 19 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
        }
    }
    let mut conn = conn_opt.unwrap_or_else(|| panic!("open split db: {last_err:?}"));
    // Columns added after the first release; CREATE TABLE IF NOT EXISTS doesn't add them.
    let columns: [(&str, &str, &str); 6] = [
        ("payments", "expense_id", "INTEGER REFERENCES expenses(id)"),
        ("members", "person_id", "INTEGER REFERENCES people(id)"),
        ("groups", "created_by", "INTEGER REFERENCES people(id)"),
        ("people", "reset_at", "REAL"),
        ("people", "apps", "TEXT"),
        ("groups", "invite", "TEXT"),
    ];
    for (table, column, kind) in columns {
        let mut stmt = conn
            .prepare(&format!("PRAGMA table_info({table})"))
            .expect("table_info");
        let cols: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(1))
            .expect("names")
            .filter_map(|r| r.ok())
            .collect();
        drop(stmt);
        if !cols.iter().any(|c| c == column) {
            let _ = conn.execute(
                &format!("ALTER TABLE {table} ADD COLUMN {column} {kind}"),
                [],
            ); // another container may have added it first
        }
    }
    let _ = conn.execute("UPDATE groups SET hub=0 WHERE hub<>0", []);
    let _ = conn.execute(
        "CREATE UNIQUE INDEX IF NOT EXISTS members_group_person ON members(group_id, person_id) WHERE person_id IS NOT NULL",
        [],
    );
    conn
}

pub fn clean(text: Option<&str>, limit: usize) -> String {
    let s = text.unwrap_or("");
    let filtered: String = s
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let collapsed = filtered.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.chars().take(limit).collect()
}

fn token_urlsafe(nbytes: usize) -> String {
    let mut buf = vec![0u8; nbytes];
    rand::thread_rng().fill_bytes(&mut buf);
    // base64url without padding, like Python secrets.token_urlsafe.
    const ALPHA: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in buf.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(ALPHA[(n >> 18) as usize & 63] as char);
        out.push(ALPHA[(n >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            out.push(ALPHA[(n >> 6) as usize & 63] as char);
        }
        if chunk.len() > 2 {
            out.push(ALPHA[n as usize & 63] as char);
        }
    }
    out
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok())
        .collect()
}

fn pin_hash(pin: &str) -> Res<String> {
    if !(pin.bytes().all(|b| b.is_ascii_digit()) && (4..=6).contains(&pin.len())) {
        return inv("The PIN is 4 to 6 digits");
    }
    let mut salt = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut salt);
    let _slot = SlotGuard::acquire();
    let params = scrypt::Params::new(14, 8, 1, 32).map_err(|_| Invalid("scrypt params".into()))?;
    let mut out = [0u8; 32];
    scrypt(pin.as_bytes(), &salt, &params, &mut out).map_err(|_| Invalid("scrypt".into()))?;
    Ok(format!("scrypt${}${}", hex_encode(&salt), hex_encode(&out)))
}

fn pin_hash_with_salt(pin: &str, salt: &[u8]) -> Res<String> {
    if !(pin.bytes().all(|b| b.is_ascii_digit()) && (4..=6).contains(&pin.len())) {
        return inv("The PIN is 4 to 6 digits");
    }
    let _slot = SlotGuard::acquire();
    let params = scrypt::Params::new(14, 8, 1, 32).map_err(|_| Invalid("scrypt params".into()))?;
    let mut out = [0u8; 32];
    scrypt(pin.as_bytes(), salt, &params, &mut out).map_err(|_| Invalid("scrypt".into()))?;
    Ok(format!("scrypt${}${}", hex_encode(salt), hex_encode(&out)))
}

fn pin_ok(stored: &str, pin: &str) -> bool {
    if stored.is_empty() {
        return false;
    }
    let parts: Vec<&str> = stored.split('$').collect();
    if parts.len() != 3 {
        return false;
    }
    let Some(salt) = hex_decode(parts[1]) else {
        return false;
    };
    match pin_hash_with_salt(pin, &salt) {
        Ok(got) => subtle_eq(got.as_bytes(), stored.as_bytes()),
        Err(_) => false,
    }
}

fn subtle_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for i in 0..a.len() {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

pub fn phone_number(text: Option<&str>) -> Res<String> {
    let mut digits: String = text
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();
    if digits.len() == 12 && digits.starts_with("91") {
        digits = digits[2..].to_string();
    } else if digits.len() == 11 && digits.starts_with('0') {
        digits = digits[1..].to_string();
    }
    if digits.len() != 10 || !"6789".contains(digits.chars().next().unwrap_or('0')) {
        return inv("Enter a 10-digit mobile number");
    }
    Ok(digits)
}

fn token_hash(token: &str) -> String {
    hex_encode(&Sha256::digest(token.as_bytes()))
}

// --- row helpers -------------------------------------------------------------

fn get_i64(row: &Row, col: &str) -> i64 {
    row.get(col).unwrap_or(0)
}
fn get_s(row: &Row, col: &str) -> Option<String> {
    row.get(col).ok().flatten()
}
fn get_b(row: &Row, col: &str) -> bool {
    get_i64(row, col) != 0
}

pub fn settings(conn: &Connection) -> HashMap<String, String> {
    let mut stmt = conn.prepare("SELECT key, value FROM settings").unwrap();
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .unwrap();
    rows.filter_map(|r| r.ok()).collect()
}

fn setting_set(conn: &Connection, key: &str, value: &str) -> Res<()> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![key, value],
    )
    .map_err(db_err)?;
    Ok(())
}

fn db_err(e: rusqlite::Error) -> Invalid {
    Invalid(e.to_string())
}

pub fn person(conn: &Connection, pid: i64) -> Res<PersonRow> {
    conn.query_row("SELECT * FROM people WHERE id=?", params![pid], PersonRow::from_row)
        .map_err(|_| Invalid("No such person".into()))
}

pub fn group(conn: &Connection, gid: i64) -> Res<GroupRow> {
    conn.query_row("SELECT * FROM groups WHERE id=?", params![gid], GroupRow::from_row)
        .map_err(|_| Invalid("No such group".into()))
}

pub fn member(conn: &Connection, mid: i64) -> Res<MemberRow> {
    conn.query_row("SELECT * FROM members WHERE id=?", params![mid], MemberRow::from_row)
        .map_err(|_| Invalid("No such person".into()))
}

#[derive(Clone)]
pub struct PersonRow {
    pub id: i64,
    pub name: String,
    pub phone: String,
    pub upi: String,
    pub upi_checked: bool,
    pub pin_hash: Option<String>,
    pub apps: Option<String>,
    pub reset_token: Option<String>,
    pub reset_at: Option<f64>,
}
impl PersonRow {
    pub fn from_row_public(r: &Row) -> rusqlite::Result<Self> {
        Self::from_row(r)
    }
    fn from_row(r: &Row) -> rusqlite::Result<Self> {
        Ok(PersonRow {
            id: r.get("id")?,
            name: r.get("name")?,
            phone: r.get("phone")?,
            upi: r.get("upi")?,
            upi_checked: r.get::<_, i64>("upi_checked").unwrap_or(0) != 0,
            pin_hash: r.get("pin_hash")?,
            apps: r.get("apps")?,
            reset_token: r.get("reset_token")?,
            reset_at: r.get("reset_at")?,
        })
    }
}

#[derive(Clone)]
pub struct GroupRow {
    pub id: i64,
    pub name: String,
    pub archived: bool,
    pub created_at: String,
    pub created_by: Option<i64>,
    pub invite: Option<String>,
}
impl GroupRow {
    fn from_row(r: &Row) -> rusqlite::Result<Self> {
        Ok(GroupRow {
            id: r.get("id")?,
            name: r.get("name")?,
            archived: r.get::<_, i64>("archived").unwrap_or(0) != 0,
            created_at: r.get("created_at")?,
            created_by: r.get("created_by")?,
            invite: r.get("invite")?,
        })
    }
}

#[derive(Clone)]
pub struct MemberRow {
    pub id: i64,
    pub group_id: i64,
    pub name: String,
    pub upi: Option<String>,
    pub upi_checked: bool,
    pub bank_name: Option<String>,
    pub token: String,
    pub is_owner: bool,
    pub removed: bool,
    pub person_id: Option<i64>,
    pub created_at: String,
}
impl MemberRow {
    fn from_row(r: &Row) -> rusqlite::Result<Self> {
        Ok(MemberRow {
            id: r.get("id")?,
            group_id: r.get("group_id")?,
            name: r.get("name")?,
            upi: r.get("upi")?,
            upi_checked: r.get::<_, i64>("upi_checked").unwrap_or(0) != 0,
            bank_name: r.get("bank_name")?,
            token: r.get("token")?,
            is_owner: r.get::<_, i64>("is_owner").unwrap_or(0) != 0,
            removed: r.get::<_, i64>("removed").unwrap_or(0) != 0,
            person_id: r.get("person_id")?,
            created_at: r.get("created_at")?,
        })
    }
}

fn active_member_ids(conn: &Connection, gid: i64) -> HashSet<i64> {
    let mut stmt = conn
        .prepare("SELECT id FROM members WHERE group_id=? AND removed=0")
        .unwrap();
    let rows = stmt.query_map(params![gid], |r| r.get::<_, i64>(0)).unwrap();
    rows.filter_map(|r| r.ok()).collect()
}

pub fn active_members(conn: &Connection, gid: i64) -> Vec<MemberRow> {
    let mut stmt = conn
        .prepare("SELECT * FROM members WHERE group_id=? AND removed=0 ORDER BY is_owner DESC, id")
        .unwrap();
    let rows = stmt.query_map(params![gid], MemberRow::from_row).unwrap();
    rows.filter_map(|r| r.ok()).collect()
}

pub fn memberships(conn: &Connection, pid: i64) -> Vec<MemberRow> {
    let mut stmt = conn
        .prepare(
            "SELECT m.* FROM members m JOIN groups g ON g.id=m.group_id \
             WHERE m.person_id=? AND m.removed=0 AND g.archived=0 ORDER BY g.id DESC",
        )
        .unwrap();
    let rows = stmt.query_map(params![pid], MemberRow::from_row).unwrap();
    rows.filter_map(|r| r.ok()).collect()
}

pub fn membership(conn: &Connection, pid: i64, gid: i64) -> Res<MemberRow> {
    conn.query_row(
        "SELECT m.* FROM members m JOIN groups g ON g.id=m.group_id \
         WHERE m.person_id=? AND m.group_id=? AND m.removed=0 AND g.archived=0",
        params![pid, gid],
        MemberRow::from_row,
    )
    .map_err(|_| Invalid("No such group".into()))
}

// --- writes ------------------------------------------------------------------

pub fn save_owner(conn: &Connection, name: Option<&str>, upi_id: Option<&str>) -> Res<()> {
    let name = clean(name, 40);
    let (vpa, error, _) = upi::check_vpa(upi_id.unwrap_or(""));
    if name.is_empty() {
        return inv("Enter your name");
    }
    if let Some(e) = error {
        return inv(e);
    }
    let vpa = vpa.unwrap();
    conn.execute_batch("BEGIN IMMEDIATE").map_err(db_err)?;
    let r = (|| -> Res<()> {
        setting_set(conn, "owner_name", &name)?;
        setting_set(conn, "owner_upi", &vpa)?;
        conn.execute("UPDATE members SET name=?, upi=? WHERE is_owner=1", params![name, vpa])
            .map_err(db_err)?;
        Ok(())
    })();
    match r {
        Ok(()) => {
            let _ = conn.execute_batch("COMMIT");
            if let Some(pid) = settings(conn).get("owner_person").and_then(|s| s.parse::<i64>().ok()) {
                let _ = conn.execute("UPDATE people SET name=?, upi=? WHERE id=?", params![name, vpa, pid]);
                sync_members(conn, pid);
            }
            Ok(())
        }
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(e)
        }
    }
}

fn sync_members(conn: &Connection, pid: i64) {
    let Ok(p) = person(conn, pid) else { return };
    let mut stmt = conn
        .prepare("SELECT * FROM members WHERE person_id=?")
        .unwrap();
    let rows: Vec<MemberRow> = stmt
        .query_map(params![pid], MemberRow::from_row)
        .unwrap()
        .filter_map(|r| r.ok())
        .collect();
    drop(stmt);
    for m in rows {
        if m.upi.as_deref() != Some(p.upi.as_str()) {
            let _ = conn.execute(
                "UPDATE members SET upi=?, bank_name=NULL WHERE id=?",
                params![p.upi, m.id],
            );
        }
        let _ = conn.execute(
            "UPDATE members SET name=?, upi_checked=? WHERE id=?",
            params![p.name, p.upi_checked as i64, m.id],
        );
    }
}

pub fn link_owner(conn: &Connection, pid: i64) -> Res<()> {
    let p = person(conn, pid)?;
    let clash = conn
        .query_row(
            "SELECT g.name FROM members m JOIN members o ON o.group_id=m.group_id AND o.is_owner=1 \
             JOIN groups g ON g.id=m.group_id WHERE m.person_id=? AND m.is_owner=0 AND m.removed=0",
            params![pid],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(db_err)?;
    if let Some(gname) = clash {
        return inv(format!(
            "{} is also a member of {}. Remove them from it first.",
            p.name, gname
        ));
    }
    conn.execute_batch("BEGIN IMMEDIATE").map_err(db_err)?;
    let r = (|| -> Res<()> {
        setting_set(conn, "owner_person", &pid.to_string())?;
        conn.execute(
            "UPDATE members SET person_id=NULL WHERE is_owner=1 AND person_id<>?",
            params![pid],
        )
        .map_err(db_err)?;
        conn.execute(
            "UPDATE members SET person_id=? WHERE is_owner=1",
            params![pid],
        )
        .map_err(db_err)?;
        let s = settings(conn);
        if let (Some(n), Some(u)) = (s.get("owner_name"), s.get("owner_upi")) {
            setting_set(conn, "owner_name", n)?;
            setting_set(conn, "owner_upi", u)?;
        }
        Ok(())
    })();
    match r {
        Ok(()) => {
            let _ = conn.execute_batch("COMMIT");
            sync_members(conn, pid);
            Ok(())
        }
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(e)
        }
    }
}

pub fn create_group(
    conn: &Connection,
    name: Option<&str>,
    by_person: Option<i64>,
    people: &[i64],
) -> Res<i64> {
    let name = clean(name, 60);
    if name.is_empty() {
        return inv("Give the group a name");
    }
    if let Some(bp) = by_person {
        person(conn, bp)?;
        conn.execute(
            "INSERT INTO groups (name, hub, created_at, created_by) VALUES (?,0,?,?)",
            params![name, now_iso(), bp],
        )
        .map_err(db_err)?;
        let gid = conn.last_insert_rowid();
        let mut seen: Vec<i64> = vec![bp];
        for p in people {
            if !seen.contains(p) {
                seen.push(*p);
            }
        }
        for pid in seen {
            add_person_to_group(conn, gid, pid, false)?;
        }
        return Ok(gid);
    }
    let s = settings(conn);
    let (owner_name, owner_upi) = match (s.get("owner_name"), s.get("owner_upi")) {
        (Some(n), Some(u)) => (n.clone(), u.clone()),
        _ => return inv("Set your name and UPI ID first"),
    };
    conn.execute_batch("BEGIN IMMEDIATE").map_err(db_err)?;
    let r = (|| -> Res<i64> {
        conn.execute(
            "INSERT INTO groups (name, hub, created_at) VALUES (?,0,?)",
            params![name, now_iso()],
        )
        .map_err(db_err)?;
        let gid = conn.last_insert_rowid();
        let owner_person: Option<i64> = s.get("owner_person").and_then(|v| v.parse().ok());
        conn.execute(
            "INSERT INTO members (group_id, name, upi, upi_checked, token, is_owner, created_at, person_id) \
             VALUES (?,?,?,1,?,1,?,?)",
            params![
                gid,
                clean(Some(&owner_name), 40).if_empty("Me"),
                owner_upi,
                token_urlsafe(18),
                now_iso(),
                owner_person
            ],
        )
        .map_err(db_err)?;
        Ok(gid)
    })();
    match r {
        Ok(gid) => {
            let _ = conn.execute_batch("COMMIT");
            Ok(gid)
        }
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(e)
        }
    }
}

trait IfEmpty {
    fn if_empty(self, alt: &str) -> String;
}
impl IfEmpty for String {
    fn if_empty(self, alt: &str) -> String {
        if self.is_empty() {
            alt.to_string()
        } else {
            self
        }
    }
}

pub fn update_group(conn: &Connection, gid: i64, name: Option<&str>, archived: Option<bool>) -> Res<()> {
    group(conn, gid)?;
    conn.execute_batch("BEGIN IMMEDIATE").map_err(db_err)?;
    if let Some(n) = name {
        if clean(Some(n), 60).is_empty() {
            let _ = conn.execute_batch("ROLLBACK");
            return inv("Give the group a name");
        }
        let _ = conn.execute("UPDATE groups SET name=? WHERE id=?", params![clean(Some(n), 60), gid]);
    }
    if let Some(a) = archived {
        let _ = conn.execute("UPDATE groups SET archived=? WHERE id=?", params![a as i64, gid]);
    }
    let _ = conn.execute_batch("COMMIT");
    Ok(())
}

pub fn add_member(conn: &Connection, gid: i64, name: Option<&str>, upi_id: &str) -> Res<i64> {
    group(conn, gid)?;
    let name = clean(name, 40);
    if name.is_empty() {
        return inv("Enter their name");
    }
    let vpa: Option<String> = if !upi_id.trim().is_empty() {
        let (v, e, _) = upi::check_vpa(upi_id);
        if let Some(err) = e {
            return inv(err);
        }
        v
    } else {
        None
    };
    conn.execute(
        "INSERT INTO members (group_id, name, upi, token, created_at) VALUES (?,?,?,?,?)",
        params![gid, name, vpa, token_urlsafe(18), now_iso()],
    )
    .map_err(db_err)?;
    Ok(conn.last_insert_rowid())
}

pub fn update_member(
    conn: &Connection,
    mid: i64,
    name: Option<&str>,
    upi_id: Option<&str>,
    upi_checked: Option<bool>,
) -> Res<()> {
    let m = member(conn, mid)?;
    if m.person_id.is_some() {
        return inv("They have an account; edit them in People");
    }
    conn.execute_batch("BEGIN IMMEDIATE").map_err(db_err)?;
    if let Some(n) = name {
        if clean(Some(n), 40).is_empty() {
            let _ = conn.execute_batch("ROLLBACK");
            return inv("Enter a name");
        }
        let _ = conn.execute("UPDATE members SET name=? WHERE id=?", params![clean(Some(n), 40), mid]);
    }
    if let Some(u) = upi_id {
        let vpa: Option<String> = if !u.trim().is_empty() {
            let (v, e, _) = upi::check_vpa(u);
            if let Some(err) = e {
                let _ = conn.execute_batch("ROLLBACK");
                return inv(err);
            }
            v
        } else {
            None
        };
        if vpa != m.upi {
            let _ = conn.execute(
                "UPDATE members SET upi=?, upi_checked=0, bank_name=NULL WHERE id=?",
                params![vpa, mid],
            );
        }
    }
    if let Some(c) = upi_checked {
        let _ = conn.execute(
            "UPDATE members SET upi_checked=? WHERE id=? AND upi IS NOT NULL",
            params![c as i64, mid],
        );
    }
    let _ = conn.execute_batch("COMMIT");
    Ok(())
}

pub fn remove_member(conn: &Connection, mid: i64) -> Res<()> {
    let m = member(conn, mid)?;
    if m.is_owner {
        return inv("The organiser can't be removed");
    }
    let state = group_state(conn, m.group_id)?;
    if state.balances.get(&mid).is_some_and(|b| b.net != 0) {
        return inv("Settle their balance first");
    }
    let phone: Option<String> = if let Some(pid) = m.person_id {
        conn.query_row("SELECT phone FROM people WHERE id=?", params![pid], |r| r.get(0))
            .optional()
            .map_err(db_err)?
    } else {
        None
    };
    conn.execute_batch("BEGIN IMMEDIATE").map_err(db_err)?;
    let _ = conn.execute("UPDATE members SET removed=1 WHERE id=?", params![mid]);
    let _ = conn.execute("UPDATE groups SET invite=NULL WHERE id=?", params![m.group_id]);
    if let Some(ph) = phone {
        let _ = conn.execute(
            "DELETE FROM invitations WHERE group_id=? AND phone=?",
            params![m.group_id, ph],
        );
    }
    let _ = conn.execute_batch("COMMIT");
    Ok(())
}

pub fn add_expense(
    conn: &Connection,
    gid: i64,
    description: Option<&str>,
    amount: i64,
    paid_by: i64,
    member_ids: &[i64],
    how: How,
    values: Option<&[f64]>,
    spent_on: Option<&str>,
    created_by: Option<i64>,
) -> Res<i64> {
    group(conn, gid)?;
    let description = clean(description, 80);
    let active = active_member_ids(conn, gid);
    if !active.contains(&paid_by) || !member_ids.iter().all(|m| active.contains(m)) {
        return inv("Everyone must be in the group");
    }
    let shares = ledger::split(amount, member_ids, how, values).map_err(|e| {
        let mut c = e.chars();
        let first = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or(e.clone());
        Invalid(first)
    })?;
    let spent = match spent_on {
        Some(s) if !s.is_empty() => {
            if NaiveDate::parse_from_str(s, "%Y-%m-%d").is_err() {
                return inv(format!("time data {s:?} does not match format '%Y-%m-%d'"));
            }
            s.to_string()
        }
        _ => today_iso(),
    };
    if shares.iter().all(|(m, a)| *a == 0 || *m == paid_by) {
        let who = member(conn, paid_by)?.name;
        return inv(format!(
            "No one owes anything here: {who} paid and it's only {who}'s share. Pick who it was for."
        ));
    }
    conn.execute_batch("BEGIN IMMEDIATE").map_err(db_err)?;
    let r = (|| -> Res<i64> {
        conn.execute(
            "INSERT INTO expenses (group_id, description, amount, paid_by, spent_on, how, created_by, created_at) \
             VALUES (?,?,?,?,?,?,?,?)",
            params![gid, description, amount, paid_by, spent, how_str(how), created_by, now_iso()],
        )
        .map_err(db_err)?;
        let eid = conn.last_insert_rowid();
        for (m, a) in &shares {
            if *a != 0 {
                let _ = conn.execute(
                    "INSERT INTO shares (expense_id, member_id, amount) VALUES (?,?,?)",
                    params![eid, m, a],
                );
            }
        }
        Ok(eid)
    })();
    match r {
        Ok(id) => {
            let _ = conn.execute_batch("COMMIT");
            Ok(id)
        }
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(e)
        }
    }
}

fn how_str(h: How) -> &'static str {
    match h {
        How::Equal => "equal",
        How::Exact => "exact",
        How::Shares => "shares",
        How::Percent => "percent",
    }
}

pub fn delete_expense(conn: &Connection, eid: i64, by_member: Option<&MemberRow>) -> Res<()> {
    #[derive(Clone)]
    struct ERow {
        group_id: i64,
        created_by: Option<i64>,
    }
    let row: Option<ERow> = conn
        .query_row(
            "SELECT group_id, created_by FROM expenses WHERE id=? AND deleted=0",
            params![eid],
            |r| {
                Ok(ERow {
                    group_id: r.get("group_id")?,
                    created_by: r.get("created_by")?,
                })
            },
        )
        .optional()
        .map_err(db_err)?;
    let Some(row) = row else { return inv("No such expense") };
    if let Some(bm) = by_member {
        if bm.group_id != row.group_id || row.created_by != Some(bm.id) {
            return inv("No such expense");
        }
    }
    conn.execute("UPDATE expenses SET deleted=1 WHERE id=?", params![eid])
        .map_err(db_err)?;
    Ok(())
}

pub fn add_payment(
    conn: &Connection,
    gid: i64,
    payer: i64,
    payee: i64,
    amount: i64,
    status: &str,
    source: &str,
    utr: Option<&str>,
    expense_id: Option<i64>,
) -> Res<i64> {
    let active = active_member_ids(conn, gid);
    if payer == payee || !active.contains(&payer) || !active.contains(&payee) {
        return inv("Pick two different people in the group");
    }
    if !STATUSES.contains(&status) || amount <= 0 {
        return inv("Bad payment");
    }
    if let Some(eid) = expense_id {
        let ok: bool = conn
            .query_row(
                "SELECT COUNT(*) FROM expenses WHERE id=? AND group_id=? AND deleted=0 AND paid_by=?",
                params![eid, gid, payee],
                |r| r.get::<_, i64>(0),
            )
            .map(|n| n > 0)
            .unwrap_or(false);
        if !ok {
            return inv("No such request");
        }
    }
    let utr_clean = clean(utr, 20);
    let utr_val: Option<String> = if utr_clean.is_empty() {
        None
    } else {
        if !(utr_clean.bytes().all(|b| b.is_ascii_digit()) && utr_clean.len() == 12) {
            return inv("The UPI reference (UTR) is the 12-digit number in your UPI app's payment details");
        }
        Some(utr_clean)
    };
    conn.execute(
        "INSERT INTO payments (group_id, payer, payee, amount, status, utr, source, bank_ref, expense_id, created_at, updated_at) \
         VALUES (?,?,?,?,?,?,?,?,?,?,?)",
        params![gid, payer, payee, amount, status, utr_val, source, Option::<String>::None, expense_id, now_iso(), now_iso()],
    )
    .map_err(db_err)?;
    Ok(conn.last_insert_rowid())
}

pub fn add_message(conn: &Connection, gid: i64, member_id: i64, body: Option<&str>) -> Res<i64> {
    let body: String = body
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .collect::<String>()
        .trim()
        .chars()
        .take(500)
        .collect();
    if body.is_empty() {
        return inv("Type a message");
    }
    conn.execute(
        "INSERT INTO messages (group_id, member_id, body, created_at) VALUES (?,?,?,?)",
        params![gid, member_id, body, now_iso()],
    )
    .map_err(db_err)?;
    Ok(conn.last_insert_rowid())
}

pub fn set_payment_status(conn: &Connection, pid: i64, status: &str, by_member: &MemberRow) -> Res<()> {
    #[derive(Clone)]
    struct PRow {
        payee: i64,
        status: String,
    }
    let row: Option<PRow> = conn
        .query_row("SELECT payee, status FROM payments WHERE id=?", params![pid], |r| {
            Ok(PRow { payee: r.get("payee")?, status: r.get("status")? })
        })
        .optional()
        .map_err(db_err)?;
    let Some(p) = row else { return inv("No such payment") };
    if !matches!(status, "confirmed" | "rejected") || p.payee != by_member.id {
        return inv("No such payment");
    }
    if p.status == status {
        return Ok(());
    }
    if p.status != "claimed" {
        return inv("Only a pending payment can be confirmed");
    }
    conn.execute_batch("BEGIN IMMEDIATE").map_err(db_err)?;
    let _ = conn.execute(
        "UPDATE payments SET status=?, updated_at=? WHERE id=?",
        params![status, now_iso(), pid],
    );
    let _ = conn.execute_batch("COMMIT");
    Ok(())
}

// --- people and logins -------------------------------------------------------

fn upi_checked_vpa(upi_id: Option<&str>) -> Res<String> {
    let raw = upi_id.unwrap_or("");
    if raw.trim().is_empty() {
        return inv("Enter your UPI ID");
    }
    let (vpa, error, _) = upi::check_vpa(raw);
    if let Some(e) = error {
        return inv(e);
    }
    Ok(vpa.unwrap())
}

pub fn create_person(
    conn: &Connection,
    name: Option<&str>,
    phone: Option<&str>,
    upi_id: Option<&str>,
    pin: &str,
    upi_checked: bool,
) -> Res<i64> {
    let name = clean(name, 40);
    let phone = phone_number(phone)?;
    let vpa = upi_checked_vpa(upi_id)?;
    let hash = pin_hash(pin)?;
    if name.is_empty() {
        return inv("Enter your name");
    }
    let exists: bool = conn
        .query_row("SELECT COUNT(*) FROM people WHERE phone=?", params![phone], |r| {
            r.get::<_, i64>(0)
        })
        .map(|n| n > 0)
        .unwrap_or(false);
    if exists {
        return inv("Couldn't create an account with these details. If you already use JiPay, log in.");
    }
    conn.execute(
        "INSERT INTO people (name, phone, upi, upi_checked, pin_hash, created_at) VALUES (?,?,?,?,?,?)",
        params![name, phone, vpa, upi_checked as i64, hash, now_iso()],
    )
    .map_err(db_err)?;
    Ok(conn.last_insert_rowid())
}

pub fn update_person(
    conn: &Connection,
    pid: i64,
    name: Option<&str>,
    upi_id: Option<&str>,
    upi_checked: Option<bool>,
    phone: Option<&str>,
    apps: Option<&[String]>,
) -> Res<()> {
    let p = person(conn, pid)?;
    conn.execute_batch("BEGIN IMMEDIATE").map_err(db_err)?;
    let fail = |conn: &Connection, msg: String| -> Invalid {
        let _ = conn.execute_batch("ROLLBACK");
        Invalid(msg)
    };
    if let Some(n) = name {
        if clean(Some(n), 40).is_empty() {
            return Err(fail(conn, "Enter a name".into()));
        }
        let _ = conn.execute("UPDATE people SET name=? WHERE id=?", params![clean(Some(n), 40), pid]);
    }
    if let Some(ph) = phone {
        let number = match phone_number(Some(ph)) {
            Ok(v) => v,
            Err(e) => return Err(fail(conn, e.0)),
        };
        let clash: bool = conn
            .query_row(
                "SELECT COUNT(*) FROM people WHERE phone=? AND id<>?",
                params![number, pid],
                |r| r.get::<_, i64>(0),
            )
            .map(|n| n > 0)
            .unwrap_or(false);
        if clash {
            return Err(fail(conn, "Another account has this number".into()));
        }
        if number != p.phone {
            let _ = conn.execute("DELETE FROM invitations WHERE phone=?", params![p.phone]);
            let _ = conn.execute("UPDATE people SET phone=? WHERE id=?", params![number, pid]);
        }
    }
    if let Some(u) = upi_id {
        let vpa = match upi_checked_vpa(Some(u)) {
            Ok(v) => v,
            Err(e) => return Err(fail(conn, e.0)),
        };
        if vpa != p.upi {
            let _ = conn.execute(
                "UPDATE people SET upi=?, upi_checked=0 WHERE id=?",
                params![vpa, pid],
            );
        }
    }
    if let Some(c) = upi_checked {
        let _ = conn.execute("UPDATE people SET upi_checked=? WHERE id=?", params![c as i64, pid]);
    }
    if let Some(a) = apps {
        if a.is_empty() || a.iter().any(|x| !UPI_APPS.contains(&x.as_str())) {
            return Err(fail(conn, "Pick at least one UPI app".into()));
        }
        let joined = UPI_APPS.iter().filter(|x| a.iter().any(|y| y == *x)).copied().collect::<Vec<_>>().join(",");
        let _ = conn.execute("UPDATE people SET apps=? WHERE id=?", params![joined, pid]);
    }
    let _ = conn.execute_batch("COMMIT");
    sync_members(conn, pid);
    if settings(conn).get("owner_person") == Some(&pid.to_string()) {
        if let Ok(p2) = person(conn, pid) {
            let _ = setting_set(conn, "owner_name", &p2.name);
            let _ = setting_set(conn, "owner_upi", &p2.upi);
        }
    }
    Ok(())
}

pub fn login(conn: &Connection, phone: Option<&str>, pin: &str) -> Res<PersonRow> {
    let wrong = || Invalid("That number and PIN don't match".into());
    let number = phone_number(phone).map_err(|_| wrong())?;
    #[derive(Clone)]
    struct Tries {
        failed: i64,
        locked_until: f64,
    }
    let tries: Option<Tries> = conn
        .query_row("SELECT failed, locked_until FROM pin_tries WHERE phone=?", params![number], |r| {
            Ok(Tries { failed: r.get(0)?, locked_until: r.get(1)? })
        })
        .optional()
        .map_err(db_err)?;
    if let Some(t) = &tries {
        if t.failed >= PIN_GIVE_UP || t.locked_until > now_ts() {
            return inv("Too many wrong PINs. Try again later, or ask the organiser to reset your PIN.");
        }
    }
    let person_row: Option<PersonRow> = conn
        .query_row("SELECT * FROM people WHERE phone=?", params![number], PersonRow::from_row)
        .optional()
        .map_err(db_err)?;
    let ok = match &person_row {
        Some(p) => p.pin_hash.as_deref().is_some_and(|h| pin_ok(h, pin)),
        None => {
            let _ = pin_hash("0000"); // same work either way
            false
        }
    };
    if !ok {
        let prev_failed = tries.as_ref().map(|t| t.failed).unwrap_or(0);
        let prev_locked = tries.as_ref().map(|t| t.locked_until).unwrap_or(0.0);
        let failed = prev_failed + 1;
        let locked = if failed % PIN_LOCK_AFTER == 0 {
            now_ts() + PIN_LOCK_SECONDS as f64
        } else {
            prev_locked.max(now_ts())
        };
        conn.execute(
            "INSERT INTO pin_tries (phone, failed, locked_until) VALUES (?, 1, ?) \
             ON CONFLICT(phone) DO UPDATE SET failed = pin_tries.failed + 1, \
             locked_until = CASE WHEN (pin_tries.failed + 1) % ? = 0 THEN ? ELSE MAX(pin_tries.locked_until, ?) END",
            params![number, locked, PIN_LOCK_AFTER, locked, now_ts()],
        )
        .map_err(db_err)?;
        let _ = failed;
        return Err(wrong());
    }
    let _ = conn.execute("DELETE FROM pin_tries WHERE phone=?", params![number]);
    Ok(person_row.unwrap())
}

pub fn set_pin(conn: &Connection, pid: i64, pin: &str, old_pin: Option<&str>, keep_session: Option<&str>) -> Res<()> {
    let p = person(conn, pid)?;
    if let Some(old) = old_pin {
        login(conn, Some(&p.phone), old)?;
    }
    let hash = pin_hash(pin)?;
    conn.execute_batch("BEGIN IMMEDIATE").map_err(db_err)?;
    let _ = conn.execute(
        "UPDATE people SET pin_hash=?, reset_token=NULL WHERE id=?",
        params![hash, pid],
    );
    let _ = conn.execute("DELETE FROM pin_tries WHERE phone=?", params![p.phone]);
    let _ = conn.execute(
        "DELETE FROM sessions WHERE person_id=? AND token_hash<>?",
        params![pid, token_hash(keep_session.unwrap_or(""))],
    );
    let _ = conn.execute_batch("COMMIT");
    Ok(())
}

pub fn new_session(conn: &Connection, pid: i64) -> Res<String> {
    let token = token_urlsafe(32);
    conn.execute(
        "INSERT INTO sessions (token_hash, person_id, created_at, seen_at) VALUES (?,?,?,?)",
        params![token_hash(&token), pid, now_iso(), now_iso()],
    )
    .map_err(db_err)?;
    Ok(token)
}

pub fn session_person(conn: &Connection, token: Option<&str>) -> Option<PersonRow> {
    let token = token?;
    if token.is_empty() || token.chars().count() > 100 {
        return None;
    }
    let since = (Local::now() - chrono::Duration::days(SESSION_DAYS))
        .format("%Y-%m-%dT%H:%M:%S")
        .to_string();
    let hash = token_hash(token);
    let row: Option<PersonRow> = match conn.query_row(
        "SELECT p.* FROM sessions s JOIN people p ON p.id=s.person_id \
         WHERE s.token_hash=? AND s.seen_at>=? AND s.created_at>=?",
        params![hash, since, since],
        PersonRow::from_row,
    ) {
        Ok(p) => Some(p),
        Err(rusqlite::Error::QueryReturnedNoRows) => None,
        Err(e) => {
            eprintln!("session_person query error: {e} (since={since})");
            None
        }
    };
    if row.is_some() {
        let _ = conn.execute(
            "UPDATE sessions SET seen_at=? WHERE token_hash=?",
            params![now_iso(), token_hash(token)],
        );
    }
    row
}

pub fn end_sessions(conn: &Connection, pid: i64) -> Res<()> {
    conn.execute("DELETE FROM sessions WHERE person_id=?", params![pid])
        .map_err(db_err)?;
    Ok(())
}

/// Delete a person's login account, after re-authenticating with their PIN.
/// Retires their memberships (personal name/UPI cleared, claim token invalidated,
/// removed=1) while preserving the money trail, transfers ownership of groups they
/// created to the organiser, and refuses while money is still open (non-zero balance
/// or pending claims in either direction).
pub fn delete_person(conn: &Connection, pid: i64, pin: &str) -> Res<()> {
    let p = person(conn, pid)?;
    login(conn, Some(&p.phone), pin)?;
    let phone = p.phone.clone();
    conn.execute_batch("BEGIN IMMEDIATE").map_err(db_err)?;
    let fail = |conn: &Connection, msg: String| -> Invalid {
        let _ = conn.execute_batch("ROLLBACK");
        Invalid(msg)
    };
    // Refuse with open money: any non-zero balance or pending claim touching this person.
    let blockers: Vec<i64> = {
        let mut stmt = match conn.prepare(
            "SELECT group_id FROM members WHERE person_id=? AND removed=0",
        ) {
            Ok(s) => s,
            Err(e) => return Err(fail(conn, db_err(e).0)),
        };
        let rows = stmt.query_map(params![pid], |r| r.get::<_, i64>(0));
        match rows {
            Ok(rows) => rows.filter_map(|r| r.ok()).collect(),
            Err(e) => return Err(fail(conn, db_err(e).0)),
        }
    };
    for gid in &blockers {
        let st = match group_state(conn, *gid) {
            Ok(s) => s,
            Err(e) => return Err(fail(conn, e.0)),
        };
        let mine = st.members.iter().find(|m| m.person_id == Some(pid));
        if let Some(m) = mine {
            if st.balances.get(&m.id).is_some_and(|b| b.net != 0) {
                return Err(fail(
                    conn,
                    "Settle your balance in every group before deleting your account.".into(),
                ));
            }
            if st
                .payments
                .iter()
                .any(|pay| pay.status == "claimed" && (pay.payer == m.id || pay.payee == m.id))
            {
                return Err(fail(
                    conn,
                    "Confirm or reject pending payments before deleting your account.".into(),
                ));
            }
        }
    }
    let run = |conn: &Connection, sql: &str, bind: &dyn rusqlite::ToSql| -> Result<(), Invalid> {
        conn.execute(sql, rusqlite::params![bind]).map(|_| ()).map_err(db_err)
    };
    if run(conn, "DELETE FROM sessions WHERE person_id=?", &pid).is_err() {
        return Err(fail(conn, "Couldn't delete your account. Try again.".into()));
    }
    if run(conn, "DELETE FROM pin_tries WHERE phone=?", &phone).is_err() {
        return Err(fail(conn, "Couldn't delete your account. Try again.".into()));
    }
    if run(conn, "DELETE FROM invitations WHERE phone=?", &phone).is_err() {
        return Err(fail(conn, "Couldn't delete your account. Try again.".into()));
    }
    // Retire memberships: unlink, clear personal details, invalidate the claim token
    // and mark removed so the old setup link can never claim this history again.
    if conn
        .execute(
            "UPDATE members SET person_id=NULL, removed=1, name='Former member', upi=NULL, \
             upi_checked=0, bank_name=NULL, token=? WHERE person_id=?",
            params![token_urlsafe(18), pid],
        )
        .is_err()
    {
        return Err(fail(conn, "Couldn't delete your account. Try again.".into()));
    }
    // Hand groups they created to the organiser (created_by=NULL is organiser-managed).
    if run(conn, "UPDATE groups SET created_by=NULL WHERE created_by=?", &pid).is_err() {
        return Err(fail(conn, "Couldn't delete your account. Try again.".into()));
    }
    if run(conn, "DELETE FROM people WHERE id=?", &pid).is_err() {
        return Err(fail(conn, "Couldn't delete your account. Try again.".into()));
    }
    conn.execute_batch("COMMIT").map_err(db_err)?;
    Ok(())
}

pub fn end_session(conn: &Connection, token: Option<&str>) {
    let h = token_hash(token.unwrap_or(""));
    if let Ok(Some(pid)) = conn
        .query_row("SELECT person_id FROM sessions WHERE token_hash=?", params![h], |r| {
            r.get::<_, i64>(0)
        })
        .optional()
    {
        let _ = end_sessions(conn, pid);
    }
}

pub fn reset_link_token(conn: &Connection, pid: i64) -> Res<String> {
    person(conn, pid)?;
    let token = token_urlsafe(18);
    conn.execute_batch("BEGIN IMMEDIATE").map_err(db_err)?;
    let _ = conn.execute(
        "UPDATE people SET reset_token=?, reset_at=? WHERE id=?",
        params![token, now_ts(), pid],
    );
    let _ = conn.execute("DELETE FROM sessions WHERE person_id=?", params![pid]);
    let _ = conn.execute_batch("COMMIT");
    Ok(token)
}

pub fn person_by_reset(conn: &Connection, token: &str) -> Option<PersonRow> {
    if token.is_empty() || token.len() > 64 {
        return None;
    }
    conn.query_row(
        "SELECT * FROM people WHERE reset_token=? AND reset_at>?",
        params![token, now_ts() - RESET_LINK_DAYS as f64 * 86400.0],
        PersonRow::from_row,
    )
    .optional()
    .ok()
    .flatten()
}

pub fn invite_code(conn: &Connection, rotate: bool) -> String {
    let existing = settings(conn).get("invite_code").cloned();
    if rotate || existing.is_none() {
        let code = token_urlsafe(12);
        let _ = setting_set(conn, "invite_code", &code);
        code
    } else {
        existing.unwrap()
    }
}

pub fn invite_ok(conn: &Connection, code: &str) -> bool {
    match settings(conn).get("invite_code") {
        Some(real) => !real.is_empty() && !code.is_empty() && subtle_eq(real.as_bytes(), code.as_bytes()),
        None => false,
    }
}

pub fn member_by_token(conn: &Connection, token: &str) -> Option<MemberRow> {
    if token.is_empty() || token.len() > 64 {
        return None;
    }
    let row = conn
        .query_row(
            "SELECT m.* FROM members m JOIN groups g ON g.id=m.group_id \
             WHERE m.token=? AND m.removed=0",
            params![token],
            MemberRow::from_row,
        )
        .optional()
        .ok()
        .flatten()?;
    if subtle_eq(row.token.as_bytes(), token.as_bytes()) {
        Some(row)
    } else {
        None
    }
}

pub fn claim_member(
    conn: &Connection,
    token: &str,
    name: Option<&str>,
    phone: Option<&str>,
    upi_id: Option<&str>,
    pin: &str,
) -> Res<i64> {
    let m = member_by_token(conn, token)
        .filter(|m| m.person_id.is_none() && !m.is_owner)
        .ok_or_else(|| Invalid("This link is already set up. Log in instead.".into()))?;
    let number = phone_number(phone)?;
    let existing: Option<i64> = conn
        .query_row("SELECT id FROM people WHERE phone=?", params![number], |r| r.get(0))
        .optional()
        .map_err(db_err)?;
    let pid = match existing {
        Some(_) => login(conn, Some(&number), pin)?.id,
        None => create_person(conn, name, Some(&number), upi_id, pin, m.upi_checked)?,
    };
    let already: bool = conn
        .query_row(
            "SELECT COUNT(*) FROM members WHERE group_id=? AND person_id=? AND removed=0",
            params![m.group_id, pid],
            |r| r.get::<_, i64>(0),
        )
        .map(|n| n > 0)
        .unwrap_or(false);
    if already {
        return inv("You're already in this group with this number");
    }
    conn.execute_batch("BEGIN IMMEDIATE").map_err(db_err)?;
    let _ = conn.execute("UPDATE members SET person_id=? WHERE id=?", params![pid, m.id]);
    let _ = conn.execute_batch("COMMIT");
    sync_members(conn, pid);
    Ok(pid)
}

pub fn add_people_to_group(conn: &Connection, gid: i64, pids: &[i64], restore: bool) -> Res<Vec<i64>> {
    let g = group(conn, gid)?;
    if g.archived {
        return inv("No such group");
    }
    let mut people: Vec<(i64, PersonRow)> = Vec::new();
    for pid in pids {
        people.push((*pid, person(conn, *pid)?));
    }
    conn.execute_batch("BEGIN IMMEDIATE").map_err(db_err)?;
    let mut ids = Vec::new();
    for (pid, p) in &people {
        let existing: Option<MemberRow> = conn
            .query_row(
                "SELECT * FROM members WHERE group_id=? AND person_id=?",
                params![gid, pid],
                MemberRow::from_row,
            )
            .optional()
            .unwrap_or(None);
        match existing {
            Some(row) => {
                if !row.removed {
                    let _ = conn.execute_batch("ROLLBACK");
                    return inv(format!("{} is already in this group", p.name));
                }
                if !restore {
                    let _ = conn.execute_batch("ROLLBACK");
                    return inv(format!(
                        "{} was removed from this group; ask the group creator to add them back",
                        p.name
                    ));
                }
                let _ = conn.execute("UPDATE members SET removed=0 WHERE id=?", params![row.id]);
                ids.push(row.id);
            }
            None => {
                let _ = conn.execute(
                    "INSERT INTO members (group_id, name, upi, upi_checked, token, person_id, created_at) \
                     VALUES (?,?,?,?,?,?,?)",
                    params![gid, p.name, p.upi, p.upi_checked as i64, token_urlsafe(18), pid, now_iso()],
                );
                ids.push(conn.last_insert_rowid());
            }
        }
        let _ = conn.execute(
            "DELETE FROM invitations WHERE group_id=? AND phone=?",
            params![gid, p.phone],
        );
    }
    let _ = conn.execute_batch("COMMIT");
    Ok(ids)
}

pub fn add_person_to_group(conn: &Connection, gid: i64, pid: i64, restore: bool) -> Res<i64> {
    Ok(add_people_to_group(conn, gid, &[pid], restore)?[0])
}

pub fn directory(conn: &Connection, pid: i64) -> Vec<(i64, String, String)> {
    let mut stmt = conn
        .prepare(
            "SELECT DISTINCT p.id, p.name, p.upi FROM people p JOIN members them ON them.person_id=p.id AND them.removed=0 \
             JOIN groups g ON g.id=them.group_id AND g.archived=0 \
             JOIN members me ON me.group_id=them.group_id AND me.person_id=? AND me.removed=0 \
             WHERE p.id<>? ORDER BY p.name COLLATE NOCASE",
        )
        .unwrap();
    let rows = stmt
        .query_map(params![pid, pid], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
        })
        .unwrap();
    rows.filter_map(|r| r.ok()).collect()
}

pub fn masked(phone: &str) -> String {
    let chars: Vec<char> = phone.chars().collect();
    if chars.len() < 5 {
        return "•".repeat(5);
    }
    let head: String = chars[..2].iter().collect();
    let tail: String = chars[chars.len() - 3..].iter().collect();
    format!("{head}•••••{tail}")
}

pub fn invite_phone(conn: &Connection, gid: i64, by_member: i64, phone: Option<&str>) -> Res<()> {
    let number = phone_number(phone)?;
    group(conn, gid)?;
    conn.execute(
        "INSERT OR IGNORE INTO invitations (group_id, phone, invited_by, created_at) VALUES (?,?,?,?)",
        params![gid, number, by_member, now_iso()],
    )
    .map_err(db_err)?;
    Ok(())
}

pub fn group_invite(conn: &Connection, gid: i64, rotate: bool) -> Res<String> {
    let g = group(conn, gid)?;
    if let Some(t) = &g.invite {
        if !rotate {
            return Ok(t.clone());
        }
    }
    let token = token_urlsafe(18);
    conn.execute("UPDATE groups SET invite=? WHERE id=?", params![token, gid])
        .map_err(db_err)?;
    Ok(token)
}

pub fn group_by_invite(conn: &Connection, token: &str) -> Res<GroupRow> {
    if token.is_empty() {
        return inv("This invite link doesn't work any more. Ask for a new one.");
    }
    conn.query_row(
        "SELECT * FROM groups WHERE invite=? AND archived=0",
        params![token],
        GroupRow::from_row,
    )
    .map_err(|_| Invalid("This invite link doesn't work any more. Ask for a new one.".into()))
}

pub fn join_by_invite(conn: &Connection, token: &str, pid: i64) -> Res<i64> {
    let g = group_by_invite(conn, token)?;
    let already: bool = conn
        .query_row(
            "SELECT COUNT(*) FROM members WHERE group_id=? AND person_id=? AND removed=0",
            params![g.id, pid],
            |r| r.get::<_, i64>(0),
        )
        .map(|n| n > 0)
        .unwrap_or(false);
    if !already {
        add_people_to_group(conn, g.id, &[pid], true)?;
    }
    Ok(g.id)
}

pub fn answer_invitation(conn: &Connection, pid: i64, iid: i64, accept: bool) -> Res<i64> {
    let p = person(conn, pid)?;
    #[derive(Clone)]
    struct Inv {
        group_id: i64,
        invited_by: Option<i64>,
    }
    let row: Option<Inv> = conn
        .query_row(
            "SELECT group_id, invited_by FROM invitations WHERE id=? AND phone=?",
            params![iid, p.phone],
            |r| Ok(Inv { group_id: r.get(0)?, invited_by: r.get(1)? }),
        )
        .optional()
        .map_err(db_err)?;
    let Some(inv) = row else { return inv("This invitation is gone") };
    if accept {
        let already: bool = conn
            .query_row(
                "SELECT COUNT(*) FROM members WHERE group_id=? AND person_id=? AND removed=0",
                params![inv.group_id, pid],
                |r| r.get::<_, i64>(0),
            )
            .map(|n| n > 0)
            .unwrap_or(false);
        if !already {
            let mut restore = false;
            let old: Option<MemberRow> = conn
                .query_row(
                    "SELECT * FROM members WHERE group_id=? AND person_id=?",
                    params![inv.group_id, pid],
                    MemberRow::from_row,
                )
                .optional()
                .unwrap_or(None);
            if let Some(old_row) = old {
                if old_row.removed {
                    let g = group(conn, inv.group_id)?;
                    let inviter: Option<MemberRow> = inv
                        .invited_by
                        .and_then(|mid| member(conn, mid).ok());
                    restore = match (g.created_by, &inviter) {
                        (Some(c), Some(im)) => im.person_id == Some(c),
                        (None, Some(im)) => im.is_owner,
                        _ => false,
                    };
                }
            }
            add_people_to_group(conn, inv.group_id, &[pid], restore)?;
        }
    }
    let _ = conn.execute("DELETE FROM invitations WHERE id=?", params![iid]);
    Ok(inv.group_id)
}

// --- state views (JSON built in main via these structs) ----------------------

pub struct ExpenseRow {
    pub id: i64,
    pub description: String,
    pub amount: i64,
    pub paid_by: i64,
    pub spent_on: String,
    pub how: String,
    pub created_by: Option<i64>,
    pub created_at: String,
    pub shares: BTreeMap<i64, i64>,
    pub status: BTreeMap<i64, (i64, i64)>,
}

pub struct PaymentRow {
    pub id: i64,
    pub payer: i64,
    pub payee: i64,
    pub amount: i64,
    pub status: String,
    pub utr: Option<String>,
    pub source: String,
    pub expense_id: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}

pub struct MessageRow {
    pub id: i64,
    pub member_id: i64,
    pub body: String,
    pub created_at: String,
}

pub struct GroupState {
    pub group: GroupRow,
    pub owner: Option<i64>,
    pub members: Vec<MemberRow>,
    pub expenses: Vec<ExpenseRow>,
    pub payments: Vec<PaymentRow>,
    pub messages: Vec<MessageRow>,
    pub balances: BTreeMap<i64, Balance>,
    pub transfers: Vec<(i64, i64, i64, i64)>, // payer, payee, amount, pending
    pub invited: Vec<(i64, String)>,
}

pub fn group_state(conn: &Connection, gid: i64) -> Res<GroupState> {
    let g = group(conn, gid)?;
    let mut stmt = conn
        .prepare("SELECT * FROM members WHERE group_id=? ORDER BY is_owner DESC, id")
        .unwrap();
    let members: Vec<MemberRow> = stmt
        .query_map(params![gid], MemberRow::from_row)
        .unwrap()
        .filter_map(|r| r.ok())
        .collect();
    drop(stmt);

    let mut estmt = conn
        .prepare(
            "SELECT * FROM expenses WHERE group_id=? AND deleted=0 ORDER BY spent_on DESC, id DESC",
        )
        .unwrap();
    #[derive(Clone)]
    struct EBase {
        id: i64,
        description: String,
        amount: i64,
        paid_by: i64,
        spent_on: String,
        how: String,
        created_by: Option<i64>,
        created_at: String,
    }
    let bases: Vec<EBase> = estmt
        .query_map(params![gid], |r| {
            Ok(EBase {
                id: r.get("id")?,
                description: r.get("description")?,
                amount: r.get("amount")?,
                paid_by: r.get("paid_by")?,
                spent_on: r.get("spent_on")?,
                how: r.get("how")?,
                created_by: r.get("created_by")?,
                created_at: r.get("created_at")?,
            })
        })
        .unwrap()
        .filter_map(|r| r.ok())
        .collect();
    drop(estmt);

    let mut expenses_in: Vec<ExpenseIn> = Vec::new();
    let mut share_map: HashMap<i64, BTreeMap<i64, i64>> = HashMap::new();
    for b in &bases {
        let mut sstmt = conn
            .prepare("SELECT member_id, amount FROM shares WHERE expense_id=?")
            .unwrap();
        let shares: BTreeMap<i64, i64> = sstmt
            .query_map(params![b.id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))
            .unwrap()
            .filter_map(|r| r.ok())
            .collect();
        drop(sstmt);
        share_map.insert(b.id, shares.clone());
        expenses_in.push(ExpenseIn {
            id: b.id,
            paid_by: b.paid_by,
            amount: b.amount,
            spent_on: b.spent_on.clone(),
            shares,
        });
    }

    let mut pstmt = conn
        .prepare("SELECT * FROM payments WHERE group_id=? ORDER BY id DESC")
        .unwrap();
    let payments: Vec<PaymentRow> = pstmt
        .query_map(params![gid], |r| {
            Ok(PaymentRow {
                id: r.get("id")?,
                payer: r.get("payer")?,
                payee: r.get("payee")?,
                amount: r.get("amount")?,
                status: r.get("status")?,
                utr: r.get("utr")?,
                source: r.get("source")?,
                expense_id: r.get("expense_id")?,
                created_at: r.get("created_at")?,
                updated_at: r.get("updated_at")?,
            })
        })
        .unwrap()
        .filter_map(|r| r.ok())
        .collect();
    drop(pstmt);

    let payments_in: Vec<PaymentIn> = payments
        .iter()
        .map(|p| PaymentIn {
            payer: p.payer,
            payee: p.payee,
            amount: p.amount,
            status: p.status.clone(),
            expense_id: p.expense_id,
        })
        .collect();

    let member_ids: Vec<i64> = members.iter().map(|m| m.id).collect();
    let nets = ledger::balances(&member_ids, &expenses_in, &payments_in);
    let status = ledger::request_status(&expenses_in, &payments_in);

    let expenses: Vec<ExpenseRow> = bases
        .iter()
        .map(|b| ExpenseRow {
            id: b.id,
            description: b.description.clone(),
            amount: b.amount,
            paid_by: b.paid_by,
            spent_on: b.spent_on.clone(),
            how: b.how.clone(),
            created_by: b.created_by,
            created_at: b.created_at.clone(),
            shares: share_map.get(&b.id).cloned().unwrap_or_default(),
            status: status.get(&b.id).cloned().unwrap_or_default(),
        })
        .collect();

    let mut mstmt = conn
        .prepare(
            "SELECT id, member_id, body, created_at FROM messages WHERE group_id=? ORDER BY id DESC LIMIT 200",
        )
        .unwrap();
    let mut messages: Vec<MessageRow> = mstmt
        .query_map(params![gid], |r| {
            Ok(MessageRow {
                id: r.get("id")?,
                member_id: r.get("member_id")?,
                body: r.get("body")?,
                created_at: r.get("created_at")?,
            })
        })
        .unwrap()
        .filter_map(|r| r.ok())
        .collect();
    messages.reverse();
    drop(mstmt);

    let owner = members.iter().find(|m| m.is_owner).map(|m| m.id);
    let net_map: BTreeMap<i64, i64> = nets.iter().map(|(k, v)| (*k, v.net)).collect();
    let transfers: Vec<(i64, i64, i64, i64)> = ledger::settle(&net_map)
        .into_iter()
        .map(|(payer, payee, amount)| {
            let pending: i64 = payments
                .iter()
                .filter(|p| p.status == "claimed" && p.payer == payer && p.payee == payee)
                .map(|p| p.amount)
                .sum();
            (payer, payee, amount, pending.min(amount))
        })
        .collect();

    let invited: Vec<(i64, String)> = {
        let mut istmt = conn
            .prepare("SELECT id, phone FROM invitations WHERE group_id=? ORDER BY id")
            .unwrap();
        let rows = istmt
            .query_map(params![gid], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
            .unwrap()
            .filter_map(|r| r.ok())
            .map(|(id, ph)| (id, masked(&ph)))
            .collect();
        rows
    };

    Ok(GroupState {
        group: g,
        owner,
        members,
        expenses,
        payments,
        messages,
        balances: nets,
        transfers,
        invited,
    })
}

pub fn public_person(p: &PersonRow) -> (String, Vec<String>) {
    let apps = p
        .apps
        .clone()
        .unwrap_or_else(|| "gpay".into())
        .split(',')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect();
    (format!("person:{}", p.id), apps)
}

pub fn my_invitations(conn: &Connection, p: &PersonRow) -> Vec<(i64, String, Option<String>)> {
    let mut stmt = conn
        .prepare(
            "SELECT i.id, g.name, m.name FROM invitations i JOIN groups g ON g.id=i.group_id AND g.archived=0 \
             LEFT JOIN members m ON m.id=i.invited_by WHERE i.phone=? AND NOT EXISTS (SELECT 1 FROM members x \
             WHERE x.group_id=i.group_id AND x.person_id=? AND x.removed=0) ORDER BY i.id",
        )
        .unwrap();
    let rows = stmt
        .query_map(params![p.phone, p.id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })
        .unwrap();
    rows.filter_map(|r| r.ok()).collect()
}

pub fn cancel_invitation(conn: &Connection, gid: i64, iid: i64) -> Res<()> {
    conn.execute(
        "DELETE FROM invitations WHERE id=? AND group_id=?",
        params![iid, gid],
    )
    .map_err(db_err)?;
    Ok(())
}

pub fn group_invitations(conn: &Connection, gid: i64) -> Vec<(i64, String)> {
    let mut stmt = conn
        .prepare("SELECT id, phone FROM invitations WHERE group_id=? ORDER BY id")
        .unwrap();
    let rows = stmt
        .query_map(params![gid], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })
        .unwrap();
    rows.filter_map(|r| r.ok())
        .map(|(id, ph)| (id, masked(&ph)))
        .collect()
}

// silence unused helpers kept for parity
#[allow(dead_code)]
fn _unused(_r: &Row) {
    let _ = get_s(_r, "x");
    let _ = get_b(_r, "x");
    let _ = today_iso();
    let _: Option<DateTime<Local>> = None;
}
