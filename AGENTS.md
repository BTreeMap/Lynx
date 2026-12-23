# AGENTS.md

Lynx = self-hosted URL shortener. Rust/Axum backend, React/Vite dashboard embedded via `rust-embed`, SQLite or PostgreSQL. Two HTTP servers in one process: management (API + dashboard, default 8080, authenticated) and redirect (default 3000, public).

## Docs

- README: users and operators, humanized prose, no implementation detail. This file: what next code change needs, caveman. `docs/PERFORMANCE.md`: redirect server, caches, click and analytics paths. `docs/MEASURING.md`: how to measure, what a result proves. `tests/README.md`: test harnesses. `.github/workflows/README.md`: CI and release flows.
- Docs and comments state current truth only. No history: no "was", "previously", "no longer", no decision dates, no story of how code got here. Git keeps history. Exception: dated snapshots in `docs/benchmarks/` are evidence, append-only while code they measured exists.
- Line stays only while next change needs it. Settled or stale = delete. Change = edit line in place, never append correction.
- README must name every route and every env var the code reads. `scripts/check-docs-drift.sh` checks; run it after touching routes or config.

## Principles

Ranked; earlier wins on conflict. Every rule below serves one.

1. Stored links never break.
2. Management port trusts only verified identity.
3. Redirect path does no avoidable work.
4. Both databases behave the same.
5. Least code, least runtime.
6. Dashboard state lives in types.

## 1. Stored links never break

- Live deployments exist. Any schema or stored-format change keeps existing rows valid and readable.
- `urls` rows never deleted. Trigger `prevent_urls_delete` (SQLite) / `prevent_urls_delete_trigger`, `prevent_urls_truncate_trigger` (PostgreSQL) refuses DELETE and TRUNCATE. Keep them. Retire link = `is_active` false; redirect answers 410.
- No migration files. Each backend's `init()` (`src/storage/sqlite.rs`, `src/storage/postgres.rs`) creates schema at every boot: must stay idempotent (`IF NOT EXISTS`, guarded `ALTER`). New column = default or backfill. Never drop or rename column holding data without copying it first. Only exception: `users.email`, erased on purpose (`storage/forget_emails.rs`): dropping column alone leaves its bytes in file, so SQLite empties table under `secure_delete`, PostgreSQL rewrites it. `tests/user_emails.rs` reads database files byte by byte.
- Tables: `urls`, `url_history`, `users`, `admin_users`, `analytics`; SQLite adds FTS5 tables `urls_fts_code`, `urls_fts_url` kept in step by triggers. `init()` = authoritative column list.
- Destination change = `update_url` only; writes old destination to `url_history` first. History only grows. Restore = dashboard sends history entry's URL through `PATCH`; no restore endpoint.
- Destination stored only if `models::location_header` accepts it (visible ASCII, tab): create, update handlers check, answer 400. Redirect cache builds `Location` with same function. Storage layer does not check; old rows may hold raw bytes, redirect answers 500 for them.
- Short code = any string, 1 to `SHORT_CODE_MAX_LENGTH` bytes, never over `models::MAX_SHORT_CODE_BYTES` (config clamps). `CachedStorage` answers longer code as unknown before cache and database: cache counts entries, public port picks keys, so key size must stay bounded. API paths carry it base64url, no padding (`api/code_param.rs`, `frontend/src/lib/base64.ts`). Redirect port takes it raw: path after first `/`, percent-decoded, query dropped.
- Random code: length 3 up; `build.rs` precomputes table (`required_successes.in`) deciding when collisions mean move to next length.
- Clicks buffered in memory, flushed every `CACHE_FLUSH_INTERVAL_SECS`; analytics every `ANALYTICS_FLUSH_INTERVAL_SECS`. SIGTERM/SIGINT flushes both before exit (`run_server`). Keep shutdown exact: external harness asserts click totals survive restart.

## 2. Management port trusts only verified identity

