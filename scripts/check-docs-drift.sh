#!/usr/bin/env bash
# Drift-prevention: checks that docs/api.md documents every API route and
# docs/running.md every environment variable defined in the source code.
#
# Usage:
#   bash scripts/check-docs-drift.sh
#
# Exit code 0 = all checks pass, 1 = drift detected.

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
API_DOC="$REPO_ROOT/docs/api.md"
RUNNING_DOC="$REPO_ROOT/docs/running.md"
DOCS=("$REPO_ROOT/README.md" "$API_DOC" "$RUNNING_DOC")
DRIFT=0

# ── 1. API route coverage ───────────────────────────────────────────
# Extract route paths from Rust source and verify each appears in docs/api.md.
echo "=== Checking API route coverage in docs/api.md ==="

# Extract route strings from api/routes.rs and redirect/routes.rs
ROUTE_FILES=(
  "$REPO_ROOT/src/api/routes.rs"
  "$REPO_ROOT/src/redirect/routes.rs"
)

for rf in "${ROUTE_FILES[@]}"; do
  if [[ ! -f "$rf" ]]; then
    echo "WARN: Route file not found: $rf"
    continue
  fi
  # Match .route("/path", ...) and extract the path
  while IFS= read -r route_path; do
    if ! grep -qF "$route_path" "$API_DOC"; then
      # Try with {param} converted to a grep-compatible regex
      alt_path=$(echo "$route_path" | sed 's|{[^}]*}|[^/]*|g')
      if ! grep -qP "$alt_path" "$API_DOC" 2>/dev/null; then
        echo "DRIFT: Route '$route_path' (from $(basename "$rf")) not found in docs/api.md"
        DRIFT=1
      fi
    fi
  done < <(grep -oP '\.route\(\s*"\K[^"]+(?=")' "$rf")
done

# ── 2. Environment variable coverage ────────────────────────────────
# Check that key env vars read in config/mod.rs and main.rs appear in
# docs/running.md.
echo "=== Checking env var coverage in docs/running.md ==="

# Collect env var names from config source and main.rs
ENV_SOURCES=(
  "$REPO_ROOT/src/config/mod.rs"
  "$REPO_ROOT/src/main.rs"
)

KNOWN_VARS=()
for src in "${ENV_SOURCES[@]}"; do
  if [[ ! -f "$src" ]]; then continue; fi
  while IFS= read -r var; do
    KNOWN_VARS+=("$var")
  done < <(grep -oP '(std::env::var|listen::from_env)\(\s*"\K[^"]+(?=")' "$src")
done

# De-duplicate
UNIQUE_VARS=($(printf '%s\n' "${KNOWN_VARS[@]}" | sort -u))

for var in "${UNIQUE_VARS[@]}"; do
  if ! grep -qF "$var" "$RUNNING_DOC"; then
    echo "DRIFT: Env var '$var' (from source) not found in docs/running.md"
    DRIFT=1
  fi
done

# ── 3. Redirect status code default ────────────────────────────────
echo "=== Checking redirect status code documentation ==="
# The default redirect code is 308 (RedirectMode::default() = Permanent).
# No document may claim 301 as the default.
if grep -qP '→\s*301\s+Redirect' "${DOCS[@]}"; then
  echo "DRIFT: a document claims default redirect is 301 but code defaults to 308"
  DRIFT=1
fi

# ── 4. Pagination parameter ────────────────────────────────────────
echo "=== Checking pagination documentation ==="
# The list endpoint uses cursor-based pagination, not offset-based.
if grep -qP 'offset=\d+' "${DOCS[@]}"; then
  echo "DRIFT: a document references offset-based pagination but API uses cursor-based"
  DRIFT=1
fi

# ── Summary ─────────────────────────────────────────────────────────
if [[ $DRIFT -eq 0 ]]; then
  echo ""
  echo "✅ All documentation drift checks passed."
  exit 0
else
  echo ""
  echo "❌ Documentation drift detected. Please update docs to match source."
  exit 1
fi
