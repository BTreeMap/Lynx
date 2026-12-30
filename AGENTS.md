# AGENTS.md

Lynx = self-hosted URL shortener. Rust/Axum backend, React/Vite dashboard embedded via `rust-embed`, PostgreSQL 16 or later. Two HTTP servers in one process: management (API + dashboard, default 8080, authenticated) and redirect (default 3000, public). Goal: link that keeps working, answered at least cost.

## How to use this file

- Principle = who relies on app, for what, and why they cannot guard it themselves. Ranked by how hard harm is to undo: earlier wins.
- Line under it = what principle already decided here, or fact code cannot show: outside behavior, hazard, measured cost. Line and principle disagree = principle holds, fix line.
- Case without line: ask principle's question, decide. Add line, with its reason, only if next change would decide wrong without it.
- Rule seems wrong for case: say so. Never work around it quietly.
- Fact changed = edit line in place. No history: git keeps it.
- Common principles hold same lines in Lynx, Serval, Eider and Nuthatch down to "Here". Change there = same change in all four.

## Principles

1. Link handed out keeps working. Short link is printed, posted and saved by people nobody can reach. Code can be rewritten any day; link cannot be called back. Ask: does every link and row that any earlier release made still work and mean same?
2. Only verified identity manages; anyone else gets redirect, nothing more. Management port can point any link anywhere, and every reader of link follows. Public port takes bytes from anyone. Ask: who vouches for this caller, and what does wrong one get or cost?
3. Redirect answers from link as last saved. Cache holds copies, and visitor cannot tell copy from truth. Ask: is answer same with cache empty, and with cache filled just before last write?
4. Every claim is checked. Code changes and sentence stays: claim that nothing checks turns false unseen, and next change builds on it. Ask: what would show this false, and did I see it fail?
5. Request does only work its answer needs; no change makes any path slower. Cost is paid on every request, forever. Loss too small to notice is never found later, so only line that holds is none. Ask: what is least this answer needs? Is new path subset of old work, or where is measurement?
6. Nothing without need. Every line, dependency, setting and word is read, kept up and open to attack while it exists; second copy of a fact goes stale. Ask: does problem exist, is this simplest answer, where else is it said?
7. Interface is calm, exact, consistent. Person reads screen in middle of other work, often on phone: each word, movement and difference between apps costs attention, lost input costs work. Ask: does person need this to act now, and what of theirs is lost if it fails?

## 1. Link handed out keeps working

Live deployments exist.

Database itself refuses loss, so defect in code cannot cause it:
- `urls` rows never deleted: triggers `prevent_urls_delete_trigger`, `prevent_urls_truncate_trigger` refuse DELETE and TRUNCATE. `url_history` rows never change: `url_history_only_grows`, `url_history_stays` refuse UPDATE too. Keep them. Retire link = `is_active` false; redirect answers 410.
- Destination change = `db::links::update` only: writes old destination to `url_history` first, unless new one is same. Restore = dashboard sends history entry's URL through `PATCH`; no restore endpoint.

Schema moves forward only; rows of every earlier release stay valid:
- Schema = `migrations/`, run by `sqlx::migrate!` at every start, CLI included. Change = new file and check in `tests/upgrade.rs`. Never edit applied file: sqlx compares checksums, refuses to start. Never drop or rename column that holds data without copying it first.

Value is checked when saved, never when read: stricter check must not unmake stored link.
- Destination stored only if `handlers::destination` accepts it: absolute URL that `models::location_header` can send (visible ASCII, tab). Create and update check, answer 400. Redirect cache builds `Location` with same function. `db::links` does not check; row that holds raw bytes gets 500 from redirect.
- Short code = any string, 1 to `models::MAX_SHORT_CODE_BYTES` bytes, trimmed when created. Not `.` or `..` between slashes: browser removes those from address. API paths carry it base64url, no padding (`api/code_param.rs`, `frontend/src/lib/base64.ts`). Redirect port takes it raw: path after first `/`, percent-decoded, query dropped.
- Random code = shortest length with free code, from 3 characters: one draw and plain insert, then one statement that tries 4 codes of each length, 3 to 6, then all one character longer. `crowded` bit only decides which statement goes first: wrong bit costs time, never longer code. No statistics, nothing to relearn after restart.

