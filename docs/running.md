# Running Lynx

Sign-in, people, clicks by place, backups and settings, for whoever keeps a Lynx server going. The [README](../README.md) covers the first start and what to set before you share links.

## Sign-in

`AUTH_MODE` decides how the dashboard and the API know who is calling. Redirects never ask.

| Mode | Use it when | Who a person is |
|---|---|---|
| `none` | You are trying Lynx out, or nobody else can reach port 8080 | Everyone is one shared admin |
| `oauth` | You have an OpenID Connect provider, such as Keycloak, Auth0 or Okta | The `sub` claim of the access token |
| `cloudflare` | Port 8080 is published through Cloudflare Access | The `sub` claim of the Access token |

The log names the mode when Lynx starts. Check it: Lynx treats a value it does not know as `none`, with a warning.

Lynx knows a person by `sub` alone. The dashboard shows you the email address in your own token, and Lynx never stores it.

### OpenID Connect

```bash
AUTH_MODE=oauth
OAUTH_ISSUER_URL=https://auth.example.com/realms/lynx
OAUTH_CLIENT_ID=lynx
OAUTH_REDIRECT_URI=https://lynx.example.com/auth/callback
```

Register Lynx with your provider as a public client that uses the authorization code flow with PKCE. There is no client secret. The dashboard sends you to the provider and keeps the access token in the browser. Lynx checks the token's signature against the keys your provider publishes, and its issuer and audience. The audience is the client id unless you set `OAUTH_AUDIENCE`.

### Cloudflare Access

```bash
AUTH_MODE=cloudflare
CLOUDFLARE_TEAM_DOMAIN=https://your-team.cloudflareaccess.com
CLOUDFLARE_AUDIENCE=<Application Audience (AUD) tag>
```

Create a self-hosted Access application for the hostname of the dashboard and copy its AUD tag from the application's settings. Cloudflare signs every request it lets through, and Lynx checks that signature. A request that comes to the port any other way is refused.

## People and admins

People work with the links they created. Admins see everyone's links, and only they can switch a link off or on.

Someone is an admin if their token says so (`"is_admin": true`, or `admin` in a `roles` or `role` claim), or if you promote them. They have to sign in once first, so that Lynx knows their id.

```bash
docker compose exec lynx /lynx user list                       # everyone's id, and who is an admin
docker compose exec lynx /lynx admin promote <user-id> oauth   # or: cloudflare
docker compose exec lynx /lynx admin demote <user-id> oauth
docker compose exec lynx /lynx admin list
```

Links made under `AUTH_MODE=none` belong to nobody in particular. After you turn sign-in on, `patch fix-all` gives them to a person.

```bash
docker compose exec lynx /lynx patch fix-all <user-id>            # every link without a real owner
docker compose exec lynx /lynx patch link <user-id> <code>        # one link
docker compose exec lynx /lynx user links <user-id>               # what a person has
docker compose exec lynx /lynx user deactivate-links <user-id>    # switch all of them off; reactivate-links undoes it
```

A running server keeps links in memory, so restart it after `deactivate-links` or `reactivate-links`.

## Clicks by place

Lynx always counts clicks. With `ANALYTICS_ENABLED=true` it also counts them per hour by country, region, city, network (ASN) and IP version. It looks up a visitor's address in memory and stores only the counts.

