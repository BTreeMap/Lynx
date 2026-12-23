# Tests

All tests are Rust. Shell appears only to start a container or check the docs; it never makes a request or decides whether a test passed.

| Target | What it covers | How it runs |
|---|---|---|
| Unit tests in `src/` | Parsing, cursors, auth, queries, the link cache and click counter | `cargo test` |
| `redirect_integration` | The redirect server over real sockets: status codes, HTTP framing, pipelining, refusals, click counts, invalidation | `cargo test` |
| `*_api_integration`, `analytics_*` | Management API, analytics recording and queries | `cargo test` |
| `process` | The program itself: refusal of wrong settings, and shutdown with an API request that never ends | `cargo test` |
| `upgrade` | A database from before migrations: same schema as a new one afterwards, and nothing lost | `cargo test` |
| `external_harness` | A running Lynx over HTTP, including restart | Ignored; needs a running service |
| `benchmark_harness` | Load benchmarks | Ignored; see [docs/measurement.md](../docs/measurement.md) |
| `performance_harness` | CPU flamegraphs | Ignored; see [docs/measurement.md](../docs/measurement.md) |

The tests need PostgreSQL 16 or later. `DATABASE_URL` names any database whose user may create others: each test that stores something gets a migrated database of its own, which is dropped when the test passes and kept when it fails.

```bash
docker run -d --name lynx-test-db -p 127.0.0.1:5432:5432 \
  -e POSTGRES_USER=lynx -e POSTGRES_PASSWORD=lynx postgres:18-alpine3.23
DATABASE_URL=postgresql://lynx:lynx@localhost:5432/lynx cargo test
```

## External harness

The external harness talks to Lynx only over HTTP, the way a user would. For links it creates itself, it checks exact values:

- health, sign-in mode, creating, reading, listing, searching, updating and restoring links, and cursor pagination;
- redirect status and the exact `Location` header;
- exact click totals after concurrent redirects;
- concurrent creates with distinct codes all succeeding;
- mixed reads, writes and redirects, state changes under traffic, and concurrent lists;
- given a container name, that SIGTERM and SIGINT each exit cleanly, log `Shutdown complete`, and keep exact click totals across the restart.

Start Lynx with `AUTH_MODE=none` (for tests only), then:

```bash
LYNX_E2E_CONTAINER=lynx \
LYNX_E2E_CONCURRENCY=100 \
cargo test --test external_harness -- --ignored --test-threads=1 --nocapture
```

| Variable | Default | Meaning |
|---|---|---|
| `LYNX_E2E_API_URL` | `http://127.0.0.1:8080` | Management origin |
| `LYNX_E2E_REDIRECT_URL` | `http://127.0.0.1:3000` | Redirect origin |
| `LYNX_E2E_CONTAINER` | none | Docker container to signal; the restart test fails without it |
| `LYNX_E2E_CONCURRENCY` | `100` | Concurrent workers; must be at least 1 |
| `LYNX_E2E_REQUEST_TIMEOUT_SECS` | `15` | Timeout per request |
| `LYNX_E2E_READINESS_TIMEOUT_SECS` | `45` | How long to wait for the health check |
| `LYNX_E2E_EXPECT_ANALYTICS` | `false` | Also require exact stored analytics for one link |

## CI

- The PR quality gate runs the unit and integration tests on PostgreSQL 16 and 18, builds the image, and runs the external harness against it, with analytics on, a read-only file system and no capabilities.
- After each image is published to GHCR, the integration workflow runs the external harness against that image.
- The performance workflow runs the load benchmarks and flamegraphs; see [docs/measurement.md](../docs/measurement.md).