Click counted = click kept:
- Clicks and visits wait in memory: core counts, hands both over as one message each every `ACTOR_FLUSH_INTERVAL_MS` and on shutdown, `Tally` (`tally.rs`) adds up and saves at intervals. SIGTERM, SIGINT save all before exit (`run_server`).
- Batch counts once: sums stay readable until commit, wait again after refusal, and `db::once` asks PostgreSQL about commit whose answer was lost.

Answer can get lost on its way, and browser then sends POST again by itself: same request twice = same result. Create with own code finds link that first one made.

Client is someone else's software, value may be pasted from anywhere: honest one is never refused, never cut.
- Input: take all that standard allows, and some drift: longer, padded, other case. Refuse only what no honest client sends, such as NUL, which PostgreSQL text cannot hold: 4xx, never 500, and honest request pays nothing for check. Output: exactly as standard says.
- Length = one `len()` where value is saved, in server only. Bytes: name 256, line 1,024, note 16 KiB, link 64 KiB, text 8 MiB. Page allows a quarter in UTF-16 units (`SIZE` of `noiseless`) and says when text is longer; never `maxLength`, which cuts pasted text unseen. Columns = `text`, no length. What software makes (id, key, token) = its own format, no size here. Whole request = twice largest honest one, at least.

## 2. Only verified identity manages

Identity comes from verifier alone:
- `AuthService::authenticate` returns `Caller`, only source of identity in handlers. `oauth`: Bearer JWT. `cloudflare`: `Cf-Access-Jwt-Assertion`. Both: one `TokenValidator` (`auth/token.rs`), RSA keys only: signature, `iss`, `aud`, `exp`, `sub`, all required, since `jsonwebtoken` alone lets missing claim pass.
- Key set: renewed in background, old keys stay if that fails, unknown key id = at most one fetch in 30 s, in task that client cannot cancel. Provider outage never stops start, never makes known key wait: provider's trouble must not lock out who holds good token.
- User id = `sub` claim, only identity anywhere. `/user/info` upserts `users`, gives `email` claim back for display. Email never stored, never logged, never in query: `users` has no column for it.
- `AUTH_MODE=none`: fixed admin, sub `00000000-0000-0000-0000-000000000000`. For tests and trials only. Never weaken a check to make a test pass.

Every route says who may use it:
- Every `/api` route except `/health`, `/auth/mode` sits behind `auth_middleware` (`api/routes.rs`). New route goes into `signed_in`, and into `tests/access.rs`: who may use it.
- Admin = claim (`is_admin`, `roles`, `role`) or `users.promoted_at` set (`is_admin`). Deactivate, reactivate: admin. Rest of one link, clicks too: creator or admin (`authorized_link`, creator first: no query for own link). List, search: `Filter::visible_to` says what caller may see, `created_by` only narrows it.
- Cursor = payload + HMAC-SHA256 (`cursor.rs`), key from `LYNX_SERVER_SECRET`. Client never builds one.

Request value never becomes code, secret never reaches log:
- SQL text comes from code only. Query with optional parts = `QueryBuilder`: `push` takes literals or enum match, every request value goes through `push_bind`.
- Never log `DATABASE_URL`, tokens, secrets. Cause of 500 goes to log, not to user.

Public port: each request costs bounded work, and server never guesses.
- Answer that may change says `no-store`: Chrome keeps 410 without it for good, Cloudflare 302, 404 and 410 of codes that look like files for minutes.
- Request with body, unknown method, oversized or malformed head: refuse, close when framing is unsure. Never guess where next request starts: proxy in front may guess otherwise.
- Key size stays bounded: cache counts entries, public port picks keys. `LinkCache` answers code over `MAX_SHORT_CODE_BYTES` as unknown before cache and database. Unknown code never enters hot table.

## 3. Redirect answers from link as last saved

