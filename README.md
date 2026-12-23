# Lynx

A self-hosted URL shortener. The public follows links on one port, and you manage them on another, behind OpenID Connect or Cloudflare Access.

A short link has two kinds of users. Anyone on the internet may follow it, while only a few people create and edit links. Lynx runs a separate HTTP server for each, so the redirect port can sit on a public domain while the management port stays on a private network or behind single sign-on. It is one binary with the dashboard built in, and it stores links in SQLite or PostgreSQL.

## What you get

- Short links with a code you choose or a random one. Random codes start at three characters and grow as the short ones fill up.
- A web dashboard to create, search and edit links, with click counts and charts.
- Destinations you can change later. Every earlier destination is kept, and you can restore any of them.
- Links that are never deleted. An admin can deactivate a link, which then answers `410 Gone` until it is reactivated. The database itself refuses to delete rows from the links table.
- Sign-in through any OpenID Connect provider or Cloudflare Access. Each person sees their own links, and admins see all of them.
- Optional analytics by country, region, city, network and hour, from a MaxMind database you supply. No IP address is stored.
- A JSON API for everything the dashboard does.

## Run it

```bash
docker run -d --name lynx \
  -p 8080:8080 -p 3000:3000 \
  -v lynx:/home/lynx \
  -e REDIRECT_BASE_URL=http://localhost:3000 \
  ghcr.io/btreemap/lynx:stable
```

Open `http://localhost:8080`, create a link, and follow it at `http://localhost:3000/<code>`. Links are saved in a SQLite file in the `lynx` volume.

