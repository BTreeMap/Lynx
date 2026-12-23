# Lynx performance

Lynx is designed so that a cached redirect costs little more than its system calls. On a virtual machine with 2 vCPUs and 64 keep-alive connections, a redirect takes 5.0 to 5.5 µs of server CPU, of which 0.1 to 0.2 µs is user space ([record](benchmarks/2026-12-20-per-core-redirect-server.md)). This document describes the redirect server, the caches, and the paths that carry clicks and analytics to the database. [measurement.md](measurement.md) describes how to measure a change.

## Redirect server

The redirect port has an HTTP server of its own, `src/redirect/`. It is shared-nothing: one task on the main runtime accepts connections and deals them round-robin to core threads, one per available CPU, and a connection stays on its core until it closes. Each core runs a single-threaded Tokio runtime and owns:

- its connections, each with one read buffer and one write buffer that last as long as the connection;
- a hot table (`hot.rs`) of 65,536 direct-mapped slots holding the links this core has served;
- the click counts and analytics events made on it since its last flush.

A redirect for a link the core holds goes through these steps:

1. `read` returns one or more requests.
2. `httparse` parses a request in place. `http.rs` checks the method and framing headers, drops the query and percent-decodes the code. The code is borrowed from the read buffer unless it contained an escape.
3. The core loads the cache epoch, hashes the code and compares one slot.
4. The response is appended to the write buffer from fixed byte strings, the cached `Date` value and the stored `Location` bytes.
5. The slot's click count goes up by one. With analytics on, one event is appended to the core's list.
6. After the last complete request in the read buffer, one `write` sends every response.

On this path a redirect takes no lock, writes no shared memory, allocates nothing, spawns no task and awaits nothing. Its only shared read is the cache epoch. The clock is read once per `read`, and the `Date` header is reformatted only when the second changes.

## Misses and invalidation

A code the core does not hold is looked up with `LinkCache::redirect` on the main runtime, which owns the database pool. That lookup goes to a Moka cache shared by all cores (`CACHE_MAX_ENTRIES` links, no expiry), and to the database on a Moka miss. An active or deactivated link is then stored in the core's hot table. An unknown code is cached in Moka but not in the hot table, so a scan of random codes cannot push hot links out. Lynx never creates a code over 256 bytes and answers a longer one as unknown before asking Moka or the database, so the codes in a full cache of 500,000 entries take at most 128 MB.

When two codes hash to the same slot, the newer one takes it. The displaced link's pending clicks are handed to the click counter first.

`LinkCache` keeps a cache epoch. Every write that changes a link (deactivate, reactivate, update) removes it from Moka and then increments the epoch. A hot slot remembers the epoch read before its link was fetched and is used only while that epoch is current. So any change to any link empties every core's table, at the cost of one miss per link per core. The order of these two steps is essential: a lookup that sees the new epoch must already miss in Moka and read the new link.

A database read can finish just before a change and reach Moka just after it. To catch that, `LinkCache` also keeps 65,536 change counters, and every short code hashes to one of them. A change raises its code's counter before it removes the link from Moka. Each entry stores the value its counter had before the database was read, and a lookup refuses an entry that is older than the changes it must see. Links that share a counter reload once when one of them changes. With 20,000 cached links that is one extra reload for every three edits. Fewer counters would save memory but cost redirects: with 1,024 and as many links, twenty edits a second took a fifth of the throughput. The counters take 512 KB, and a redirect from a core's own table never touches them.

## What the redirect port accepts

`GET` and `HEAD` over HTTP/1.0 and 1.1, with keep-alive and pipelining. A request gets 431 if it has more than 64 headers, or if more than 16 KiB arrive before its headers end. Other methods get 405. A request with a body (`Transfer-Encoding`, or a `Content-Length` other than 0), an absolute-form target, a code that is not UTF-8, or bytes that are not HTTP get 400. Every refusal that could leave the connection out of step closes it. HTTP/2 is not spoken, so a reverse proxy must reach this port over HTTP/1.x.

## Clicks

A click passes through four stages:

1. The core's hot slot. Every `ACTOR_FLUSH_INTERVAL_MS`, and when a slot is reused or the server stops, the core sends each link's count to the click counter (`cache/clicks.rs`) with a non-blocking `try_send`.
2. The counter's own map. If its queue (`ACTOR_BUFFER_SIZE` messages) is full, the count is added straight to the next stage instead, so a burst never blocks a core and never drops a click.
3. A shared `DashMap`, which the counter fills from its map every `ACTOR_FLUSH_INTERVAL_MS`. Link details and lists in the API add these pending counts to the stored ones, so the dashboard trails a redirect by at most two flush intervals.
4. The database. Every `CACHE_FLUSH_INTERVAL_SECS` the counter takes the pending counts and writes them as one batch in a background task. A failed batch is added back and retried at the next interval.

On SIGTERM or SIGINT the redirect server stops accepting, every core hands over its counts, and the counter writes everything before the process exits. A hard kill loses the clicks that are not yet in the database. The external test suite checks exact click totals across a restart.

## Analytics

With `ANALYTICS_ENABLED=true`, each redirect also records an event: the short code (shared with the cached link, not copied), the second, and the client address as `ANALYTICS_TRUSTED_PROXY_MODE` determines it. The address is shortened first if `ANALYTICS_IP_ANONYMIZATION` is on. Events gather on the core and go to the analytics aggregator with the click counts, or sooner if a core holds 4,096.

The aggregator has the same shape as the click counter: a queue of 100,000 events into a single-threaded map, with a shared `DashMap` that takes the overflow and receives the map's contents every 100 ms. Every `ANALYTICS_FLUSH_INTERVAL_SECS` a flush task drains that buffer, looks up each address in the GeoIP databases if they are configured, counts events by link, hour, country, region, city, ASN and IP version, and writes the counts in one upsert. GeoIP work never runs on a redirect. Shutdown flushes analytics before click storage.

Events wait in memory until that flush, one per redirect. At high redirect rates with a long flush interval this is the largest use of memory.

## Management API

The management port is an Axum application. It reads from the database through a pool of `DATABASE_MAX_CONNECTIONS` connections, and a read of one link refreshes that link in the Moka cache. None of it is on the redirect path.

## Limits

- Each process keeps its own caches. A second process on the same database keeps serving a link after the first one changed it. The admin CLI is a separate process with the same limit.
- Idle connections are never timed out. Put the redirect port behind a proxy that times them out.
- A core does not take work from another core. Busy connections that share a core wait for each other while another core idles.