- Copies, nearest first: core's hot table (`redirect/hot.rs`), then Moka (`LinkCache::cached`, on core, no TTL, capacity `CACHE_MAX_ENTRIES`), then database (`LinkCache::redirect`, on main runtime).
- All SQL in `src/db/`, one module per subject, plain functions over pool. Link change goes through `LinkCache` (`src/cache/`), never straight to `db::links`: cache would serve old link. Other reads and writes call `db` directly.
- Every write that changes link (deactivate, reactivate, update) raises code's change counter, invalidates code in Moka, then bumps cache epoch (`invalidate`). Order matters: epoch last. Do it after an error too: change may be saved. New mutation without it = stale redirects forever. Create raises counter only: hot tables hold no unknown code.
- Database read can finish before a change and reach Moka after it. So every Moka entry carries counter value from before its read, and reader refuses entry older than changes it must see (`read_through`). Nothing enters Moka without stamp.
- Handler that changes link runs save inside `api::finish`: client may leave after commit and before invalidation, and Axum then drops handler.
- Cache is per process. Second process on same database serves stale links. CLI = own process, no cache: same limit.

## 4. Every claim is checked

- Strongest check that fits: type (runs every build), test (every push), proof or model where app has one, measurement (dated, with its conditions). Sentence in docs = weakest: nothing runs it.
- Type: wrong state cannot be written. Exclusive states = enum or `readonly` discriminated union, matched exhaustively. Outside value = parsed once at boundary, into type that only parser builds. Checker complains (borrow checker, `react-hooks`, `typescript-eslint`) = shape is wrong: change shape, never `.clone()`, `Arc`, `Box<dyn _>` or `eslint-disable` to quiet it.
- Failure = value (`Result`, `?`), never swallowed. Setting that does not parse stops start: default would claim that setting is in force.
- Changed behavior = test in same change, at lowest layer that has it. New assertion: put defect in, see it fail, then keep.
- Test waits for event, never for time. To show that something does not happen, first wait for moment it would. Flake = defect, in test or app: find cause, never retry or sleep longer.
- Docs and comments say what is true now: no "was", "previously", "no longer", no decision dates. They claim nothing beyond what ran or was proved. What script can compare with code, script compares.
- Done = every command under Commands passes.

Here:
- Rust errors: `thiserror` types, `anyhow` at boundaries.
- `docs/api.md` names every route: `scripts/check-docs-drift.sh` compares. `docs/operations.md` names every setting and its default: unit test of `src/config.rs` sets each to its default, and to nothing, and expects no difference.
- Whoever made a change is no witness of it. `e2e/`: browsers use released binary, and judge (`e2e/judge.mjs`) hears every request, holds each answer against docs, asks server itself after each change, visits links, and does all that again after restart. Rule in docs changes = rule in judge changes, from docs, never from code.
- Flows run in Chromium and Firefox as on a computer, and in WebKit as on an iPhone (`ENGINE=`). They differ in what nobody writes down: what is still stored when page goes, what is asked again by itself, what can be typed. Rule of page holds in all three. Test that has to tell them apart says why.
- Defect that a person can meet = flow in `e2e/`. Random use (`e2e/random.test.mjs`) finds what no flow thought of: it prints its seed, `SEED=` repeats its choices.
- `#[sqlx::test]` gives test a migrated database of its own (`DATABASE_URL` user must be allowed to create databases). CI runs PostgreSQL 16 and 18.
- `tests/README.md` describes harnesses.
- Dashboard state lives in types. Pure module holds types, reducer, selectors; imports no React (`auth/model.ts`; `components/urls/` `filters.ts`, `destinations.ts`; `components/analytics/` `days.ts`, `dimensions.ts`). Hook runs it against network and browser. Component renders. Derive during render; no stored copy of what render can compute. Unions closed with `assertNever`. Untrusted input parsed at boundary (`parseServerConfig`, `decodeShortCodeFromApi`).
- Dashboard tests: `x.test.ts` beside `x.ts`, node environment, pure modules only. New union variant, refused transition, parser rejection each get a case.
- `docs/benchmarks/` = dated evidence, append-only while code it measured exists. Only place where past stays.