- `AuthService::authenticate` → `AuthClaims`. `oauth`: Bearer JWT, checked against JWKS, issuer, audience. `cloudflare`: `Cf-Access-Jwt-Assertion`, checked against team certs, audience. `none`: fixed admin, sub `00000000-0000-0000-0000-000000000000`.
- `AUTH_MODE=none` for tests and trials only. Never weaken a check to make a test pass.
- Every `/api` route except `/health`, `/auth/mode` sits behind `auth_middleware` (`api/routes.rs`). New route goes inside protected router.
- Admin = claim (`is_admin`, `roles`, `role`) or row in `admin_users` (`is_user_admin`). Deactivate, reactivate: admin. Update, history: owner or admin (`authorize_url_mutation`). List, search: own links unless admin.
- User id = `sub` claim, only identity anywhere. `/user/info` upserts `users`, and gives `email` claim back for display. Email never stored, never logged, never in query: `users` has no column for it.
- Cursors = payload + HMAC-SHA256 (`cursor.rs`), key from `LYNX_SERVER_SECRET`. Client never builds one.
- Never log `DATABASE_URL`, tokens, secrets.
- sqlx takes static SQL only. Dynamic SQL needs `AssertSqlSafe`: allowed only when every interpolated piece comes from code (enum match, constant, integer), never from request.

## 3. Redirect path does no avoidable work

- Redirect port = own HTTP/1 server (`src/redirect/`), not Axum. Shared-nothing: accept task deals connections round-robin to one thread per CPU; each core owns its connections, hot table (`hot.rs`), pending clicks, pending analytics events. Model and accepted HTTP subset in `docs/PERFORMANCE.md`; change path, cache, click or analytics flow = update that file.
- Hit on core's hot table, per request: no lock, no shared write, no allocation, no task spawn, no await. Only shared read = cache epoch. Keep it so; `benches/redirect_hot_path.rs` shows cost of each step.
- One read buffer, one write buffer per connection. All complete requests in a read answered with one write.
- Miss goes to `CachedStorage::get_redirect` on main runtime (Moka, no TTL, capacity `CACHE_MAX_ENTRIES`, database behind). Unknown codes never enter hot table.
- Every write that changes link (deactivate, reactivate, update) raises code's change counter, invalidates code in Moka, then bumps cache epoch (`invalidate_cache`; bulk: `invalidate_all`). Order matters: epoch last. Do it after an error too: change may be saved. New mutation without it = stale redirects forever. Create raises counter only: hot tables hold no unknown code.
- Database read can finish before a change and reach Moka after it. So every Moka entry carries counter value from before its read, and reader refuses entry older than changes it must see (`read_through`). Nothing enters Moka without stamp.
- Handler that changes link runs save inside `api::finish`: client may leave after commit and before invalidation, and Axum then drops handler.
- Cache is per process. Second process on same database serves stale links. CLI commands are separate processes: same limit.
- Clicks: counted in core's slot, handed to click actor every `ACTOR_FLUSH_INTERVAL_MS`, on slot reuse, on shutdown. Never dropped: displaced link hands over before slot reused. Actor queue full = merge into shared `DashMap`, never block.
- Analytics event built on core from borrowed request headers; GeoIP lookup at flush, not per request.
- Request with body, unknown method, oversized or malformed head: refuse, close when framing unsure. Never guess where next request starts.
- No change makes any path slower. Show it by construction (new path does subset of old work: same or fewer system calls, database round trips, allocations, locks, shared writes) or by measurement in ABBA order (`docs/MEASURING.md`). Commit body says which. Crate feature that changes runtime internals (tokio `parking_lot`, allocator) counts as used: keep it unless measurement says drop.
- Performance claim needs evidence: bench case plus ABBA same-machine runs of server CPU per redirect, analytics on and off, dated file in `docs/benchmarks/`. Method in `docs/MEASURING.md`.

## 4. Both databases behave the same

