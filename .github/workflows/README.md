# GitHub Actions Workflows

This repository includes GitHub Actions workflows for automated building and publishing of binaries and Docker containers.

## Workflows

### 1. Docker Image Publishing (`docker-publish.yml`)

**Triggers:**
- Push to `main` branch
- Scheduled builds (twice daily at 4:00 AM and 4:00 PM UTC)

**What it does:**
- Builds Docker images for `linux/amd64` and `linux/arm64` platforms
- Publishes images to GitHub Container Registry (GHCR)
- Creates multi-platform manifests with multiple tags:
  - `latest` - Latest main branch build
  - `YYYY-MM-DD` - Build date
  - `YYYY-MM-DD.HH-MM-SS` - Build date and time
  - `<commit-sha>` - Git commit SHA
  - Combined tags with SHA and date

**Usage:**
```bash
# Pull the latest main branch image
docker pull ghcr.io/btreemap/lynx:latest

# Pull a specific commit
docker pull ghcr.io/btreemap/lynx:<commit-sha>

# Run the container
docker run -p 8080:8080 -p 3000:3000 ghcr.io/btreemap/lynx:latest
```

### 2. Binary Artifacts (`build-binaries.yml`)

**Triggers:**
- Push to `main` branch

**What it does:**
- Builds release binaries for multiple platforms:
  - Linux (amd64, arm64)
  - macOS (amd64, arm64)
  - Windows (amd64)
- Uploads binaries as GitHub Actions artifacts
- Artifacts are retained for 30 days

**Supported Platforms:**
- `lynx-linux-amd64` - Linux x86_64
- `lynx-linux-arm64` - Linux ARM64
- `lynx-macos-amd64` - macOS x86_64 (Intel)
- `lynx-macos-arm64` - macOS ARM64 (Apple Silicon)
- `lynx-windows-amd64.exe` - Windows x86_64

### 3. Release Publishing (`release.yml`)

**Triggers:**
- When a GitHub release is published

**What it does:**
- Builds release binaries for all supported platforms
- Attaches binaries to the GitHub release as downloadable assets
- Builds and publishes Docker images tagged with the release version
- Creates multi-platform Docker manifests

**Usage:**
To create a release:
1. Create a new tag: `git tag v1.0.0`
2. Push the tag: `git push origin v1.0.0`
3. Create a GitHub release from the tag
4. The workflow will automatically build and attach binaries

**Download binaries from releases:**
```bash
# Example: Download v1.0.0 for Linux amd64
wget https://github.com/BTreeMap/Lynx/releases/download/v1.0.0/lynx-linux-amd64
chmod +x lynx-linux-amd64
./lynx-linux-amd64
```

**Pull release Docker images:**
```bash
# Pull a specific release
docker pull ghcr.io/btreemap/lynx:v1.0.0
```

## Docker Image Details

The image is built from `scratch` and holds three things:

- `/opt/lynx`, a statically linked binary (musl libc, mimalloc as allocator)
- the CA roots, for calls to the sign-in provider
- `/home/lynx`, an empty data directory owned by uid 1000, which the process runs as

It has no shell, package manager or shared library. The default database is
SQLite in `/home/lynx`; ports 8080 (API) and 3000 (redirect) are exposed.

### Environment Variables

The Docker images support the following environment variables (the root `README.md` lists all of them):

- `DATABASE_BACKEND` - Database type (`sqlite` or `postgres`)
- `DATABASE_URL` - Database connection string
- `API_HOST` - API server host (default: `0.0.0.0`)
- `API_PORT` - API server port (default: `8080`)
- `REDIRECT_HOST` - Redirect server host (default: `0.0.0.0`)
- `REDIRECT_PORT` - Redirect server port (default: `3000`)
- `AUTH_MODE` - Authentication mode (`none`, `oauth`, or `cloudflare`)

## Development

To build locally:

```bash
# Build binary
cargo build --release

# Build Docker image
docker build -t lynx:local .
```

## Cache and Capability Boundaries

Rust jobs use `Swatinem/rust-cache@v2` only after selecting their toolchain.
The cache namespaces are deliberately disjoint:

- `debug` for component and external-harness tests;
- `profiling` for native traffic benchmarks;
- `profiling-flamegraph` for the frame-pointer and `pprof` build;
- `release-<target>` for each release target triple.

None of these caches retain `${CARGO_HOME}/bin`: CI does not install Cargo CLI
tools, so caching executable files would add risk without improving reuse.

PR and manual-dispatch Rust jobs restore caches but never save them. Only
trusted `push` runs on the default branch, trusted downstream `workflow_run`
runs whose head is that branch in this repository, and published releases can
write caches. This prevents a PR from becoming a cache producer.

Jobs that compile Rust on the runner use the reusable `build-frontend` action,
which installs, builds, lints, and tests the frontend in one step. The
Dockerfile builds the frontend in its own stage with the same command,
`npm run verify` (build → lint → test). Every flow that needs `frontend/dist`
therefore verifies it on the way to producing it, so no commit can be
published, imaged, or benchmarked without having been checked.

It caches npm's global download store only. The key includes the lockfile hash,
OS, architecture, and Node 26; `node_modules` and frontend build outputs are
never cached. `npm ci` verifies lockfile integrity before using cached
tarballs. The cache is saved directly after installation rather than after
verification, since it holds resolved dependencies and a lint or test failure
says nothing about those. PR and manual-dispatch callers restore only. Explicit
trusted callers use the same default-branch, downstream-run, or
published-release conditions as the Rust cache writers before saving a cache.

Docker builds use separate BuildKit cache scopes per architecture. PR builds
may restore the trusted amd64 scope but never export to it. Main-branch and
published-release builds are the only Docker cache exporters. The Dockerfile
uses locked Cargo builds and BuildKit cache mounts for the Cargo registry and
release target data.

Every workflow begins with `permissions: {}`. Build/test jobs receive only
`contents: read`; package-publish and release-asset upload permissions live in
separate jobs that do not check out or execute repository source. This avoids
giving build-time dependency code authority to publish a release or container.
