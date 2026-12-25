# CI and releases

| Workflow | Runs on | What it does |
|---|---|---|
| `quality-gate.yml` | Pull requests to `main`, push to `main`, or by hand | Format and lint; tests on PostgreSQL 16 and 18; build the amd64 image; external harness against it |
| `docker-publish.yml` | After `quality-gate.yml` passes for a push to `main` | Build the amd64 and arm64 images and publish them to GHCR, one run after another |
| `integration-tests.yml` | After `docker-publish.yml`, or by hand | External harness against the published image |
| `performance-benchmark.yml` | After `docker-publish.yml`, or by hand | Load benchmarks and flamegraphs; see [docs/measurement.md](../../docs/measurement.md) |
| `build-binaries.yml` | Push to `main` | Build Linux binaries (amd64, arm64), kept as artifacts for 30 days |
| `release.yml` | A published GitHub release | Attach the same binaries to the release; publish release images |
| `sync-skills.yml` | Daily at 04:23 and 16:23 UTC, or by hand | Commit the newest BTreeMap/SKILLs revision to the `.github/skills` submodule on `main` |

## Image tags

Every image is `ghcr.io/btreemap/lynx`, a manifest list over amd64 and arm64.

- A build of `main` is tagged `latest`, its date (`YYYY-MM-DD`), its date and time (`YYYY-MM-DD.HH-MM-SS`), its commit SHA, and the SHA joined with each of the two dates.
- A release is tagged with its Git tag and with `stable`.

## Image contents

The image is built `FROM scratch` and holds two things:

- `/lynx`, a binary statically linked against musl;
- the CA roots, for fetching the sign-in provider's signing keys.

It has no shell, package manager or shared library. Lynx runs as uid 1000, writes no files, and listens on 8080 (management) and 3000 (redirects).

The release binaries for Linux are built on the runners' glibc and link it dynamically. Only the image holds the static musl build.

## Caches

Rust jobs use `Swatinem/rust-cache@v2` with separate keys: `debug` for tests, `profiling` for load benchmarks, `profiling-flamegraph` for the frame-pointer build, and `release-<target>` for each release target. No cache holds `${CARGO_HOME}/bin`, because CI installs no Cargo tools.

Jobs that compile Rust on the runner build the dashboard with the `frontend` action, which runs `npm ci` and `npm run verify` (build, lint, test). The Dockerfile runs the same command in its own stage, so nothing is published, imaged or benchmarked without a checked dashboard. The action caches npm's download store, keyed on the lockfile, OS, architecture and Node 26; `node_modules` and build output are never cached.

Docker builds keep a BuildKit cache per architecture.

## Who may write

Every workflow starts with `permissions: {}`. Build and test jobs get `contents: read` only; the skills sync gets `contents: write` to commit its update. Jobs that publish packages or upload release assets do not check out or run repository code, so a build dependency cannot publish anything.

Pull requests and manual runs restore caches but never save them. Only pushes to `main`, downstream runs whose head is `main` in this repository, and published releases save Rust, npm or Docker caches.
