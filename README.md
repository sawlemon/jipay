# JiPay

Bill splitting with UPI settle-up. The server is a small Rust binary (`rust/`)
serving the static frontend in `site/`; data is one SQLite file (`split.db`,
shared format with the previous Python deployment).

## Deploy

GitHub Actions builds `ghcr.io/sawlemon/jipay:<sha>` (and `:latest`) on every
push to `main`. The homelab host pulls that image — it never compiles.

Environment (both roles, `SPLIT_ROLE=admin|public`):

- `SPLIT_BIND` — `0.0.0.0:<port>`
- `SPLIT_DB` — path to `split.db`
- `SPLIT_SITE` — `/app/site`
- `SPLIT_ORIGIN` — the role's own public origin (CSRF check on writes)
- `SPLIT_PUBLIC_BASE` — public base URL used in invite links
- `TZ` — `Asia/Kolkata`