The places come from MaxMind files that you download and mount, such as the free [GeoLite2](https://dev.maxmind.com/geoip/geolite2-free-geolocation-data) City and ASN databases. Name them in `ANALYTICS_GEOIP_CITY_DB_PATH` and `ANALYTICS_GEOIP_ASN_DB_PATH`. Without them Lynx counts by hour and IP version.

Behind a proxy, tell Lynx where to find the visitor's address, or every click seems to come from the proxy:

| `ANALYTICS_TRUSTED_PROXY_MODE` | Address used |
|---|---|
| `none` (default) | The one that connects. Right when visitors reach Lynx directly |
| `standard` | `Forwarded` or `X-Forwarded-For`, read from the right, past the proxies you trust: the ranges in `ANALYTICS_TRUSTED_PROXIES`, or the last `ANALYTICS_NUM_TRUSTED_PROXIES` |
| `cloudflare` | `CF-Connecting-IP`. Only when visitors can reach the port through Cloudflare alone, because anyone else could send that header |

With `ANALYTICS_IP_ANONYMIZATION=true`, Lynx drops the last octet of an IPv4 address and all but the first 48 bits of an IPv6 address before it looks up the place. Places become coarser.

To keep less about old clicks, forget some of the detail. Every click keeps its hour, and rows that then say the same are merged:

```bash
# --drop also takes country_code and asn
docker compose exec lynx /lynx analytics prune --retention-days 30 --drop city,region
```

## Backups

Everything is in the PostgreSQL database. Back it up while the server runs:

```bash
docker compose exec -T postgres pg_dump -U lynx -Fc lynx > lynx.dump
```

To restore the file:

```bash
docker compose stop lynx
docker compose exec -T postgres pg_restore -U lynx -d lynx --clean --if-exists < lynx.dump
docker compose start lynx
```

## Good to know

- Run one Lynx per database. It remembers the links it has served, so a second one would not notice a change made through the first.
- Port 3000 speaks HTTP/1.0 and 1.1. A proxy in front of it must not use HTTP/2 to reach it.
- `GET /` on port 3000 and `GET /api/health` on port 8080 are health checks.
- Clicks are written every five seconds and analytics every minute. SIGTERM and SIGINT, which `docker stop` sends, let Lynx write what is left.
- If you bring your own PostgreSQL, Lynx's user must own the database, because Lynx enables the `pg_trgm` extension for search. Lynx is tested with PostgreSQL 16 and 18.
- Each [release](https://github.com/BTreeMap/Lynx/releases) also has Linux binaries for amd64 and arm64.

## Settings

Lynx reads environment variables, and a `.env` file in its working directory if there is one.

| Variable | Default | Meaning |
|---|---|---|
| `DATABASE_URL` | required | PostgreSQL 16 or later, such as `postgresql://user:password@host:5432/lynx` |
| `DATABASE_MAX_CONNECTIONS` | `30` | Connections to PostgreSQL |
| `API_ADDR` | `[::]:8080` | Where the dashboard and the API listen. `[::]` is every interface, over IPv4 and IPv6; `127.0.0.1:8080` keeps them on this machine |
| `REDIRECT_ADDR` | `[::]:3000` | Where redirects are served |
| `REDIRECT_BASE_URL` | from `REDIRECT_ADDR`, such as `http://localhost:3000` | How short links begin in the dashboard |
| `REDIRECT_SCHEME` | `https` on port 443, else `http` | Scheme of short links when `REDIRECT_BASE_URL` is not set |
| `REDIRECT_STATUS_CODE` | `308` | `301`, `302`, `303`, `307` or `308` |
| `SHORT_CODE_MAX_LENGTH` | `50` | Longest code, in bytes; at most 256 |
| `LYNX_SERVER_SECRET` | random at each start | Use 32 random characters or more. Signs the place in a long list, so that "Show more" still works after a restart |
| `AUTH_MODE` | `none` | `none`, `oauth` or `cloudflare` |
| `DISABLE_AUTH` | `false` | `true` forces `AUTH_MODE=none` |
| `OAUTH_ISSUER_URL` | required for `oauth` | The provider. Lynx discovers its other addresses from here |
| `OAUTH_CLIENT_ID` | required for `oauth` | Client id of the dashboard |
| `OAUTH_REDIRECT_URI` | required for `oauth` | `https://<dashboard host>/auth/callback` |
| `OAUTH_SCOPES` | `openid profile email` | What the dashboard asks for |
| `OAUTH_AUDIENCE` | the client id | Audience that a token must have |
| `OAUTH_JWKS_URL` | discovered | Where the signing keys are |
| `OAUTH_JWKS_CACHE_SECS` | `300` | How long Lynx keeps the signing keys |
| `CLOUDFLARE_TEAM_DOMAIN` | required for `cloudflare` | `https://<team>.cloudflareaccess.com` |
| `CLOUDFLARE_AUDIENCE` | required for `cloudflare` | AUD tag of the Access application |
| `CLOUDFLARE_CERTS_CACHE_SECS` | `86400` | How long Lynx keeps Cloudflare's signing keys |
| `ANALYTICS_ENABLED` | `false` | Count clicks by place |
| `ANALYTICS_GEOIP_CITY_DB_PATH` | none | MaxMind City database (`.mmdb`) |
| `ANALYTICS_GEOIP_ASN_DB_PATH` | none | MaxMind ASN database (`.mmdb`) |
| `ANALYTICS_TRUSTED_PROXY_MODE` | `none` | `none`, `standard` or `cloudflare` |
| `ANALYTICS_TRUSTED_PROXIES` | none | Ranges, separated by commas, such as `10.0.0.0/8,172.16.0.0/12` |
| `ANALYTICS_NUM_TRUSTED_PROXIES` | none | How many proxies stand in front of Lynx |
| `ANALYTICS_IP_ANONYMIZATION` | `false` | Shorten addresses before the lookup |
| `ANALYTICS_FLUSH_INTERVAL_SECS` | `60` | How often analytics are written |
| `CACHE_MAX_ENTRIES` | `500000` | Links kept in memory |
| `CACHE_FLUSH_INTERVAL_SECS` | `5` | How often clicks are written |
| `ACTOR_BUFFER_SIZE` | `1000000` | Clicks that may wait in the queue during a burst |
| `ACTOR_FLUSH_INTERVAL_MS` | `100` | How often clicks move on to the dashboard. A count may trail by twice this |
| `FRONTEND_STATIC_DIR` | none | Serve the dashboard from this directory instead of the one built in |
