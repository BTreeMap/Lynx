# AGENTS.md

Lynx = self-hosted URL shortener. Rust/Axum backend, React/Vite dashboard embedded via `rust-embed`, PostgreSQL 16 or later. Two HTTP servers in one process: management (API + dashboard, default 8080, authenticated) and redirect (default 3000, public).

## Writing

- README = front page for users and operators, short humanized prose: one sentence that defines app, pictures, first start, features, then what user cannot undo and limits. No implementation detail. This file: what next code change needs, caveman. `tests/README.md`: test harnesses. `.github/workflows/README.md`: CI and release flows.
- `docs/` = for experienced operator or engineer, register of systems paper: exact terms, each mechanism with its cost and consequence, each number with its conditions, sentences that connect cause and effect. No hype, no history. Same section names in all four apps, in this order, where app has subject: Deployment model, Authentication, Authorization, Storage, Backup and recovery, Upgrades, Limits, Configuration.
- File names in `docs/` = one vocabulary for Lynx, Serval, Eider and Nuthatch. Lower case, hyphens, noun for subject, then variant: `operations.md` (deploy, access, recovery, configuration), `api.md` (endpoints), `performance.md` (design for speed), `measurement.md` (method), `benchmarks/<date>-<subject>.md` (one record), `screens-light.webp`, `screens-dark.webp` (README pictures). Title = app, then subject. New purpose = one new noun of same kind, added here in all four. Capitals only for names that tools look for: `README.md`, `AGENTS.md`, `LICENSE`.
- README pictures = two phone screens (390x660 at 2x) side by side, rounded, transparent around, WebP quality 80. Example data only, and names from outside services in their real shape. Shown screen changes = both pictures change, same PR.
- Text on screen, in CLI, log and errors = least that works. Three jobs only: name a thing, say what a choice costs before it is made, say how to recover from failure. None of them, or screen already says it = delete. Standard term; no hype, no homely words ("bound to its hostname", not "belongs to it forever"). Heading, label = noun. Button = verb. Labels of one set = one shape. Full sentence only for note, question, log line, server's error. Error on screen = cause alone, phrase of 24 characters: one line on phone. No status code, no exception name. Place says what failed, button says what to do next. One name per thing. Placeholder = name of value, never question or advice. Server "responds" and "returns"; whoever runs it = "server administrator". No dash, no "(s)", no "optional".
- Comment = reason code cannot show: outside behavior, order, hazard, stored format, unit, measured cost. Every reader pays for it, and it goes stale unseen: try better name first. Caveman, one line, about ten words. Never restates name, type or next line. No banners. Same for doc comments, unless tool prints them (clap help).
- Docs and comments state current truth only. No history: no "was", "previously", "no longer", no decision dates, no story of how code got here. Git keeps history. Exception: dated snapshots in `docs/benchmarks/` are evidence, append-only while code they measured exists.
- Line stays only while next change needs it. Settled or stale = delete. Change = edit line in place, never append correction.
- `docs/api.md` names every route, `docs/operations.md` every env var the code reads. `scripts/check-docs-drift.sh` checks; run it after touching routes or config.
- Setup = `docker-compose.yml` and `.env`, same shape in Lynx, Serval, Eider and Nuthatch. Compose file needs no edit for a setting: it sets `DATABASE_URL`, stops with a reason when required variable is missing, passes all of `.env`. README shows one finished `.env`: secret, address, sign-in, each group with one line of comment above, never beside: `docker run --env-file` takes that for value. No `.env.example`: second copy goes stale.
- New or changed environment variable: update `src/config/mod.rs` and table in `docs/operations.md` together. Into README only if every deployment needs it.

## Principles

Ranked; earlier wins on conflict. Every rule below serves one.

1. Stored links never break.
2. Management port trusts only verified identity.
3. Redirect path does no avoidable work.
4. Least code, least runtime.
5. Dashboard state lives in types.

## 1. Stored links never break

