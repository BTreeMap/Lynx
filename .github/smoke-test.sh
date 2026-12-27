#!/usr/bin/env bash
# smoke-test.sh <image>: starts it as README does, opens page, creates link, follows it.
set -euo pipefail
cd "$(dirname "$0")/.."
docker tag "$1" ghcr.io/btreemap/lynx:latest
work=$(mktemp -d)
cp docker-compose.yml "$work"
cd "$work"
echo "LYNX_SERVER_SECRET=$(openssl rand -hex 32)" >.env
trap 'docker compose logs lynx; docker compose down --volumes; rm -r "$work"' EXIT
# Docker Hub fails now and then.
for _ in 1 2 3; do docker compose pull --quiet postgres && break; sleep 5; done
docker compose up --detach
curl -fsS --retry 30 --retry-all-errors --retry-delay 1 http://127.0.0.1:8080/ | grep '<script'
code=$(curl -fsS http://127.0.0.1:8080/api/urls -H 'content-type: application/json' \
  -d '{"url":"https://example.com/docs"}' | jq -r .short_code)
curl -fsSI "http://127.0.0.1:3000/$code" | grep -i '^location: https://example.com/docs'
