# Lynx API

Everything the dashboard does, for programs. The API is on the dashboard's port, under `/api`.

Every call needs the same sign-in as the dashboard, except the first two. With `AUTH_MODE=oauth`, send the access token as `Authorization: Bearer <token>`.

```text
GET   /api/health
GET   /api/auth/mode
GET   /api/user/info
POST  /api/urls                          {"url": "...", "custom_code": "..."}
GET   /api/urls                          ?limit=&cursor=
GET   /api/urls/search                   ?q=&is_active=&created_by=&created_from=&created_to=&limit=&cursor=
GET   /api/urls/{code}
PATCH /api/urls/{code}                   {"url": "..."}; owner or admin
GET   /api/urls/{code}/history           owner or admin
PUT   /api/urls/{code}/deactivate        admin
PUT   /api/urls/{code}/reactivate        admin
GET   /api/analytics/{code}              ?start_time=&end_time=&limit=
GET   /api/analytics/{code}/aggregate    ?group_by=country|region|city|asn|hour|day
```

Create a link, change it, and see where it went before:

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

- In a path, `{code}` is the short code in base64url without padding, because a code may contain any character.
- A destination may contain visible ASCII only, since the redirect sends it as an HTTP header. Percent-encode the rest, as the dashboard does. Otherwise the answer is `400`.
- To restore an earlier destination, send it with `PATCH`.
- Lists and search return a `next_cursor`. Send it back as `cursor` for the next page.
- Search needs `q`, a filter, or both.
- Times are Unix seconds.

## Redirects

Port 3000 answers `GET /<code>` and `HEAD /<code>` with the redirect. A link that is switched off answers `410 Gone`, and an unknown code `404 Not Found`. A request with a body is refused.