- Live deployments exist. Any schema or stored-format change keeps existing rows valid and readable.
- `urls` rows never deleted. Triggers `prevent_urls_delete_trigger`, `prevent_urls_truncate_trigger` refuse DELETE and TRUNCATE. `url_history` rows never change: triggers `url_history_only_grows`, `url_history_stays` refuse UPDATE too. Keep them. Retire link = `is_active` false; redirect answers 410.
- Schema = `migrations/`, run by `sqlx::migrate!` at every start, CLI included. Schema change = new file and a check in `tests/upgrade.rs`. Never edit applied file: sqlx compares checksums, refuses to start. Never drop or rename column holding data without copying it first.
- Tables: `urls`, `url_history`, `users`, `visits`. Search uses `pg_trgm` indexes on `urls`.
- All SQL in `src/db/`, one module per subject, plain functions over pool. Link change goes through `LinkCache` (`src/cache/`), never straight to `db::links`: cache would serve old link. Other reads and writes call `db` directly. CLI = own process, no cache.
- Destination change = `db::links::update` only; writes old destination to `url_history` first. History only grows. Restore = dashboard sends history entry's URL through `PATCH`; no restore endpoint.
- Destination stored only if `handlers::destination` accepts it: absolute URL, and `models::location_header` can send it (visible ASCII, tab). Create, update handlers check, answer 400. Redirect cache builds `Location` with same function. `db::links` does not check; old rows may hold raw bytes, redirect answers 500 for them.
- Short code = any string, 1 to `models::MAX_SHORT_CODE_BYTES` bytes, trimmed when created. `LinkCache` answers longer code as unknown before cache and database: cache counts entries, public port picks keys, so key size must stay bounded. API paths carry it base64url, no padding (`api/code_param.rs`, `frontend/src/lib/base64.ts`). Redirect port takes it raw: path after first `/`, percent-decoded, query dropped.
- Random code: 3 characters while free ones are found. First one draw, plain insert. Taken = one statement looks up 4 codes of each length, 3 to 6, takes first free. None free = same again, all one character longer, up to `MAX_SHORT_CODE_BYTES`. `crowded` bit only decides which statement goes first: wrong bit costs time, never longer code. No statistics, nothing to relearn after restart.
- Clicks buffered in memory, flushed every `CACHE_FLUSH_INTERVAL_SECS`; analytics every `ANALYTICS_FLUSH_INTERVAL_SECS`. SIGTERM/SIGINT flushes both before exit (`run_server`). Keep shutdown exact: external harness asserts click totals survive restart.
- Input: take all that standard allows, and some drift: longer, padded, other case. Refuse only what no honest client sends, such as NUL, which PostgreSQL text cannot hold: 4xx, never 500, and honest requests pay nothing for check. Output: exactly as standard says.
- Length = one `len()` when value is saved, in server only. Bytes: name 256, line 1,024, note 16 KiB, link 64 KiB, text 8 MiB. Page allows a quarter in UTF-16 units (`kit/sizes.ts`) and says when text is longer, never `maxLength`: it cuts pasted text unseen. Columns = `text`, no length. What software makes (id, key, token) = its own format, no size here. Whole request = twice largest honest one, at least.

## 2. Management port trusts only verified identity

- `AuthService::authenticate` → `AuthClaims`. `oauth`: Bearer JWT. `cloudflare`: `Cf-Access-Jwt-Assertion`. Both: one `TokenValidator` (`auth/token.rs`): signature, `iss`, `aud`, `exp`, all required, since `jsonwebtoken` alone lets missing claim pass. Key set: renewed in background, old keys stay if that fails, unknown key id = at most one fetch in 30 s, in task that client cannot cancel. Provider outage never stops start, never makes known key wait. `none`: fixed admin, sub `00000000-0000-0000-0000-000000000000`.
- `AUTH_MODE=none` for tests and trials only. Never weaken a check to make a test pass.
- Every `/api` route except `/health`, `/auth/mode` sits behind `auth_middleware` (`api/routes.rs`). New route goes into `signed_in`, and into `tests/access.rs`: who may use it.
- Admin = claim (`is_admin`, `roles`, `role`) or `users.promoted_at` set (`is_user_admin`). Deactivate, reactivate: admin. Rest of one link, clicks too: creator or admin (`authorized_link`, creator first: no query for own link). List, search: `Filter::visible_to` says what caller may see, `created_by` only narrows it.
- User id = `sub` claim, only identity anywhere. `/user/info` upserts `users`, and gives `email` claim back for display. Email never stored, never logged, never in query: `users` has no column for it.
- Cursors = payload + HMAC-SHA256 (`cursor.rs`), key from `LYNX_SERVER_SECRET`. Client never builds one.
- Never log `DATABASE_URL`, tokens, secrets.
- SQL text comes from code only. Query with optional parts = `QueryBuilder`: `push` takes literals or enum match, every request value goes through `push_bind`.

## 3. Redirect path does no avoidable work

