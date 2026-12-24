#!/usr/bin/env bash
# `docs/api.md` must name every route, `docs/operations.md` every variable the code reads.

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
API_DOC="$REPO_ROOT/docs/api.md"
OPERATIONS_DOC="$REPO_ROOT/docs/operations.md"
DOCS=("$REPO_ROOT/README.md" "$API_DOC" "$OPERATIONS_DOC")
DRIFT=0

echo "=== Checking API route coverage in docs/api.md ==="

ROUTE_FILES=(
  "$REPO_ROOT/src/api/routes.rs"
)

for rf in "${ROUTE_FILES[@]}"; do
  if [[ ! -f "$rf" ]]; then
    echo "WARN: Route file not found: $rf"
    continue
  fi
  while IFS= read -r route_path; do
    if ! grep -qF "$route_path" "$API_DOC"; then
      # `{param}` matches any segment.
      alt_path=$(echo "$route_path" | sed 's|{[^}]*}|[^/]*|g')
      if ! grep -qP "$alt_path" "$API_DOC" 2>/dev/null; then
        echo "DRIFT: Route '$route_path' (from $(basename "$rf")) not found in docs/api.md"
        DRIFT=1
      fi
    fi
  done < <(grep -oP '\.route\(\s*"\K[^"]+(?=")' "$rf")
done

echo "=== Checking env var coverage in docs/operations.md ==="

ENV_SOURCES=(
  "$REPO_ROOT/src/config/mod.rs"
  "$REPO_ROOT/src/main.rs"
)

KNOWN_VARS=()
for src in "${ENV_SOURCES[@]}"; do
  if [[ ! -f "$src" ]]; then continue; fi
  while IFS= read -r var; do
    KNOWN_VARS+=("$var")
  done < <(grep -oP '(env::var|from_env|setting|choice|switch)(::<\w+>)?\(\s*"\K[^"]+(?=")' "$src")
done

UNIQUE_VARS=($(printf '%s\n' "${KNOWN_VARS[@]}" | sort -u))

for var in "${UNIQUE_VARS[@]}"; do
  if ! grep -qF "$var" "$OPERATIONS_DOC"; then
    echo "DRIFT: Env var '$var' (from source) not found in docs/operations.md"
    DRIFT=1
  fi
done

echo "=== Checking redirect status code documentation ==="
# Default is 308: no document may claim 301.
if grep -qP '→\s*301\s+Redirect' "${DOCS[@]}"; then
  echo "DRIFT: a document claims default redirect is 301 but code defaults to 308"
  DRIFT=1
fi

echo "=== Checking pagination documentation ==="
# Lists page by cursor, never by offset.
if grep -qP 'offset=\d+' "${DOCS[@]}"; then
  echo "DRIFT: a document references offset-based pagination but API uses cursor-based"
  DRIFT=1
fi

if [[ $DRIFT -eq 0 ]]; then
  echo ""
  echo "✅ All documentation drift checks passed."
  exit 0
else
  echo ""
  echo "❌ Documentation drift detected. Please update docs to match source."
  exit 1
fi