## 5. Request does only needed work

- Bound first: name least work answer needs (its system calls, its one query, O of what changed), keep path there. Judge against that floor, not last release: creep hides in small steps.
- "No slower" = by construction (new path does subset of old system calls, database round trips, allocations, locks, shared writes) or by measurement: both builds, one machine, ABBA order, server CPU per request. Requests per second depend on client and neighbors. Commit body says which.
- What depends on stored value alone = computed once, at write or load.
- Allocator = Microsoft's `mimalloc` crate on every target: musl's malloc takes one lock for all threads. Default features: `secure` slows it to catch heap bugs that safe Rust already prevents. New version = benchmark before merge.

Here:
- Redirect port = own HTTP/1 server (`src/redirect/`), not Axum. Shared-nothing: accept task deals connections round-robin to one thread per CPU; each core owns its connections, hot table, pending clicks, pending analytics events. Model and accepted HTTP subset in `docs/performance.md`; change path, cache, click or analytics flow = update that file.
- Hit on core's hot table, per request: no lock, no shared write, no allocation, no task spawn, no await. Only shared read = cache epoch. Keep it so; `benches/redirect_hot_path.rs` shows cost of each step.
- One read buffer, one write buffer per connection. All complete requests in a read answered with one write.
- Analytics event built on core from borrowed request headers; place looked up by `Tally`'s task, never on core.
- Query = one round trip: pool tests connection only after a second of idleness (`db::connect`). `tests/round_trips.rs` counts them for each request: more = decide, then change number there. Page load writes nothing: commit waits for disk (`db::users::seen`).
- Evidence for speed claim: bench case plus ABBA runs of server CPU per redirect, analytics on and off, dated file in `docs/benchmarks/`. Method in `docs/measurement.md`.
- Crate feature that changes runtime internals (tokio `parking_lot`, allocator) counts as used: keep it unless measurement says drop.
- mimalloc set in `main.rs`. Tests and benches link library, so they keep system allocator.

## 6. Nothing without need

- First check that problem exists, then simplest design. Prefer deleting to adding. One implementation per concern. Abstraction only for second real use. Files small, single-purpose.
- One fact, one place. So no `.env.example`. Copies that cannot be avoided are named under "Here" and change together.
- One maintainer, four apps: same problem = same solution, same name, same words; difference needs reason. Same outright: UI kit (npm package `noiseless`: change it in BTreeMap/ui, then raise it here), `frontend/icon/icons.sh`, names in `docs/`, shape of `docker-compose.yml` and `.env`, input sizes.
- Linux only: no code, CI job or binary for another system.
- Image = `scratch` and one static musl binary; runs as plain user, read-only, without capabilities. New runtime file only if binary cannot run without it. arm64 binary is non-PIE (Rust aarch64 musl has no static-pie): accepted.
- Dependencies latest stable, none unused, no unused feature, test-only crate under `[dev-dependencies]`. Official actions pinned to `v{major}`.
- Config = environment variables only. New or changed one: code that reads it and table in `docs/operations.md` together. Into README only if every deployment needs it.
- Comment = reason code cannot show: outside behavior, order, hazard, stored format, unit, measured cost. Try better name first. Caveman, one line, about ten words. Never restates name, type or next line. No banners. Doc comment same, unless tool prints it (clap help).

Here:
- Image holds `/lynx` and CA bundle, uid 1000. Writes no file.
- Settings in `config.rs`, read through `Settings` (`settings.rs`), one method per kind; empty = unset. Listen address = one `*_ADDR` variable per server; default every interface. `[::]` socket shows IPv4 client as `::ffff:a.b.c.d`: take `to_canonical()` before use.
- File that Lynx, Serval and Eider share says so in its first line: change it in all three.
- Copies that change together: Rust version in `rust-toolchain.toml`, `Dockerfile`; Node version in `Dockerfile` and in `verify-npm-project` of BTreeMap/actions. TypeScript follows what `typescript-eslint` accepts.
- One way each: current time = `clock::unix_now()`; HTTP from dashboard = `apiClient` (`src/api.ts`: base URL, bearer token, code encoding, typing), never `fetch` in component; token = `auth/tokenStore.ts`; wire types = `src/types.ts`.
- Dashboard: platform APIs must be Baseline widely available. Never patch built-in prototypes. No chart library.
- `api/handlers.rs`, `main.rs` oversized: split when a change needs room, not as drive-by.
- Copies that change together: `icon/mark.svg` (only icon source), same shapes in `src/emblem.tsx`, icons and manifest in `public/` from `icon/icons.sh` (rsvg-convert, ImageMagick, run by hand); `src/icons.test.ts`, `tests/public-assets.test.ts` check.