- Redirect port = own HTTP/1 server (`src/redirect/`), not Axum. Shared-nothing: accept task deals connections round-robin to one thread per CPU; each core owns its connections, hot table (`hot.rs`), pending clicks, pending analytics events. Model and accepted HTTP subset in `docs/performance.md`; change path, cache, click or analytics flow = update that file.
- Hit on core's hot table, per request: no lock, no shared write, no allocation, no task spawn, no await. Only shared read = cache epoch. Keep it so; `benches/redirect_hot_path.rs` shows cost of each step.
- One read buffer, one write buffer per connection. All complete requests in a read answered with one write.
- Miss goes to `LinkCache::redirect` on main runtime (Moka, no TTL, capacity `CACHE_MAX_ENTRIES`, database behind). Unknown codes never enter hot table.
- Every write that changes link (deactivate, reactivate, update) raises code's change counter, invalidates code in Moka, then bumps cache epoch (`invalidate`). Order matters: epoch last. Do it after an error too: change may be saved. New mutation without it = stale redirects forever. Create raises counter only: hot tables hold no unknown code.
- Database read can finish before a change and reach Moka after it. So every Moka entry carries counter value from before its read, and reader refuses entry older than changes it must see (`read_through`). Nothing enters Moka without stamp.
- Handler that changes link runs save inside `api::finish`: client may leave after commit and before invalidation, and Axum then drops handler.
- Cache is per process. Second process on same database serves stale links. CLI commands are separate processes: same limit.
- Clicks: counted in core's slot, handed to click counter every `ACTOR_FLUSH_INTERVAL_MS`, on slot reuse, on shutdown. Never dropped: displaced link hands over before slot reused. Counter queue full = merge into shared `DashMap`, never block.
- Analytics event built on core from borrowed request headers; GeoIP lookup at flush, not per request.
- Request with body, unknown method, oversized or malformed head: refuse, close when framing unsure. Never guess where next request starts.
- No change makes any path slower. Show it by construction (new path does subset of old work: same or fewer system calls, database round trips, allocations, locks, shared writes) or by measurement in ABBA order (`docs/measurement.md`). Commit body says which. Crate feature that changes runtime internals (tokio `parking_lot`, allocator) counts as used: keep it unless measurement says drop.
- Performance claim needs evidence: bench case plus ABBA same-machine runs of server CPU per redirect, analytics on and off, dated file in `docs/benchmarks/`. Method in `docs/measurement.md`.

## 4. Least code, least runtime

- Runs on Linux only. No code, CI job or binary for another system.
- First check problem exists, then simplest design. Prefer deleting to adding. One implementation per concern. Abstraction only for second real use.
- Invalid states unrepresentable; push invariants into types. Errors via `Result`, `?`, `thiserror`; `anyhow` at boundaries. Never swallow.
- New code in small single-purpose files. `analytics/aggregator.rs`, `api/handlers.rs`, `main.rs` oversized: split when a change needs room, not as drive-by.
- No `.clone()`, `Arc`, `Box<dyn _>` to quiet borrow checker; redesign data flow. Real shared ownership (pool, `Arc<LinkCache>`) fine.
- Image = `scratch` plus static musl `/lynx` plus CA bundle. No shell, no loader, no shared library. Runs as uid 1000, read-only, with no capabilities and `no-new-privileges`; external harness starts it that way. Writes no file. New runtime file only if binary cannot run without it. arm64 binary is non-PIE (Rust aarch64 musl has no static-pie); accepted.
- Binary uses mimalloc on every target (`main.rs`), Microsoft's own bindings pinned to a release tag: musl malloc holds one global lock, and all shipped artifacts share one allocator. Tests and benches link the library, so they keep system allocator.
- Dependencies latest stable, no unused crate or feature. Test-only crate goes in `[dev-dependencies]`, never behind optional feature.
- Current time = `clock::unix_now()`; no other clock reading code. Official actions pinned to `v{major}`. TypeScript follows what `typescript-eslint` accepts.
- Config = env vars only (`config/mod.rs`), read with `setting`, `choice`, `switch`: value that does not parse stops start, never falls back to default. New var: table in `docs/operations.md`, same commit.
- Listen address = one `*_ADDR` variable per server, read by `config/listen.rs`; default every interface. `[::]` socket shows IPv4 client as `::ffff:a.b.c.d`: take `to_canonical()` before use.

## 5. Dashboard state lives in types

