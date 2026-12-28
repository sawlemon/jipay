CREATE TABLE IF NOT EXISTS groups (
    id INTEGER PRIMARY KEY, name TEXT NOT NULL, hub INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL, archived INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS members (
    id INTEGER PRIMARY KEY, group_id INTEGER NOT NULL REFERENCES groups(id), name TEXT NOT NULL,
    upi TEXT, upi_checked INTEGER NOT NULL DEFAULT 0, bank_name TEXT, token TEXT NOT NULL UNIQUE,
    is_owner INTEGER NOT NULL DEFAULT 0, removed INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS expenses (
    id INTEGER PRIMARY KEY, group_id INTEGER NOT NULL REFERENCES groups(id), description TEXT NOT NULL,
    amount INTEGER NOT NULL, paid_by INTEGER NOT NULL REFERENCES members(id), spent_on TEXT NOT NULL,
    how TEXT NOT NULL, created_by INTEGER REFERENCES members(id), created_at TEXT NOT NULL,
    deleted INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS shares (
    expense_id INTEGER NOT NULL REFERENCES expenses(id), member_id INTEGER NOT NULL REFERENCES members(id),
    amount INTEGER NOT NULL, PRIMARY KEY (expense_id, member_id));
CREATE TABLE IF NOT EXISTS payments (
    id INTEGER PRIMARY KEY, group_id INTEGER NOT NULL REFERENCES groups(id),
    payer INTEGER NOT NULL REFERENCES members(id), payee INTEGER NOT NULL REFERENCES members(id),
    amount INTEGER NOT NULL, status TEXT NOT NULL, utr TEXT, source TEXT NOT NULL, bank_ref TEXT,
    created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS bank_txns (
    key TEXT PRIMARY KEY, ref TEXT, date TEXT NOT NULL, amount INTEGER NOT NULL, direction TEXT NOT NULL,
    name TEXT NOT NULL, vpa TEXT NOT NULL, file TEXT NOT NULL, status TEXT NOT NULL, payment_id INTEGER,
    note TEXT, seen_at TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS payments_group ON payments(group_id);
CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS messages (
    id INTEGER PRIMARY KEY, group_id INTEGER NOT NULL REFERENCES groups(id),
    member_id INTEGER NOT NULL REFERENCES members(id), body TEXT NOT NULL, created_at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS people (
    id INTEGER PRIMARY KEY, name TEXT NOT NULL, phone TEXT NOT NULL UNIQUE, upi TEXT NOT NULL,
    upi_checked INTEGER NOT NULL DEFAULT 0, pin_hash TEXT, failed INTEGER NOT NULL DEFAULT 0,
    locked_until REAL NOT NULL DEFAULT 0, reset_token TEXT UNIQUE, created_at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS sessions (
    token_hash TEXT PRIMARY KEY, person_id INTEGER NOT NULL REFERENCES people(id),
    created_at TEXT NOT NULL, seen_at TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS pin_tries (
    phone TEXT PRIMARY KEY, failed INTEGER NOT NULL DEFAULT 0, locked_until REAL NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS invitations (
    id INTEGER PRIMARY KEY, group_id INTEGER NOT NULL REFERENCES groups(id), phone TEXT NOT NULL,
    invited_by INTEGER REFERENCES members(id), created_at TEXT NOT NULL, UNIQUE (group_id, phone));
