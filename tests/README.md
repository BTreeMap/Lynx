# Tests

All tests are Rust. Shell appears only to start a container or check the docs; it never makes a request or decides whether a test passed.

| Target | What it covers | How it runs |
|---|---|---|
| Unit tests in `src/` | Parsing, cursors, auth, cache tables, both storage backends | `cargo test` |
| `storage_integration_test` | Storage behavior and delete protection on SQLite and PostgreSQL | `cargo test` |
| `redirect_integration` | The redirect server over real sockets: status codes, HTTP framing, pipelining, refusals, click counts, invalidation | `cargo test` |
| `*_api_integration`, `analytics_*` | Management API, analytics recording and queries | `cargo test` |
| `external_harness` | A running Lynx over HTTP, including restart | Ignored; needs a running service |
| `benchmark_harness` | Load benchmarks | Ignored; see [docs/MEASURING.md](../docs/MEASURING.md) |
| `performance_harness` | CPU flamegraphs, Unix only | Ignored; see [docs/MEASURING.md](../docs/MEASURING.md) |

`DATABASE_BACKEND=postgres` with a `DATABASE_URL` runs the storage tests against PostgreSQL. Use an empty database: the tests create fixed short codes, and Lynx refuses to delete rows from `urls`, so a second run on the same database fails with conflicts.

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

- The PR quality gate runs the unit and integration tests on SQLite and on PostgreSQL 18, builds the image, and runs the external harness against it on both databases, with analytics on, a read-only file system and no capabilities.
- After each image is published to GHCR, the integration workflow runs the external harness against that image on both databases.
- The performance workflow runs the load benchmarks and flamegraphs; see [docs/MEASURING.md](../docs/MEASURING.md).