- All persistence through `Storage` trait (`storage/trait_def.rs`). No pool or query in handlers.
- Search without text = filters alone, one query for both databases (`storage/browse.rs`, `QueryBuilder`). Same order and cursor as list.
- Schema or query change lands in `sqlite.rs` and `postgres.rs` together. Mind dialect: `?` vs `$1`, `AUTOINCREMENT` vs `BIGSERIAL`, FTS5 vs `pg_trgm` (optional; `LIKE` works without).
- Integration tests run on both (`DATABASE_BACKEND`). Change touching storage: run both before commit.
- CI database image: `postgres:18-alpine3.23`.

## 5. Least code, least runtime

- Runs on Linux only. No code, CI job or binary for another system.
- First check problem exists, then simplest design. Prefer deleting to adding. One implementation per concern. Abstraction only for second real use.
- Invalid states unrepresentable; push invariants into types. Errors via `Result`, `?`, `thiserror`; `anyhow` at boundaries. Never swallow.
- Comments rare: only what code cannot say. No doc comments restating names.
- New code in small single-purpose files. `storage/sqlite.rs`, `storage/postgres.rs`, `storage/cached.rs`, `analytics/aggregator.rs`, `main.rs` oversized: split when a change needs room, not as drive-by.
- No `.clone()`, `Arc`, `Box<dyn _>` to quiet borrow checker; redesign data flow. Real shared ownership (pool, `Arc<dyn Storage>`) fine.
- Image = `scratch` plus static musl `/lynx` plus CA bundle plus empty `/home/lynx` (uid 1000). No shell, no loader, no shared library. Runs read-only with no capabilities and `no-new-privileges`; external harness starts it that way. Only write path: `/home/lynx` (SQLite). New runtime file only if binary cannot run without it. Keep uid 1000 and `/home/lynx/lynx.db`: deployed SQLite volumes depend on them. arm64 binary is non-PIE (Rust aarch64 musl has no static-pie); accepted.
- Binary uses mimalloc on every target (`main.rs`), Microsoft's own bindings pinned to a release tag: musl malloc holds one global lock, and all shipped artifacts share one allocator. Tests and benches link the library, so they keep system allocator.
- Dependencies latest stable, no unused crate or feature. Test-only crate goes in `[dev-dependencies]`, never behind optional feature.
- Current time = `clock::unix_now()`; no other clock reading code. Official actions pinned to `v{major}`. TypeScript follows what `typescript-eslint` accepts.
- Config = env vars only (`config/mod.rs`). New var: README table, same commit.
- Listen address = one `*_ADDR` variable per server, read by `config/listen.rs`; default every interface. `[::]` socket shows IPv4 client as `::ffff:a.b.c.d`: take `to_canonical()` before use.

## 6. Dashboard state lives in types

- Pure module holds types, reducer, selectors; imports no React (`auth/model.ts`; `components/urls/` `linkCollection.ts`, `filters.ts`, `destinations.ts`; `components/analytics/` `days.ts`, `dimensions.ts`). Hook runs it against network and browser. Component renders. Derive during render; no stored copy of derivable state.
- Exclusive states = `readonly` discriminated union, matched exhaustively, closed with `assertNever`. No bag of booleans.
- Reads via `useRemoteQuery` → `RemoteData<T>`; aborts on key change. No hand-rolled loading flags.
- HTTP only through `apiClient` (`src/api.ts`): base URL, bearer token, code encoding, typing. Never `fetch`/`axios` in components. Wire types in `src/types.ts`. Token only via `auth/tokenStore.ts`.
- Parse untrusted input once at boundary (`parseServerConfig`, `decodeShortCodeFromApi`).
- Tests: `x.test.ts` beside `x.ts`, node environment, pure modules only. New union variant, refused transition, parser rejection each get a case.
- Platform APIs must be Baseline widely available. Never patch built-in prototypes.
- Look and small controls = `frontend/src/kit/`, same files as in Serval and Eider (its tests differ: vitest here). Read its `README.md` before any screen work. Change there = same change in all three. App's own CSS (`src/index.css`) stays tiny: new class only when kit has none. No Tailwind, no web font, no chart library, no second icon set. Import through `#kit/` (`imports` in `package.json`).
- Light and dark follow device. No switch.
- Search and filters live in address (`filters.ts`), so Back, reload and bookmark keep them. Link page gets that address in router state for its back arrow.
- User shows as email for self, first 8 characters of id for others. Full id always copyable (`UserId`, menus): admin acts on other people's links by it.
- History entry says who replaced destination. `destinationsOf` turns it into who chose it.
- Chart asks for hours and counts them by user's own days: server's `day` group is UTC. Aggregate `Unknown` in time group = clicks whose lookup is pending, so today.
- What can be done with link = `useLinkActions`, one menu for row and page. Deactivate always asks. Reactivate, restore never ask: each undoes itself.
- Error text from server shown as is (`extractErrorMessage`), so write API messages for user: what failed, then what to do. Cause of 500 goes to log, not to user.
- `public/favicon.svg` = only icon source. `src/face.tsx` holds same shapes; rasters from `scripts/icons.sh` (rsvg-convert, ImageMagick, run by hand). Keep all four icon links in `index.html`; `tests/publicAssets.test.ts` checks both.
- Standalone dev: `npm run dev` (port 5173), `VITE_API_URL`, `VITE_REDIRECT_URL` in `frontend/.env`.

