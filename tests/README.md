# Tests

Every test starts from what somebody relies on, and asks for evidence that comes from somewhere else than the code under test.

| Target | What it covers | How it runs |
|---|---|---|
| `e2e/` | People with browsers, visitors, the identity provider and the command line, against the program as it is released | `node --test` |
| Unit tests in `src/` | Parsing, cursors, auth, queries, the link cache and the counters | `cargo test` |
| `redirect_integration` | The redirect server over real sockets: status codes, HTTP framing, pipelining, refusals, click counts, invalidation | `cargo test` |
| `links_api_integration`, `access`, `analytics` | Management API: values and limits, who may do what, visits from redirect to answer | `cargo test` |
| `round_trips` | How often each request asks the database, counted on the wire | `cargo test` |
| `lost_commit` | A connection to the database that breaks during a commit: counts are saved once | `cargo test` |
| `process` | The program itself: refusal of wrong settings, and shutdown with an API request that never ends | `cargo test` |
| `upgrade` | A database from before migrations: same schema as a new one afterwards, and nothing lost | `cargo test` |
| `benchmark_harness` | Load benchmarks | Ignored; see [docs/measurement.md](../docs/measurement.md) |
| `performance_harness` | CPU flamegraphs | Ignored; see [docs/measurement.md](../docs/measurement.md) |

The tests need PostgreSQL 16 or later. `DATABASE_URL` names any database whose user may create others: each test that stores something gets a database of its own, which is dropped afterwards. `cargo test` keeps it when the test fails. The server below keeps its data in memory, so no test waits for the disk.

```bash
docker run -d --name lynx-test-db -p 127.0.0.1:5432:5432 --tmpfs /memory -e PGDATA=/memory \
  -e POSTGRES_USER=lynx -e POSTGRES_PASSWORD=lynx postgres:18-alpine
export DATABASE_URL=postgresql://lynx:lynx@localhost:5432/lynx
cargo test
```

## End-to-end tests

They start the server and, around it, everything that it has in a deployment: a proxy that signs people in as Cloudflare Access does or an OpenID Connect provider, browsers of several people, and visitors from many addresses. All of it runs on one machine with Node.js and `psql`, and needs no internet. People use Chromium or Firefox on a computer, or WebKit, the engine of Safari, on an iPhone's screen.

A judge decides what is right. It hears every request that a browser sends and every answer, keeps its own record of all links from the rules in `docs/`, and never looks into the server's code. Whoever made a change is no witness of it, so after each change the judge asks the server for all links as another admin, and follows the changed link on the public port. When a flow ends, the server is stopped and started again, and everything has to be as before, with every click counted once.

| File | What it plays |
|---|---|
| `links` | Create, copy, follow, edit, restore, switch off, search, export; codes and destinations of all kinds; mistakes |
| `people` | Sign-in with a provider and at a proxy, its end during work, members, admins, promotion |
| `provider` | A provider that is away when Lynx starts, and that changes its key |
| `clicks` | Clicks by place, the chart in time zones of its readers, a database of an earlier release |
| `outages` | Answers that get lost, a database that goes away, a server that is killed |
| `races` | Visitors while links change, many people who want one code, one person at two devices |
| `doors` | Forged and outdated tokens, what anyone may ask, bytes that are no request |
| `page` | Files of the dashboard: compression, and how long browsers and proxies may keep them |
| `cli` | Every command |
| `random` | People who press and type at random, all at once, while answers get lost, the database goes away and the server is killed |

```bash
cargo build --release
(cd e2e && npm ci && npx playwright-core install chromium firefox webkit)
node --test 'e2e/*.test.mjs'
```

`LYNX` names another binary, `ENGINE` another browser (`firefox` or `webkit`), and `CHROME` another Chromium. A test that fails prints every request and what each open tab shows, and leaves pictures of them in `e2e/failed/`. Random use takes 40 seconds and prints its seed: `SEED=<number> SECONDS=600 node --test e2e/random.test.mjs` makes the same choices again, for longer. `LAG=300` makes every request and every answer up to 0.3 s late, which shows a test that depends on timing.

## CI

- Every pull request runs the unit and integration tests on PostgreSQL 16 and 18. It also builds the image, starts it as the README does, and runs the end-to-end tests in all three browsers with the binary from it.
- On `main`, the same checks run on the image that is then published.
- The Performance workflow then runs the load benchmarks and flamegraphs on that image; see [docs/measurement.md](../docs/measurement.md).
