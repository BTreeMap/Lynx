<img src="frontend/public/favicon.svg" width="72" alt="">

# Lynx

A self-hosted URL shortener. You can change where a link goes after you have shared it.

<p>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screens-dark.webp">
  <img src="docs/screens-light.webp" width="820" alt="Two screens of the dashboard: a list of short links with their clicks, and one link with a chart of clicks and the countries they came from">
</picture>
</p>

A short link ends up where you can't reach it any more: on a slide, on a poster, in someone's bookmarks. With Lynx you point it somewhere new, and the link people already have keeps working. Lynx remembers every earlier destination and never deletes a link.

The public only reaches a port that redirects. The dashboard is on a second port, which you keep to yourself or put behind your own sign-in.

## Features

- Change where a link goes. Its history shows who changed it and when, and lets you go back.
- Choose the code yourself, or get a random one. Random codes start at three characters.
- See clicks day by day, and by country, city and network once you add MaxMind's free location files. Lynx never stores a visitor's IP address.
- Sign in with your own OpenID Connect provider or with Cloudflare Access. People see their own links, and admins see all of them.
- Switch a link off when it should stop working, and on again later.
- Use the [JSON API](docs/api.md) for everything the dashboard does.
- Run one 5 MB image and PostgreSQL. A fresh server uses about 20 MB of memory.

## Getting started

You need Docker.

```bash
curl -O https://raw.githubusercontent.com/BTreeMap/Lynx/main/docker-compose.yml
docker compose up -d
```

Open `http://localhost:8080` and paste a link. Your short link is `http://localhost:3000/` followed by its code.

This first run has no sign-in, so the dashboard answers only on your own machine.

## Before you share links

Put these into a file named `.env` next to the compose file, then run `docker compose up -d` again.

```bash
REDIRECT_BASE_URL=https://go.example.com    # how your short links begin
REDIRECT_STATUS_CODE=307                    # browsers ask again on every visit
LYNX_SERVER_SECRET=<output of openssl rand -hex 32>

AUTH_MODE=oauth                             # or cloudflare
OAUTH_ISSUER_URL=https://auth.example.com/realms/lynx
OAUTH_CLIENT_ID=lynx
OAUTH_REDIRECT_URI=https://lynx.example.com/auth/callback
```

The status code decides what happens after you change a link. With the default, 308, a browser may remember the old destination for good, so people who followed the link before can miss the change. With 307 they always get the current one.

Lynx speaks plain HTTP. Put a reverse proxy or a tunnel with HTTPS in front of both ports, and let it reach port 3000 over HTTP/1.1. Run one Lynx per database: a second one would keep sending people to old destinations.

Once you have signed in, make yourself an admin:

```bash
docker compose exec lynx /lynx user list
docker compose exec lynx /lynx admin promote <user-id> oauth
```

The [operations guide](docs/operations.md) covers Cloudflare Access, clicks by place, the other commands and every setting.

## Backups and upgrades

Back up the PostgreSQL database. Everything Lynx knows is in it. The [operations guide](docs/operations.md#backup-and-recovery) has the commands.

To upgrade, run `docker compose pull` and `docker compose up -d`. Lynx updates its tables when it starts. The compose file runs `latest`, the newest version on the main branch and the one this page describes. To stay on a [release](https://github.com/BTreeMap/Lynx/releases), set `LYNX_IMAGE_TAG` in `.env` and follow the README of that release, because its settings may differ.

Clicks are written every few seconds. `docker stop` lets Lynx write the last ones; killing it loses them.

## Contributing

[AGENTS.md](AGENTS.md) has the build commands and the rules every change follows. [docs/performance.md](docs/performance.md) explains the design of the redirect path.

MIT licensed. Lynx has three siblings: [Serval](https://github.com/BTreeMap/Serval) serves text from stable URLs, [Eider](https://github.com/BTreeMap/Eider) keeps a list of your DuckDuckGo aliases, and [Nuthatch](https://github.com/BTreeMap/Nuthatch) is a server for the Bitwarden apps.