## 7. Interface is calm, exact, consistent

Who reads what:
- README = for users and operators, plain short prose: one sentence that defines app, pictures, first start, features, then what cannot be undone and limits. No implementation detail.
- `docs/` = for experienced operator or engineer, register of systems paper: exact terms, each mechanism with its cost and consequence, each number with its conditions. Sections, in this order where app has subject: Deployment model, Authentication, Authorization, Storage, Backup and recovery, Upgrades, Limits, Configuration.
- Names in `docs/`: lower case, hyphens, noun for subject, then variant. `operations.md`, `api.md`, `performance.md` (design for speed), `measurement.md` (method), `benchmarks/<date>-<subject>.md` (one record), `screens-light.webp`, `screens-dark.webp`. Title = app, then subject. New purpose = one new noun of same kind, in all four.
- README pictures = two phone screens (390x660 at 2x) side by side, rounded, transparent around, WebP quality 80. Example data only; names from outside services in their real shape. Shown screen changes = both pictures change, same PR.
- Setup = `docker-compose.yml` and `.env`. Compose file needs no edit for a setting: sets `DATABASE_URL`, stops with reason when required variable is missing, passes all of `.env`. README shows one finished `.env`; comment stands on line above value, never beside: `docker run --env-file` takes that for value.

Words:
- Text on screen, in CLI, log and error = least that works. Three jobs only: name a thing, say what a choice costs before it is made, say how to recover from failure. None of them, or screen already says it = delete.
- Standard term, one name per thing. No hype, no homely word ("bound to its hostname", not "belongs to it forever"). Heading, label = noun. Button = verb. Labels of one set = one shape. Placeholder = name of value. Server "responds" and "returns"; who runs it = "server administrator". No dash, no "(s)", no "optional".
- Full sentence only for note, question, log line, server's error. Error on screen = cause alone, one line on phone (design guide of `noiseless`, "Failing"), so server's message is written for user.

Behavior:
- Screen work: read `frontend/node_modules/noiseless/docs/design.md` first: look, waiting, failing. New class in app's own CSS only when `noiseless` has none. No Tailwind, no web font, no second icon set.
- What page waits for = `Source`, shown by `useAnswer`. No loading flag, no fetch in component.
- Nothing typed is lost; nothing on screen moves for passing state. Ask before what cannot be taken back, never before what undoes another action. Light and dark follow device.

Here:
- Sources in `src/sources.ts`. Link page stands from first frame: head and number from pressed row (router `state`), chart from days alone, its line lies flat until clicks are here. First page's sources (`sourcesOf`) are read before first render, beside sign-in check: new page = add it there.
- Change goes through `changing` (`sources.ts`): when no answer says what became of it, page reads again. Sign-in ended = words alone ("Reload to sign in"), page stays: what is typed is still there.
- Form asks for itself and starts from fresh answer (`useStart`): page may have stood there for an hour.
- Changed link: `showChange` puts what server said, and no more, on its page and in every remembered list.
- New page starts at top (`usePlace`), same page with other filters stays. Back arrow = browser's Back when list was before: it keeps place there.
- Search and filters live in address (`filters.ts`), so Back, reload and bookmark keep them. Admin starts with everyone's links and narrows by `Whose` beside heading, same as in Serval. Link page gets that address in router state for its back arrow.
- User shows as email for self, first 8 characters of id for others. Full id always copyable (`UserId`, menus): admin acts on other people's links by it.
- History mark = `Patches` from whole destination URL: same destination, same mark. Editor shows on it, and by `UserId` after date, only when someone else. History entry says who replaced destination; `destinationsOf` turns it into who chose it. Restore shows only where destination differs from live one.
- Chart asks for hours and counts them by user's own days: server's `day` group is UTC.
- What can be done with link = `useLinkActions`, one menu for row and page. Only deactivate asks: link is dead meanwhile.
- Server's message shown as is, unless it says only that something failed (`wordsOf`).