- Pure module holds types, reducer, selectors; imports no React (`auth/model.ts`; `components/urls/` `filters.ts`, `destinations.ts`; `components/analytics/` `days.ts`, `dimensions.ts`). Hook runs it against network and browser. Component renders. Derive during render; no stored copy of derivable state.
- Exclusive states = `readonly` discriminated union, matched exhaustively, closed with `assertNever`. No bag of booleans.
- Every read = `Source` in `src/sources.ts`, shown by `useAnswer`. No hand-rolled loading flags. Rules for old and fresh answers and for parts of unknown height: kit README, "What takes time".
- Link page stands from first frame: head and number from pressed row (router `state`), chart from days alone, its line lies flat until clicks are here. First page's sources (`sourcesOf`) are read before first render, beside sign-in check: new page = add it there.
- Changed link: `showLink` puts it on its page and in every remembered list.
- HTTP only through `apiClient` (`src/api.ts`): base URL, bearer token, code encoding, typing. Never `fetch`/`axios` in components. Wire types in `src/types.ts`. Token only via `auth/tokenStore.ts`.
- Parse untrusted input once at boundary (`parseServerConfig`, `decodeShortCodeFromApi`).
- Tests: `x.test.ts` beside `x.ts`, node environment, pure modules only. New union variant, refused transition, parser rejection each get a case.
- Platform APIs must be Baseline widely available. Never patch built-in prototypes.
- Look and small controls = `frontend/src/kit/`, same files as in Serval, Eider and Nuthatch (its tests import vitest here). Read its `README.md` before any screen work. Change there = same change in all four. App's own CSS (`src/index.css`) stays tiny: new class only when kit has none. No Tailwind, no web font, no chart library, no second icon set. Import through `#kit/` (`imports` in `package.json`).
- History mark = `Patches` from whole destination URL: same destination, same mark. Editor shows on it, and by `UserId` after date, only when someone else. Restore shows only where destination differs from live one.
- Light and dark follow device. No switch.
- New page starts at top (`usePlace`), same page with other filters stays.
- Search and filters live in address (`filters.ts`), so Back, reload and bookmark keep them. Admin starts with everyone's links and narrows by `Whose` (kit) beside heading, same as in Serval. Link page gets that address in router state for its back arrow.
- User shows as email for self, first 8 characters of id for others. Full id always copyable (`UserId`, menus): admin acts on other people's links by it.
- History entry says who replaced destination. `destinationsOf` turns it into who chose it.
- Chart asks for hours and counts them by user's own days: server's `day` group is UTC. Aggregate `Unknown` in time group = clicks whose lookup is pending, so today.
- What can be done with link = `useLinkActions`, one menu for row and page. Deactivate always asks. Reactivate, restore never ask: each undoes itself.
- Error text from server shown as is (`extractErrorMessage`), so write API messages for user. Cause of 500 goes to log, not to user.
- `public/favicon.svg` = only icon source. `src/face.tsx` holds same shapes; rasters from `scripts/icons.sh` (rsvg-convert, ImageMagick, run by hand). Keep all four icon links in `index.html`; `tests/public-assets.test.ts` checks both.
- Standalone dev: `npm run dev` (port 5173) proxies `/api` to `localhost:8080`. `VITE_API_URL`, `VITE_REDIRECT_URL` in `frontend/.env` name other servers.

## Commands

```bash
cd frontend && npm ci && npm run verify          # build, lint, test
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings -A clippy::too_many_arguments
DATABASE_URL=postgresql://lynx:lynx@localhost:5432/lynx cargo test
bash scripts/check-docs-drift.sh
```

`build.rs` runs `npm install` and `npm run build` when npm is on PATH and `frontend/package.json` exists, then `rust-embed` embeds `frontend/dist`. Otherwise build uses whatever `frontend/dist` holds; Dockerfile relies on that, its own stage runs `npm run verify`. Toolchain: Rust stable (image pins 1.100.1), Node 26. `docker build .` needs nothing prebuilt.

Black-box suite against running server (ignored by default):

```bash
LYNX_E2E_CONTAINER=lynx LYNX_E2E_CONCURRENCY=100 \
  cargo test --test external_harness -- --ignored --test-threads=1 --nocapture
```

GeoIP tests download MaxMind files, skip when download fails. `#[sqlx::test]` gives test a migrated database of its own (`DATABASE_URL` user must be allowed to create databases). CI runs PostgreSQL 16 and 18. Done = commands above pass, test added for changed behavior. CI gate: `quality-gate.yml`, on pull requests to `main` or by manual dispatch.

## Layout

| Path | Concern |
|---|---|
| `src/main.rs` | CLI (`admin`, `user`, `patch`, `analytics`), server startup, shutdown |
| `src/config/` | Every setting, from env |
| `src/auth/` | Token validation: OIDC, Cloudflare Access, none |
| `src/api/` | Management routes, handlers, analytics API, embedded dashboard |
| `src/redirect/` | Redirect server: per-core connection loop, hot table, HTTP subset |
| `migrations/` | Database schema |
| `src/db/` | Pool, migrations at start, every query |
| `src/cache/` | Link cache in front of `db::links`, click counter |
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
