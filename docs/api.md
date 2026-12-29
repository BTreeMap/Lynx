# Lynx API

The management port (8080) offers a JSON API to create, change and measure links, and the redirect port (3000) resolves them. [operations.md](operations.md) describes authentication and permissions.

## Conventions

Every endpoint except `/api/health` and `/api/auth/mode` needs the credential of the configured `AUTH_MODE`. With `oauth`, send the token as `Authorization: Bearer <token>`.

The API sends no CORS headers, so only pages from its own origin, such as the dashboard, can call it from a browser. Other clients are not restricted.

Requests and responses are JSON, and times are Unix seconds. An error has the form `{"error": "<message>"}`.

| Status | Meaning |
|---|---|
| 400 | A malformed code, destination, search or cursor, one that is too long, a code that no browser can open, or a body not declared as `application/json` |
| 401 | A missing or invalid credential |
| 403 | The caller is neither the creator nor an admin, or the call needs an admin |
| 404 | No such link |
| 409 | The requested code is taken |
| 413 | The body is larger than 2 MiB |

`{code}` in a path is the short code in base64url without padding, because a code may contain any character. For `gh` it is `Z2g`.

Lists return pages, newest first, as `urls` (`items` for a search), with `has_more` and, if there is another page, `next_cursor`. The client sends this opaque, signed cursor back as `cursor`.

## Links

| Method and path | Effect |
|---|---|
| `POST /api/urls` | Creates a link to `url` and returns 201. `custom_code` is optional; without it Lynx draws a random code of three or more characters. Space around it does not count. If the caller already has an active link with this code and this destination, it is returned with 200, so a client that got no answer can send the request again |
| `GET /api/urls` | Lists the caller's links, or everyone's for an admin. `limit` is 1 to 1000 and defaults to 50 |
| `GET /api/urls/search` | Lists those of them that match every given condition. `limit` as above |
| `GET /api/urls/{code}` | One link |
| `PATCH /api/urls/{code}` | Changes its `url`. The history gets an entry only if the destination is another one |
| `GET /api/urls/{code}/history` | Earlier destinations, with the time of each change and its author |
| `PUT /api/urls/{code}/deactivate` | Switches the link off |
| `PUT /api/urls/{code}/reactivate` | Switches it on |

A search needs at least one of these conditions:

| Parameter | Matches |
|---|---|
| `q` | Part of the code, case-sensitive, or of the destination, ignoring case |
| `is_active` | `true` or `false` |
| `created_from`, `created_to` | The time of creation, from inclusive, to exclusive |
| `created_by` | The creator's id. Another user's id gives an empty list, except to an admin |

A destination is an absolute URL with any scheme, such as `https:` or `mailto:`. It may contain visible ASCII only, because the redirect sends it as an HTTP header, so the client has to percent-encode other characters. Lynx refuses anything else with 400. A code may contain any character, but no `.` or `..` between slashes, because a browser removes those from an address before it asks. To restore an earlier destination, send it with `PATCH`, which records the change like any other.

A change takes effect before the call returns, so the next redirect that reaches Lynx goes to the new destination.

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

## Analytics

| Method and path | Returns |
|---|---|
| `GET /api/analytics/{code}` | Counts by hour and location, latest hour first |
| `GET /api/analytics/{code}/aggregate` | Counts summed by `group_by`: `country` (default), `region`, `city`, `asn`, `hour` or `day` |

Both accept `start_time`, `end_time` (inclusive) and `limit` (1 to 1000, default 100), and also return the link's total `clicks`. Both include visits that are still in memory. Without `ANALYTICS_ENABLED=true` only `clicks` is counted.

## Other endpoints

| Method and path | Returns |
|---|---|
| `GET /api/health` | 200 while the process serves requests |
| `GET /api/auth/mode` | The authentication mode and the public settings that the dashboard needs |
| `GET /api/user/info` | The caller's `user_id` and `is_admin`, and the `email` in the token if there is one |

## Redirects

`GET /<code>` and `HEAD /<code>` on port 3000 return the configured redirect status with the destination in `Location`. The code is percent-decoded, and the query string is ignored. Only a permanent redirect may be stored; the answers 302, 303, 307, 404 and 410 have `Cache-Control: no-store`.

| Status | Meaning |
|---|---|
| 301, 302, 303, 307 or 308 | The link is active |
| 400 | The request has a body, a code that is not UTF-8, or is not valid HTTP/1.x |
| 404 | No such link |
| 405 | A method other than `GET` and `HEAD` |
| 410 | The link is switched off |
| 431 | More than 64 headers, or more than 16 KiB received before the headers end |