## Commands

```bash
cd frontend && npm ci && npm run verify          # build, lint, test
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
DATABASE_URL=postgresql://lynx:lynx@localhost:5432/lynx cargo test
scripts/check-docs-drift.sh
cargo build --release && cd e2e && npm ci && cd .. && DATABASE_URL=postgresql://lynx:lynx@localhost:5432/lynx node --test 'e2e/*.test.mjs'
docker build -t lynx:dev . && .github/smoke-test.sh lynx:dev
```

`build.rs` runs `npm ci` (when `node_modules` missing) and `npm run build`, then cargo embeds `frontend/dist`. `LYNX_SKIP_FRONTEND_BUILD=1` skips it; missing `dist` gets placeholder page. `npm run dev` (port 5173) proxies `/api` to `localhost:8080`; `VITE_API_URL`, `VITE_REDIRECT_URL` in `frontend/.env` name other servers.

## Layout

| Path | Concern |
|---|---|
| `src/main.rs` | CLI (`admin`, `user`, `patch`, `analytics`), server startup, shutdown |
| `src/config.rs`, `src/settings.rs` | Every setting; how settings are read |
| `src/auth/` | Token validation: OIDC, Cloudflare Access, none |
| `src/api/` | Management routes, handlers, analytics API, embedded dashboard |
| `src/redirect/` | Redirect server: per-core connection loop, hot table, HTTP subset |
| `migrations/` | Database schema |
| `src/db/` | Pool, migrations at start, every query |
| `src/cache/` | Link cache in front of `db::links` |
| `src/tally.rs` | Clicks and visits on their way to database |
| `src/analytics/` | Client IP extraction, GeoIP, groups of visits |
| `src/cursor.rs` | Signed pagination cursors |
| `build.rs` | Frontend build |
| `frontend/icon/` | Icon source `mark.svg`; `icons.sh` makes `public/` from it |
| `frontend/src/` | Dashboard |
| `e2e/` | End-to-end tests: `world.mjs` (server, proxy, provider, browsers), `judge.mjs`, `app.mjs` (what a person does on page), flows |
| `tests/` | Integration tests; `external/` load benchmark; `performance_harness` flamegraphs (pprof) |
| `benches/` | Divan microbenchmarks |
| `.github/skills/` | Submodule of [BTreeMap/SKILLs](https://github.com/BTreeMap/SKILLs); read-only here, `sync-skills.yml` bumps it |

## CI and releases

- Checks = `.github/workflows/checks.yml`, read rights only. Publishing waits for whole file: new check = job there, nowhere else.
- `ci.yml`, `update-container-image-tags.yml` = same in every project. Jobs that write come only from [BTreeMap/actions](https://github.com/BTreeMap/actions); its AGENTS.md has rules for rights and caches.
- Merge to `main` = version `x.y.z-date-commit`, published as pre-release once checks pass. x.y.z = `version` in `Cargo.toml`: change it, then `cargo check` for `Cargo.lock`. Never create release or Git tag by hand.
- Release = pre-release box cleared on Releases page. Image tags follow.
- Faster check still fails for every reason it failed before. Skipped, cached or narrowed so that it cannot = not a check.

## Commits

Conventional Commits. Imperative, capitalized subject, 70 characters max. Body wrapped at 72, says why. Small commits, each one builds. End every commit with:

```text
Co-authored-by: Joe Fang <25814618+MinecraftFuns@users.noreply.github.com>
Co-Authored-By: Claude <noreply@anthropic.com>
```

No tool, session or tracking links in commit messages.

Details: `.github/skills/git-commit/SKILL.md`.