This first run has no sign-in. Lynx starts with `AUTH_MODE=none`, where every request is treated as an admin. Choose a [sign-in mode](#sign-in) before anyone else can reach port 8080.

Image tags: `stable` is the newest release, a version such as `0.3.1` pins one release, and `latest` follows the main branch. Each [release](https://github.com/BTreeMap/Lynx/releases) also carries Linux binaries (amd64, arm64). To build from source you need Rust and Node.js; see [AGENTS.md](AGENTS.md).

### With PostgreSQL

```yaml
services:
  postgres:
    image: postgres:18-alpine3.23
    environment:
      POSTGRES_USER: lynx
      POSTGRES_PASSWORD: ${POSTGRES_PASSWORD}
      POSTGRES_DB: lynx
    volumes:
      - postgres:/var/lib/postgresql
    healthcheck:
      test: ["CMD-SHELL", "pg_isready -U lynx"]
      interval: 5s

  lynx:
    image: ghcr.io/btreemap/lynx:stable
    ports:
      - "8080:8080"
      - "3000:3000"
    environment:
      DATABASE_BACKEND: postgres
      DATABASE_URL: postgresql://lynx:${POSTGRES_PASSWORD}@postgres:5432/lynx
      REDIRECT_BASE_URL: https://go.example.com
      LYNX_SERVER_SECRET: ${LYNX_SERVER_SECRET}
      AUTH_MODE: cloudflare
      CLOUDFLARE_TEAM_DOMAIN: https://your-team.cloudflareaccess.com
      CLOUDFLARE_AUDIENCE: ${CLOUDFLARE_AUDIENCE}
    depends_on:
      postgres:
        condition: service_healthy

volumes:
  postgres:
```

Lynx creates the tables it needs when it starts. It is tested against PostgreSQL 18. Search is faster with the `pg_trgm` extension, which Lynx enables when its database role is allowed to.

## Before you go public

- Set `REDIRECT_BASE_URL` to the address people will see, such as `https://go.example.com`. The dashboard builds every short link from it.
- Set `LYNX_SERVER_SECRET` to a random string of 32 characters or more. Without it Lynx makes up a key at each start, and a list page that was open across a restart cannot load its next page.
- Put HTTPS in front of both ports with a reverse proxy or a tunnel. Lynx itself speaks plain HTTP.
- Run one Lynx process per database. Each process remembers the links it has served, with no expiry, so a second process would keep redirecting a link after the first one deactivated or changed it.
- Stop Lynx with SIGTERM or SIGINT, which is what `docker stop` sends. Click counts are written every five seconds and analytics every minute; a clean stop writes what is pending, and a kill loses it.
- Think about `REDIRECT_STATUS_CODE`. The default, 308, is a permanent redirect that browsers may remember. A visitor who has already followed a link might not see a later change or deactivation. Use 307 if you expect to edit destinations.

## Sign-in

`AUTH_MODE` selects how the management port knows who is calling. The redirect port never asks.

| Mode | Use it when | Who is the user |
|---|---|---|
| `none` | You are trying Lynx out, or the port is reachable only by you | Everyone is one shared admin |
| `oauth` | You have an OpenID Connect provider such as Keycloak, Auth0 or Okta | The `sub` claim of the access token |
| `cloudflare` | Port 8080 is published through Cloudflare Access | The `sub` claim of the Access token |

Check the startup log for the mode in effect. A value Lynx does not recognize is treated as `none`, with a warning.

The dashboard shows you the email address in your token. Lynx identifies you by `sub` alone and never stores the email. If your database still holds email addresses, Lynx erases them when it starts; backups you made before keep them.

### OpenID Connect

```bash
AUTH_MODE=oauth
OAUTH_ISSUER_URL=https://auth.example.com/realms/lynx
OAUTH_CLIENT_ID=lynx
OAUTH_REDIRECT_URI=https://lynx.example.com/auth/callback
```

Register Lynx with your provider as a public client that uses the authorization code flow with PKCE; there is no client secret. The dashboard sends you to the provider to sign in and keeps the access token in the browser. The API accepts the same token as `Authorization: Bearer <token>` and checks its signature against the provider's published keys, its issuer and its audience. The audience defaults to the client id; set `OAUTH_AUDIENCE` if your provider issues a different one.

### Cloudflare Access

```bash
AUTH_MODE=cloudflare
CLOUDFLARE_TEAM_DOMAIN=https://your-team.cloudflareaccess.com
CLOUDFLARE_AUDIENCE=<Application Audience (AUD) tag>
```

Create a self-hosted Access application for the hostname that serves port 8080, and copy its AUD tag from the application's settings. Cloudflare signs each request it lets through, and Lynx verifies that signature, so a request that reaches the port without passing through Access is refused.

### Admins

Admins see every link and are the only ones who can deactivate or reactivate one. Everyone else works with the links they created.

A person is an admin if their token says so (`"is_admin": true`, or `admin` in a `roles` or `role` claim) or if you promote them:

```bash
docker exec lynx /lynx user list                       # ids of everyone who has signed in
docker exec lynx /lynx admin promote <user-id> oauth   # or: cloudflare
docker exec lynx /lynx admin demote <user-id> oauth
docker exec lynx /lynx admin list
```

Four more commands help with housekeeping:

```bash
lynx user links <user-id>                 # one person's links
lynx user deactivate-links <user-id>      # or reactivate-links; restart the server afterwards
lynx patch link <user-id> <code>          # give a link to someone
lynx patch fix-all <user-id>              # give every link without a real owner to someone
```

Links created under `AUTH_MODE=none` belong to a placeholder user. `patch fix-all` hands them to a real person after you turn sign-in on. A running server keeps serving links it has already loaded, which is why bulk deactivation from the command line needs a restart.

## Analytics

Click counts are always on. Set `ANALYTICS_ENABLED=true` to also record where visits come from. Lynx then counts visits per link in hourly buckets by country, region, city, network (ASN) and IP version. It looks each visitor's address up in memory and stores only those counts.

Locations come from MaxMind databases that you download, for example the free [GeoLite2](https://dev.maxmind.com/geoip/geolite2-free-geolocation-data) City and ASN files. Without them Lynx still counts visits by hour and IP version.

Tell Lynx where the visitor's address comes from, or every visit will appear to come from your proxy:

| `ANALYTICS_TRUSTED_PROXY_MODE` | Address used |
|---|---|
| `none` (default) | The TCP peer. Right when visitors connect to Lynx directly |
| `standard` | `Forwarded` or `X-Forwarded-For`, read from the right, skipping proxies you trust: either the ranges in `ANALYTICS_TRUSTED_PROXIES` or the last `ANALYTICS_NUM_TRUSTED_PROXIES` hops |
| `cloudflare` | `CF-Connecting-IP`. Use it only when the redirect port is reachable through Cloudflare alone, because anyone else could set that header |

`ANALYTICS_IP_ANONYMIZATION=true` drops the last octet of an IPv4 address, and all but the first 48 bits of an IPv6 address, before the lookup. Locations become coarser.

To shrink old data, merge buckets older than a cutoff and forget some of their detail:

```bash
lynx analytics prune --retention-days 30 --drop city,region
```

## Configuration

Lynx reads environment variables, and a `.env` file in the working directory if there is one. The Docker image changes one default: the database is `sqlite:///home/lynx/lynx.db`.

| Variable | Default | Meaning |
|---|---|---|
| `DATABASE_BACKEND` | `sqlite` | `sqlite` or `postgres` |
| `DATABASE_URL` | `sqlite://./lynx.db` | Connection string, e.g. `postgresql://user:password@host:5432/lynx` |
| `DATABASE_MAX_CONNECTIONS` | `30` | Connection pool size |
| `API_ADDR` | `[::]:8080` | Where the dashboard and API listen. `[::]` is every interface, over IPv4 and IPv6; `127.0.0.1:8080` keeps them on this machine |
| `REDIRECT_ADDR` | `[::]:3000` | Where redirects are served |
| `REDIRECT_BASE_URL` | from `REDIRECT_ADDR`, as `http://localhost:3000` | Public address of the redirect server, shown in the dashboard |
| `REDIRECT_SCHEME` | `https` on port 443, else `http` | Scheme used when `REDIRECT_BASE_URL` is not set |
| `REDIRECT_STATUS_CODE` | `308` | `301`, `302`, `303`, `307` or `308` |
| `SHORT_CODE_MAX_LENGTH` | `50` | Longest code allowed, in bytes; at most 256 |
| `LYNX_SERVER_SECRET` | random at each start | Signs the page cursors of list and search |
| `AUTH_MODE` | `none` | `none`, `oauth` or `cloudflare` |
| `DISABLE_AUTH` | `false` | `true` forces `AUTH_MODE=none` |
| `OAUTH_ISSUER_URL` | required for `oauth` | Issuer, also used to discover the provider's endpoints |
| `OAUTH_CLIENT_ID` | required for `oauth` | Client id the dashboard signs in with |
| `OAUTH_REDIRECT_URI` | required for `oauth` | `https://<management host>/auth/callback` |
| `OAUTH_SCOPES` | `openid profile email` | Scopes the dashboard asks for |
| `OAUTH_AUDIENCE` | the client id | Audience a token must carry |
| `OAUTH_JWKS_URL` | discovered | Where to fetch signing keys, if not from discovery |
| `OAUTH_JWKS_CACHE_SECS` | `300` | How long signing keys are kept |
| `CLOUDFLARE_TEAM_DOMAIN` | required for `cloudflare` | `https://<team>.cloudflareaccess.com` |
| `CLOUDFLARE_AUDIENCE` | required for `cloudflare` | AUD tag of the Access application |
| `CLOUDFLARE_CERTS_CACHE_SECS` | `86400` | How long Cloudflare's signing keys are kept |
| `ANALYTICS_ENABLED` | `false` | Record where visits come from |
| `ANALYTICS_GEOIP_CITY_DB_PATH` | none | MaxMind City database (`.mmdb`) |
| `ANALYTICS_GEOIP_ASN_DB_PATH` | none | MaxMind ASN database (`.mmdb`) |
| `ANALYTICS_TRUSTED_PROXY_MODE` | `none` | `none`, `standard` or `cloudflare` |
| `ANALYTICS_TRUSTED_PROXIES` | none | Comma-separated ranges, e.g. `10.0.0.0/8,172.16.0.0/12` |
| `ANALYTICS_NUM_TRUSTED_PROXIES` | none | Number of proxies in front of Lynx |
| `ANALYTICS_IP_ANONYMIZATION` | `false` | Shorten addresses before the lookup |
| `ANALYTICS_FLUSH_INTERVAL_SECS` | `60` | How often analytics are written |
| `CACHE_MAX_ENTRIES` | `500000` | Links kept in memory for fast redirects |
| `CACHE_FLUSH_INTERVAL_SECS` | `5` | How often click counts are written |
| `ACTOR_BUFFER_SIZE` | `1000000` | Clicks that may wait in the queue during a burst |
| `ACTOR_FLUSH_INTERVAL_MS` | `100` | How often click counts move toward the dashboard; a count may trail by twice this |
| `FRONTEND_STATIC_DIR` | none | Serve the dashboard from this directory instead of the built-in copy |

## API

The API lives under `/api` on the management port. Every call needs the same sign-in as the dashboard, except the first two.

```text
GET   /api/health
GET   /api/auth/mode
GET   /api/user/info
POST  /api/urls                                         {"url": "...", "custom_code": "..."}
GET   /api/urls                                         ?limit=&cursor=
GET   /api/urls/search                                  ?q=&is_active=&created_by=&created_from=&created_to=&limit=&cursor=
GET   /api/urls/{code}
PATCH /api/urls/{code}                                  {"url": "..."}; owner or admin
GET   /api/urls/{code}/history                          owner or admin
PUT   /api/urls/{code}/deactivate                       admin
PUT   /api/urls/{code}/reactivate                       admin
GET   /api/analytics/{code}                             ?start_time=&end_time=&limit=
GET   /api/analytics/{code}/aggregate                   ?group_by=country|region|city|asn|hour|day
```

In a path, `{code}` is the short code in base64url without padding, so that a code may hold any character. A destination must be visible ASCII, because the redirect sends it as an HTTP header: percent-encode anything else, as the dashboard does. Create and update answer `400` otherwise. To restore an earlier destination, send it back with `PATCH`; the dashboard's Restore button does that. Times are Unix seconds. List and search return a `next_cursor` to pass back for the next page. Search needs `q`, a filter, or both.

```bash
curl -X POST http://localhost:8080/api/urls \
  -H 'Content-Type: application/json' \
  -d '{"url": "https://github.com/BTreeMap/Lynx", "custom_code": "gh"}'

code=$(printf %s gh | basenc --base64url | tr -d '=')    # Z2g

curl -X PATCH "http://localhost:8080/api/urls/$code" \
  -H 'Content-Type: application/json' \
  -d '{"url": "https://github.com/BTreeMap"}'

curl "http://localhost:8080/api/urls/$code/history"
```

The redirect port answers `GET /<code>` and `HEAD /<code>` with the redirect, `410 Gone` for a deactivated link and `404 Not Found` for an unknown code. `GET /` on that port is a health check. The port speaks HTTP/1.1 and 1.0 only and accepts no request body, so a reverse proxy in front of it must not use HTTP/2 to reach it.

## Contributing

Build commands, code layout and the rules every change follows are in [AGENTS.md](AGENTS.md).

MIT licensed.
