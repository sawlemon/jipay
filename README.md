# JiPay

Bill splitting with UPI settle-up. One small Rust binary serves a phone-first
web app from `site/`; all data lives in one SQLite file (`split.db`, same format
as the previous Python deployment).

Live deployments:

- Member app: https://split.sawlemon.fyi/
- Organiser admin: https://split.home.sawlemon.fyi/ (tailnet only, behind Caddy login)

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
- Accounts are phone + PIN (scrypt-hashed). Deleting an account needs your PIN,
  retires your memberships, hands groups you created to the organiser, and is
  refused while you have open balances or pending payment claims.

## UI

Native iOS-style grouped UI (design A): light/dark themes following the device
by default, with a remembered sun/moon toggle; slide transitions; mounted
Chat/Expenses tabs; floating glass bottom bars; touch targets of at least 44px
with primary actions in the bottom thumb zone. The app stays a 430px phone
column on iPad and desktop.

## Run locally

```sh
cargo build --release --manifest-path rust/Cargo.toml

# Member (public) role
SPLIT_ROLE=public \
SPLIT_BIND=127.0.0.1:8801 \
SPLIT_DB=/tmp/jipay-dev.db \
SPLIT_SITE=$PWD/site \
SPLIT_ORIGIN=http://127.0.0.1:8801 \
SPLIT_PUBLIC_BASE=http://127.0.0.1:8801 \
  rust/target/release/split-server
```

Open http://127.0.0.1:8801/ . Sign-up needs an invite code: the organiser can
share one from the admin app, or set `invite_code` in the `settings` table.

Tests: `cargo test --manifest-path rust/Cargo.toml`

## Run it on your server

You need Docker with Compose. The published image is public, so the server only
pulls it; nothing compiles on the host. Run two containers (member + admin)
sharing one data directory for `split.db`:

```yaml
services:
  jipay-admin:
    image: ghcr.io/sawlemon/jipay:latest
    restart: unless-stopped
    user: "1000:1000"
    read_only: true
    ports:
      - "127.0.0.1:8078:8078"
    volumes:
      - ./data:/data
    environment:
      SPLIT_ROLE: admin
      SPLIT_BIND: 0.0.0.0:8078
      SPLIT_DB: /data/split.db
      SPLIT_SITE: /app/site
      SPLIT_ORIGIN: https://admin.example.com
      SPLIT_PUBLIC_BASE: https://example.com
      TZ: Asia/Kolkata

  jipay-public:
    image: ghcr.io/sawlemon/jipay:latest
    restart: unless-stopped
    user: "1000:1000"
    read_only: true
    ports:
      - "127.0.0.1:8079:8079"
    volumes:
      - ./data:/data
    environment:
      SPLIT_ROLE: public
      SPLIT_BIND: 0.0.0.0:8079
      SPLIT_DB: /data/split.db
      SPLIT_SITE: /app/site
      SPLIT_ORIGIN: https://example.com
      TZ: Asia/Kolkata
```

1. Create the data directory first, owned by UID 1000:
   `mkdir -p data && chown 1000:1000 data`
2. Put the compose file next to it and start:
   `docker compose up -d`
3. Put a reverse proxy with HTTPS in front (Caddy, Nginx, Cloudflare Tunnel,
   Tailscale, etc.): proxy your public hostname to `127.0.0.1:8079` and keep
   the admin port (`8078`) private to your tailnet/LAN with its own login.
   The `SPLIT_ORIGIN` values must match the public URLs exactly, or writes
   will be rejected as cross-origin.
4. Open the admin app, set your name and UPI ID under **Your UPI ID**, then
   share the signup link from the admin home so friends can make accounts.
5. Back up `./data` (it holds the single `split.db` file) like any other
   database. To upgrade, pull the new image and recreate the containers;
   to roll back, pin the previous digest (see Deploy below).

Without Docker, build on a capable machine and copy the binary:
`cargo build --release --manifest-path rust/Cargo.toml`, then run
`rust/target/release/split-server` with the environment variables in the table
below and `SPLIT_SITE` pointing at `site/`. Use a process manager (systemd,
pm2, etc.) to keep it running, and back up the SQLite file.

## Roles and environment

The same binary runs in two roles (`SPLIT_ROLE=admin|public`), normally as two
containers sharing one SQLite file. Writes must be JSON with `X-Split: 1` from
the role's own origin.

| Variable | Meaning |
| --- | --- |
| `SPLIT_ROLE` | `admin` or `public` |
| `SPLIT_BIND` | `host:port` to listen on |
| `SPLIT_DB` | Path to `split.db` |
| `SPLIT_SITE` | Static site directory (`/app/site` in the image) |
| `SPLIT_ORIGIN` | The role's own public origin (CSRF check on writes) |
| `SPLIT_PUBLIC_BASE` | Public base URL used in invite links |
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

Current pin (iOS redesign, PR #1): `sha256:a37e72ea89e15393530125c197b4650ea4db753df88cd6dd6636da8b4ac0cca8`

## Layout

- `rust/src/main.rs` — HTTP server, routing, auth/rate limits
- `rust/src/db.rs` — SQLite store, PIN hashes, sessions, account deletion
- `rust/src/ledger.rs` — paise arithmetic, splits, balances, settle-up
- `rust/src/upi.rs` — UPI ID checks and pay links
- `rust/src/schema.sql` — database schema
- `site/` — frontend (`member.html`/`member.js`, `admin.html`/`admin.js`,
  shared `common.js`, `style.css`, `theme-init.js`)
- `docs/screenshots/` — README screenshots (synthetic data only)