## Commands

```bash
cd frontend && npm ci && npm run verify          # build, lint, test
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings -A clippy::too_many_arguments
DATABASE_BACKEND=sqlite cargo test
DATABASE_BACKEND=postgres DATABASE_URL=postgresql://lynx:lynx_password@localhost:5432/lynx cargo test --tests
bash scripts/check-docs-drift.sh
```

`build.rs` runs `npm install` and `npm run build` when npm is on PATH and `frontend/package.json` exists, then `rust-embed` embeds `frontend/dist`. Otherwise build uses whatever `frontend/dist` holds; Dockerfile relies on that, its own stage runs `npm run verify`. Toolchain: Rust stable (image pins 1.100.1), Node 26. `docker build .` needs nothing prebuilt.

Black-box suite against running server (ignored by default):

```bash
LYNX_E2E_CONTAINER=lynx LYNX_E2E_CONCURRENCY=100 \
  cargo test --test external_harness -- --ignored --test-threads=1 --nocapture
```

GeoIP tests download MaxMind files, skip when download fails. Done = commands above pass, storage change checked on both databases, test added for changed behavior. CI gate: `pr-quality-gate.yml`, on pull requests to `main` or by manual dispatch.

## Layout

| Path | Concern |
|---|---|
| `src/main.rs` | CLI (`admin`, `user`, `patch`, `analytics`), server startup, shutdown |
| `src/config/` | Every setting, from env |
| `src/auth/` | Token validation: OIDC, Cloudflare Access, none |
| `src/api/` | Management routes, handlers, analytics API, embedded dashboard |
| `src/redirect/` | Redirect server: per-core connection loop, hot table, HTTP subset |
| `src/storage/` | `Storage` trait, SQLite, PostgreSQL, cache and click actor |
| `src/analytics/` | Client IP extraction, GeoIP, aggregator |
| `src/cursor.rs` | Signed pagination cursors |
| `build.rs` | Code-length table, frontend build |
| `frontend/src/kit/` | Look shared with Serval and Eider |
| `frontend/src/` | Dashboard |
| `tests/` | Integration tests; `external/` black-box and load benchmark; `performance_harness` flamegraphs (pprof) |
| `benches/` | Divan microbenchmarks |
| `.github/skills/` | Submodule of [BTreeMap/SKILLs](https://github.com/BTreeMap/SKILLs); read-only here, `sync-skills.yml` bumps it |

## Commits

Conventional Commits. Imperative, capitalized subject, 70 characters max. Body wrapped at 72, says why. See `.github/skills/git-commit/SKILL.md`. Small commits, each one builds. End every commit with:

```text
Co-authored-by: Joe Fang <25814618+MinecraftFuns@users.noreply.github.com>
Co-Authored-By: Claude <noreply@anthropic.com>
```

No tool, session or tracking links in commit messages.
