# Lynx operations

Lynx is a single process with two HTTP listeners on top of a PostgreSQL database. The management port (8080) serves the dashboard and the JSON API, and authenticates every caller. The redirect port (3000) resolves short links without authentication.

This document covers deployment, access control, analytics, recovery and configuration. The [README](../README.md) covers the first start, [api.md](api.md) the endpoints, and [performance.md](performance.md) the design of the redirect path.

## Deployment model

Lynx keeps links in memory and invalidates them when they change, so a redirect usually needs no database query. This invalidation is local to the process, which has two consequences:

- Lynx does not scale out. A second process on the same database would keep redirecting to old destinations after a change made through the first, so run one process per database.
- CLI commands run in a process of their own, and the running server does not notice when one of them switches links on or off. Restart the server after such a command.

Only the redirect port has to be public. Neither listener terminates TLS, so each needs a reverse proxy or a tunnel in front of it. The compose file publishes both ports on `127.0.0.1` only, for a proxy on the same host. The redirect port implements HTTP/1.0 and 1.1 but not HTTP/2, and it leaves it to the proxy to time out idle connections.

`GET /` on the redirect port and `GET /api/health` on the management port are health checks.

The image contains one static binary and a CA bundle, and runs as uid 1000 with a read-only root filesystem and no capabilities. It is built for `linux/amd64` and `linux/arm64`, and each [release](https://github.com/BTreeMap/Lynx/releases) also has the binaries.

## Redirect status

`REDIRECT_STATUS_CODE` determines whether a client may remember a redirect. With 301 or 308, a browser may store the destination and skip Lynx from then on, so it can miss a later change, and Lynx no longer counts its visits. With 302, 303 or 307, the browser asks Lynx on every visit. The default is 308; we recommend 307 for links that may change.

A temporary redirect, and the answer for a link that is unknown or switched off, forbids every cache to store it (`Cache-Control: no-store`). Browsers would otherwise keep the 410 of a link after it is switched on again, and a proxy such as Cloudflare would keep any of these answers for minutes if the code looks like a file name, such as `report.pdf`.

## Authentication

`AUTH_MODE` selects how the management port authenticates a request.

| Mode | Credential | Use |
|---|---|---|
| `none` | None. Every request acts as one shared admin | Trials, or a port that nobody else can reach |
| `oauth` | JWT in `Authorization: Bearer` | Any OpenID Connect provider, such as Keycloak, Auth0 or Okta |
| `cloudflare` | JWT in `Cf-Access-Jwt-Assertion` | A dashboard behind Cloudflare Access |

Lynx logs the mode at startup.

In both token modes Lynx checks the signature, issuer, audience and expiry of the token against the provider's key set, and refuses a token that lacks one of these claims or `sub`. Some providers leave the audience out of access tokens; configure them to include the value of `OAUTH_AUDIENCE`. Lynx uses the RSA keys in the set and skips elliptic-curve keys, so the provider has to sign with an RSA algorithm such as RS256.

Lynx fetches the key set at startup and then once an hour, which bounds how long a key stays valid after the provider withdrew it. A token that names an unknown key also causes a fetch, but at most one in 30 seconds. So a new key works after at most that time, and forged tokens cannot flood the provider.

An outage of the provider does not stop Lynx. It keeps the keys it has, tries again every 30 seconds, and starts without any if it has to: redirects need no provider, and sign-in works once the keys are there.

A user is identified by the `sub` claim alone. The dashboard displays the `email` claim of the caller's own token, which Lynx neither stores nor logs.

### OpenID Connect

```bash
AUTH_MODE=oauth
OAUTH_ISSUER_URL=https://auth.example.com/realms/lynx
OAUTH_CLIENT_ID=lynx
OAUTH_REDIRECT_URI=https://lynx.example.com/auth/callback
```

Register Lynx as a public client that uses the authorization code flow with PKCE. The browser runs this flow, and the server only validates the resulting token, so there is no client secret to configure. Lynx discovers the key set from the issuer unless `OAUTH_JWKS_URL` names it, and expects the client id as the audience unless `OAUTH_AUDIENCE` names another.

### Cloudflare Access

```bash
AUTH_MODE=cloudflare
CLOUDFLARE_TEAM_DOMAIN=https://your-team.cloudflareaccess.com
CLOUDFLARE_AUDIENCE=<Application Audience (AUD) tag>
```

Create a self-hosted Access application for the management port's hostname and copy its AUD tag. Cloudflare authenticates the user and adds the signed header to each request, so a request that reaches port 8080 by another route lacks a valid header and gets 401. When a session of Cloudflare Access ends while the dashboard is open, the dashboard asks for a reload, which brings back the sign-in and keeps what was typed.

## Authorization

| Operation | Permitted to |
|---|---|
| List and search | Every user for their own links, admins for all links |
| Open a link, its clicks and its history, change its destination | The link's creator and admins |
| Switch a link off or on | Admins |

A user is an admin if the token grants the role (`"is_admin": true`, or `admin` in a `roles` or `role` claim), or if they were promoted with the CLI. A promotion applies to a pair of user id and authentication mode:

```bash
docker compose exec lynx /lynx user list                       # ids of everyone who has signed in
docker compose exec lynx /lynx admin promote <user-id> oauth   # or: cloudflare
docker compose exec lynx /lynx admin demote <user-id> oauth
docker compose exec lynx /lynx admin list
```

Links created under `AUTH_MODE=none` belong to no real user. After a switch to a token mode, the CLI can assign them to one. It can also switch off everything that a user owns:

```bash
docker compose exec lynx /lynx patch fix-all <user-id>            # every link without a real owner
docker compose exec lynx /lynx patch link <user-id> <code>        # one link
docker compose exec lynx /lynx user links <user-id>               # the links a user owns
docker compose exec lynx /lynx user deactivate-links <user-id>    # switch all of them off
docker compose exec lynx /lynx user reactivate-links <user-id>    # and on again
```

## Analytics

Lynx always counts the clicks of each link. With `ANALYTICS_ENABLED=true` it also breaks them down by hour, country, region, city, autonomous system and IP version. It resolves a client's address to a location in memory and stores only the counts, never the address.

Locations come from MaxMind databases that the operator supplies, such as the free [GeoLite2](https://dev.maxmind.com/geoip/geolite2-free-geolocation-data) City and ASN files. Mount the files and name them in `ANALYTICS_GEOIP_CITY_DB_PATH` and `ANALYTICS_GEOIP_ASN_DB_PATH`. Without them Lynx counts by hour and IP version only. Lynx maps the files into memory when it starts. To update one, replace it with a new file instead of writing into it, and restart Lynx.

Behind a proxy, the peer address is that of the proxy, so `ANALYTICS_TRUSTED_PROXY_MODE` selects where Lynx finds the client's address:

| Mode | Source |
|---|---|
| `none` | The peer address. Correct only without a proxy |
| `standard` | `X-Forwarded-For`, or `Forwarded` in a request without it, read from the right, past the trusted proxies: the ranges in `ANALYTICS_TRUSTED_PROXIES`, or the last `ANALYTICS_NUM_TRUSTED_PROXIES`. A proxy that writes only `Forwarded` has to remove `X-Forwarded-For`, since a client could send it |
| `cloudflare` | `CF-Connecting-IP`. Correct only if the redirect port is reachable through Cloudflare alone, since any other client could forge the header |

With `ANALYTICS_IP_ANONYMIZATION=true`, Lynx truncates an IPv4 address to its first 24 bits and an IPv6 address to its first 48 bits before the lookup. This makes the locations coarser.

The following command reduces the detail of old data. It drops the named dimensions from rows older than 30 days and merges the rows that then have the same key, which preserves the hour and the totals. `--drop` also accepts `country_code` and `asn`.

```bash
docker compose exec lynx /lynx analytics prune --retention-days 30 --drop city,region
```

## Storage

A change of destination is committed before the API call returns. Clicks and analytics are buffered in memory instead, and written every 5 and 60 seconds by default. On SIGTERM, which `docker stop` sends, or SIGINT, Lynx gives open API requests three seconds to finish and flushes both buffers before it exits; a hard kill loses what is still in them. While the database is away, both buffers keep what they hold and write it later. Each batch counts once, even if the connection breaks during its commit.

Links are never deleted, and every change of destination appends the earlier one to the link's history. Database triggers refuse any deletion of either.

## Backup and recovery

The database holds all state. The dump can run while Lynx serves requests:

```bash
docker compose exec -T postgres pg_dump -U lynx -Fc lynx > lynx.dump
```

To restore, stop Lynx first, so that no cached link outlives the data it came from:

```bash
docker compose stop lynx
docker compose exec -T postgres pg_restore -U lynx -d lynx --clean --if-exists < lynx.dump
docker compose start lynx
```

On a PostgreSQL server that you run yourself, the role that Lynx uses must own the database, because the first migration enables the `pg_trgm` extension for search. Lynx is tested with PostgreSQL 16 and 18.

## Upgrades

`docker compose pull` and `docker compose up -d` install the newest version of the main branch. To follow releases, or to stay on one version, set `LYNX_IMAGE_TAG` in `.env`:

| Tag | Image |
|---|---|
| `latest` | The newest version of the main branch (default) |
| `stable` | The highest release |
| `0.4` | The highest release of the 0.4 series |
| `0.4.0` | The newest release numbered 0.4.0 |
| `0.4.0-20261226-1a2b3c4` | Exactly this version |

The [releases page](https://github.com/BTreeMap/Lynx/releases) lists every version. `docker compose exec lynx /lynx --version` prints the one in use.

Lynx applies its schema migrations when it starts and records them in the database. An older image refuses to start on a database that a newer one has migrated, so take a backup before an upgrade: restoring it is the only way back.

## Limits

| Resource | Limit | Beyond it |
|---|---|---|
| Body of an API request | 2 MiB | 413 |
| Short code | 256 bytes | 400 |
| Destination | 64 KiB | 400 |
| Text of a search | 1,024 bytes | 400 |
| Entries in one answer | 1,000 | Lynx returns 1,000 |
| Request line and headers on the redirect port | 16 KiB, 64 headers | 431, and the connection closes |

The dashboard allows a quarter of each length, counted in UTF-16 units: 64 for a code, and 16,384 for a destination once it is percent-encoded. A unit takes at most 3 bytes, so the API accepts whatever the dashboard does.

## Configuration

The compose file sets `DATABASE_URL` and passes every other variable in `.env` to Lynx. `docker compose up -d` applies a change. Without Docker, Lynx reads environment variables, and a `.env` file in its working directory if there is one. An empty variable counts as unset. Lynx does not start with a value it cannot use, and names the variable.

| Variable | Default | Meaning |
|---|---|---|
| `DATABASE_URL` | required | PostgreSQL 16 or later, such as `postgresql://user:password@host:5432/lynx` |
| `DATABASE_MAX_CONNECTIONS` | `30` | Size of the connection pool |
| `API_ADDR` | `[::]:8080` | Listen address of the management port. `[::]` is every interface, over IPv4 and IPv6 |
| `REDIRECT_ADDR` | `[::]:3000` | Listen address of the redirect port |
| `REDIRECT_BASE_URL` | from `REDIRECT_ADDR`, such as `http://localhost:3000` | Public origin of short links, for the dashboard and the API |
| `REDIRECT_SCHEME` | `https` on port 443, else `http` | Scheme of short links when `REDIRECT_BASE_URL` is not set |
| `REDIRECT_STATUS_CODE` | `308` | `301`, `302`, `303`, `307` or `308` |
| `LYNX_SERVER_SECRET` | random at each start | Key that signs page cursors. Without a fixed value, a cursor from before a restart is refused. Use at least 32 random characters |
| `AUTH_MODE` | `none` | `none`, `oauth` or `cloudflare` |
| `DISABLE_AUTH` | `false` | `true` forces `AUTH_MODE=none` |
| `OAUTH_ISSUER_URL` | required for `oauth` | Expected issuer, and the base URL for discovery |
| `OAUTH_CLIENT_ID` | required for `oauth` | Client id of the dashboard |
| `OAUTH_REDIRECT_URI` | required for `oauth` | `https://<dashboard host>/auth/callback` |
| `OAUTH_SCOPES` | `openid profile email` | Scopes that the dashboard requests |
| `OAUTH_AUDIENCE` | the client id | Expected `aud` claim |
| `OAUTH_JWKS_URL` | discovered | The provider's key set |
| `CLOUDFLARE_TEAM_DOMAIN` | required for `cloudflare` | `https://<team>.cloudflareaccess.com` |
| `CLOUDFLARE_AUDIENCE` | required for `cloudflare` | AUD tag of the Access application |
| `ANALYTICS_ENABLED` | `false` | Count clicks by hour and location |
| `ANALYTICS_GEOIP_CITY_DB_PATH` | none | MaxMind City database (`.mmdb`) |
| `ANALYTICS_GEOIP_ASN_DB_PATH` | none | MaxMind ASN database (`.mmdb`) |
| `ANALYTICS_TRUSTED_PROXY_MODE` | `none` | `none`, `standard` or `cloudflare` |
| `ANALYTICS_TRUSTED_PROXIES` | none | CIDR ranges, separated by commas, such as `10.0.0.0/8,172.16.0.0/12` |
| `ANALYTICS_NUM_TRUSTED_PROXIES` | none | Addresses to skip at the end of the header: one for each proxy in front of Lynx, except the one that connects to it |
| `ANALYTICS_IP_ANONYMIZATION` | `false` | Truncate addresses before the lookup |
| `ANALYTICS_FLUSH_INTERVAL_SECS` | `60` | Interval between writes of analytics |
| `CACHE_MAX_ENTRIES` | `500000` | Links in the shared cache |
| `CACHE_FLUSH_INTERVAL_SECS` | `5` | Interval between writes of clicks |
| `ACTOR_FLUSH_INTERVAL_MS` | `100` | Interval at which cores hand over clicks and visits. The counts in the API trail by about this much |
| `RUST_LOG` | `info` | Log filter |
