# JiPay

Bill splitting with UPI settle-up. One small Rust binary serves a phone-first
web app from `site/`; all data lives in one SQLite file (`split.db`, same format
as the previous Python deployment).

There is no admin console. Everyone uses the same member app. Server-side
help (PIN resets, lockouts, signup links) is done from the command line with
the same binary — see [Operator tasks](#operator-tasks-cli).

## Screenshots

All screenshots use synthetic sample data (Sample User, Priya Sample, and
similar fake names). No real accounts, amounts, or UPI IDs are shown.

<p>
  <img src="docs/screenshots/home-dark.png" alt="JiPay home screen in dark mode" width="220">
  <img src="docs/screenshots/chat-dark.png" alt="Group chat with a split request card" width="220">
  <img src="docs/screenshots/expenses-dark.png" alt="Expenses tab with balances" width="220">
  <img src="docs/screenshots/split-dark.png" alt="Splitting an amount evenly" width="220">
  <img src="docs/screenshots/profile-dark.png" alt="Profile screen with UPI ID" width="220">
</p>

## What it does

- Create or join a group, chat, and send split requests (evenly, exact amounts,
  by shares with steppers, or by percentage). Blank exact/percent rows split the
  remainder equally.
- Pay directly in any UPI app (Google Pay, PhonePe, Paytm, or copy the UPI ID).
  A payment is only a claim until the recipient confirms it arrived.
- Balances and settle-up transfers are computed per group; Expenses shows
  action cards only when you must act.
- Archived groups are not listed on Home. A single **Archived · N** pill at
  the foot of Home (shown only when archived groups exist) opens a separate
  Archived page; opening a group there shows it read-only with a
  **Restore group** button (group creator only, or any member if the
  creator account is gone). All other writes stay closed while archived.
- Accounts are phone + PIN (scrypt-hashed). Deleting an account needs your PIN,
  retires your memberships (your groups and history stay for everyone else),
  and is refused while you have open balances or pending payment claims.

## UI

Native iOS-style grouped UI (design A): light/dark themes following the device
by default, with a remembered sun/moon toggle; slide transitions; mounted
Chat/Expenses tabs; floating glass bottom bars; touch targets of at least 44px
with primary actions in the bottom thumb zone. The app stays a 430px phone
column on iPad and desktop. The Archived pill sits in normal flow at the foot
of Home, clear of the sticky tab bar.

## Run locally

```sh
cargo build --release --manifest-path rust/Cargo.toml

SPLIT_BIND=127.0.0.1:8801 \
SPLIT_DB=/tmp/jipay-dev.db \
SPLIT_SITE=$PWD/site \
SPLIT_ORIGIN=http://127.0.0.1:8801 \
SPLIT_PUBLIC_BASE=http://127.0.0.1:8801 \
  rust/target/release/split-server
```

Open http://127.0.0.1:8801/ . First run creates `split.db` with no signup
code, so nobody can sign up yet — make one with the operator CLI below.

Tests: `cargo test --manifest-path rust/Cargo.toml`

## Run it on your server

You need Docker with Compose. The published image is public, so the server only
pulls it; nothing compiles on the host. One container serves the app; its only
state is `split.db` in the data directory:

```yaml
services:
  jipay:
    image: ghcr.io/sawlemon/jipay:latest
    restart: unless-stopped
    user: "1000:1000"
    read_only: true
    ports:
      - "127.0.0.1:8079:8079"
    volumes:
      - ./data:/data
    environment:
      SPLIT_BIND: 0.0.0.0:8079
      SPLIT_DB: /data/split.db
      SPLIT_SITE: /app/site
      SPLIT_ORIGIN: https://example.com
      SPLIT_PUBLIC_BASE: https://example.com
      TZ: Asia/Kolkata
```

1. Create the data directory first, owned by UID 1000:
   `mkdir -p data && chown 1000:1000 data`
2. Put the compose file next to it and start:
   `docker compose up -d`
3. Put a reverse proxy with HTTPS in front (Caddy, Nginx, Cloudflare Tunnel,
   Tailscale, etc.): proxy your public hostname to `127.0.0.1:8079`.
   `SPLIT_ORIGIN` and `SPLIT_PUBLIC_BASE` must be that exact public URL, or
   writes will be rejected as cross-origin and invite links will point at the
   wrong host.
4. Create a signup link and share it so friends can make accounts:
   `docker compose exec jipay split-server invite-code`
5. Back up `./data` (it holds the single `split.db` file) like any other
   database. To upgrade, pull the new image and recreate the container;
   to roll back, pin the previous digest (see Deploy below).

Without Docker, build on a capable machine and copy the binary:
`cargo build --release --manifest-path rust/Cargo.toml`, then run
`rust/target/release/split-server` with the environment variables in the table
below and `SPLIT_SITE` pointing at `site/`. Use a process manager (systemd,
pm2, etc.) to keep it running, and back up the SQLite file.

## Operator tasks (CLI)

There is no admin web console. The same binary has operator subcommands that
work directly on `SPLIT_DB` (restart is not needed; SQLite handles both):

```sh
# Print a one-use PIN reset link (valid 3 days, logs that account out everywhere)
split-server reset-pin 9876543210

# Clear PIN lockout for a number (5 wrong PINs lock for 15 minutes; 20 need a reset)
split-server unlock 9876543210

# Print the signup link (creates a code on first use)
split-server invite-code

# Replace the signup code (old /join/ links stop working)
split-server invite-rotate
```

With Docker: `docker compose exec jipay split-server reset-pin 9876543210`
(adjust the service name). Send the printed link to the person out-of-band
(and only to them) — anyone with it can set a new PIN.

## Environment

Writes must be JSON with `X-Split: 1` from the app's own origin. The binary
ignores any legacy `SPLIT_ROLE` value (older two-container deployments can
drop it).

| Variable | Meaning |
| --- | --- |
| `SPLIT_BIND` | `host:port` to listen on |
| `SPLIT_DB` | Path to `split.db` |
| `SPLIT_SITE` | Static site directory (`/app/site` in the image) |
| `SPLIT_ORIGIN` | The app's own public origin (CSRF check on writes) |
| `SPLIT_PUBLIC_BASE` | Public base URL used in invite/reset links |
| `TZ` | Time zone, for example `Asia/Kolkata` |

## Deploy

GitHub Actions (`.github/workflows/images.yml`) builds
`ghcr.io/sawlemon/jipay:<commit-sha>` and `:latest` on every push to `main`
that touches `rust/**` or `site/**`. The homelab host only pulls and runs the
image; it never compiles.

The homelab compose file (`sawlemon/homelab`, `stacks/split/compose.yml`) pins
the image by digest:

```yaml
image: ghcr.io/sawlemon/jipay:latest@sha256:<digest>
```

So deploying a merge is two steps: merge here, wait for the image build, then
bump the digest pin in homelab and merge that PR. Rollback is reverting the pin
(the database file format is unchanged).

Current pin (archived-pill overlap fix, PR #7): `sha256:63803b22570077a4f2200a20ec4e10aef883b42efa4548c6d575d3d12d2852fe`

> Older deployments pinned that digest ran one member container plus a
> separate admin container (`SPLIT_ROLE=admin`). The admin container and
> console are removed in this change; the member container alone serves
> everyone. See the homelab migration notes in that repo's README.

## Layout

- `rust/src/main.rs` — HTTP server, routing, auth/rate limits, operator CLI
- `rust/src/db.rs` — SQLite store, PIN hashes, sessions, account deletion
- `rust/src/ledger.rs` — paise arithmetic, splits, balances, settle-up
- `rust/src/upi.rs` — UPI ID checks and pay links
- `rust/src/schema.sql` — database schema
- `site/` — frontend (`member.html`/`member.js`, shared `common.js`,
  `style.css`, `theme-init.js`)
- `docs/screenshots/` — README screenshots (synthetic data only)
