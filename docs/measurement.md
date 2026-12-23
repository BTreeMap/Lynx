# Lynx performance measurement

This document describes how to measure a change to Lynx, and what a result does and does not show. [performance.md](performance.md) describes the design being measured.

## What to measure

The quantity of interest is what the server spends per redirect. Report three numbers, in this order:

1. User-space cost per redirect, from the Divan cases below. This is the part code in `src/redirect/` can change.
2. Server CPU per request under load: `utime + stime` from `/proc/<pid>/stat` before and after a run, divided by the requests served. This adds the kernel's share, which dominates when each request needs its own `read` and `write`.
3. Requests per second, last, because it depends on the load generator and the machine.

Rules for comparing two builds:

- Same machine, runs in ABBA order (A, B, B, A, repeated), at least eight of each. Whichever build runs first in a pair can look 5 to 10% faster, so plain alternation (A, B, A, B) shows a difference that is not there. On shared CI runners, two runs of one build can differ by 2x.
- The load generator must cost less than the server, or it becomes the bottleneck and the result describes the generator. A general-purpose HTTP client usually costs more than a cached redirect.
- Run keep-alive with one request in flight, and pipelined with 16 in flight. The first shows the kernel floor, the second the server's own cost.
- Run with `ANALYTICS_ENABLED=true` and without.

## Microbenchmarks

```bash
cargo bench --bench redirect_hot_path
```

`benches/redirect_hot_path.rs` times each user-space step of a cached redirect on one thread:

| Case | Question |
|---|---|
| `parse_lean_request`, `parse_proxied_request` | What does reading a request cost, bare and with the headers a CDN adds? |
| `find_hot_link` | What does the per-core table lookup cost? |
| `count_click` | What does counting a click cost? |
| `write_response` | What does building the response cost? |
| `whole_redirect_lean`, `whole_redirect_proxied` | What does one cached redirect cost in user space? |

Divan says nothing about the kernel, the database or contention between cores.

## Load benchmarks

`tests/benchmark_harness.rs` drives a running Lynx over HTTP for a fixed time per stage and writes a JSON report and a Markdown summary. Each worker is a Tokio task with a shared `reqwest` connection pool. Latency is sampled every 256 requests, so the percentiles are estimates.

The `standard` suite runs cached redirects to one link at 1,000, 5,000 and 10,000 workers, redirects spread over 100 links, the main API calls, and a mix of 80% redirects, 15% reads and 5% creates. The `analytics` suite runs hot, spread, hotspot (80/20), power-law (70/30) and sustained redirect traffic, and queries the analytics API.

Start Lynx with `AUTH_MODE=none`, then:

```bash
BENCHMARK_SUITE=standard \
BENCHMARK_LABEL=local \
BENCHMARK_OUTPUT_DIR=benchmark-results \
BENCHMARK_DURATION_SECS=30 \
BENCHMARK_MAX_CONCURRENCY=10000 \
cargo test --profile profiling --locked --test benchmark_harness \
  native_external_benchmark -- --ignored --nocapture
```

| Variable | Default | Meaning |
|---|---|---|
| `BENCHMARK_SUITE` | `standard` | `standard` or `analytics` |
| `BENCHMARK_LABEL` | `default` | Name used in the output files |
| `BENCHMARK_OUTPUT_DIR` | `benchmark-results` | Where reports go |
| `BENCHMARK_DURATION_SECS` | `30` | Length of each stage |
| `BENCHMARK_MAX_CONCURRENCY` | `10000` | Most workers in any stage |
| `BENCHMARK_COMPARE_BASELINE` | none | A JSON report to compare against, stage by stage |
| `LYNX_E2E_API_URL` | `http://127.0.0.1:8080` | Management origin |
| `LYNX_E2E_REDIRECT_URL` | `http://127.0.0.1:3000` | Redirect origin |

A run writes `native-benchmark-<label>.json`, `native-benchmark-<label>.md` and `INDEX.md`. Each stage reports requests, successes, client, server, transport and unexpected-status errors, requests per second, and p50, p95 and p99 latency. A redirect counts as a success only if it is a 3xx; a create only if it is a 201.

The client spends more CPU per request than a cached redirect does, and it shares the runner with the server, so this harness finds errors and large regressions, not small changes to the redirect path. A drop in requests per second means something only if the error counts did not change and the comparison follows the rules above.

## Flamegraphs

`tests/performance_harness.rs` starts both servers in-process against PostgreSQL, loads them with `reqwest` and samples the whole process with `pprof`.

```bash
export DATABASE_URL=postgresql://lynx:lynx_password@localhost:5432/lynx
RUSTFLAGS="-C force-frame-pointers=yes" \
cargo test --profile profiling --test performance_harness \
  representative_hot_path_flamegraphs -- --ignored --nocapture
```

| Variable | Default | Meaning |
|---|---|---|
| `PERF_FLAMEGRAPH_OUTPUT_DIR` | `target/flamegraphs` | Where files go |
| `PERF_FLAMEGRAPH_SCENARIOS` | `all` | `redirect-cached` or `api-mixed`; a comma-separated list runs several |
| `PERF_FLAMEGRAPH_FREQUENCY_HZ` | `99` | Samples per second |
| `PERF_FLAMEGRAPH_DURATION` | `15s` | Length of each scenario (`s` or `m`) |
| `PERF_FLAMEGRAPH_REDIRECT_CONCURRENCY` | `256` | Workers for `redirect-cached` |
| `PERF_FLAMEGRAPH_API_CONCURRENCY` | `64` | Workers for `api-mixed` |

`redirect-cached` requests one warmed link. `api-mixed` alternates creating a link and reading one. A run writes one SVG per scenario, a `metrics.json` and a `README.md`.

The client shares the process, so most samples in `redirect-cached` are `reqwest`. The redirect server runs on threads named `redirect-0`, `redirect-1` and so on; zoom into those. Samples show CPU time, not waiting, so pair a flamegraph with a load benchmark before blaming the database or the network.

## CI

The Performance Benchmarks workflow runs after each image is published to GHCR, or by hand. It has three jobs, each against PostgreSQL 18: the `standard` suite; the `analytics` suite with analytics off and then on, the second compared with the first; and both flamegraph scenarios. The reports and SVGs are uploaded as artifacts named after the commit, and the flamegraph summary appears on the run page.

## Evidence

A claim that a change makes Lynx faster needs the Divan cases and interleaved runs of server CPU per request, analytics on and off. Record them in a dated file in [benchmarks/](benchmarks/) with the commit, toolchain, machine and full tables. Results from different machines do not compare. Delete a file when the code it measured is gone.
