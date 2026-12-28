# JiPay

Bill splitting with UPI settle-up. One small Rust binary serves a phone-first
web app from `site/`; all data lives in one SQLite file (`split.db`, same format
as the previous Python deployment).

Live deployments:

- Member app: https://split.sawlemon.fyi/
- Organiser admin: https://split.home.sawlemon.fyi/ (tailnet only, behind Caddy login)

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
