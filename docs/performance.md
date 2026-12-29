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

A code the core does not hold is looked up in a Moka cache that all cores share (`CACHE_MAX_ENTRIES` links, no expiry). The core does this itself, without a task on another thread. On a Moka miss it hands the lookup to the main runtime, which owns the database pool. An active or deactivated link is then stored in the core's hot table. An unknown code is cached in Moka but not in the hot table, so a scan of random codes cannot push hot links out. Lynx never creates a code over 256 bytes and answers a longer one as unknown before asking Moka or the database, so the codes in a full cache of 500,000 entries take at most 128 MB.

When two codes hash to the same slot, the newer one takes it. The displaced link's pending clicks go to a list that the core hands over with its next flush.

`LinkCache` keeps a cache epoch. Every write that changes a link (deactivate, reactivate, update) removes it from Moka and then increments the epoch. A hot slot remembers the epoch read before its link was fetched and is used only while that epoch is current. So any change to any link empties every core's table, at the cost of one miss per link per core. The order of these two steps is essential: a lookup that sees the new epoch must already miss in Moka and read the new link.

A database read can finish just before a change and reach Moka just after it. To catch that, `LinkCache` also keeps 65,536 change counters, and every short code hashes to one of them. A change raises its code's counter before it removes the link from Moka. Each entry stores the value its counter had before the database was read, and a lookup refuses an entry that is older than the changes it must see. Links that share a counter reload once when one of them changes. With 20,000 cached links that is one extra reload for every three edits. Fewer counters would save memory but cost redirects: with 1,024 and as many links, twenty edits a second took a fifth of the throughput. The counters take 512 KB, and a redirect from a core's own table never touches them.

## What the redirect port accepts

`GET` and `HEAD` over HTTP/1.0 and 1.1, with keep-alive and pipelining. A request gets 431 if it has more than 64 headers, or if more than 16 KiB arrive before its headers end. Other methods get 405. A request with a body (`Transfer-Encoding`, or a `Content-Length` other than 0), an absolute-form target, a code that is not UTF-8, or bytes that are not HTTP get 400. Every refusal that could leave the connection out of step closes it. HTTP/2 is not spoken, so a reverse proxy must reach this port over HTTP/1.x.

## Clicks and visits

A click and, with `ANALYTICS_ENABLED=true`, the visit behind it take the same way (`tally.rs`):

1. The core. A click adds one to its slot. A visit is an event of the short code (shared with the cached link, not copied), the second, and the client address as `ANALYTICS_TRUSTED_PROXY_MODE` determines it, shortened first if `ANALYTICS_IP_ANONYMIZATION` is on. Every `ACTOR_FLUSH_INTERVAL_MS`, or sooner if it holds 4,096 visits, the core sends both lists to the main runtime. That is one message each, which never blocks.
2. The sums. One task looks up where each visit came from and adds clicks and visits to a map in memory. Link details, lists and analytics in the API add these sums to the stored ones, so they trail a redirect by about one flush interval.
3. The database. Every `CACHE_FLUSH_INTERVAL_SECS` for clicks and `ANALYTICS_FLUSH_INTERVAL_SECS` for visits, all sums are written as one batch. They count as waiting until the database has committed them. If it refuses, Lynx tries again every second.

A read takes the stored counts first and then the waiting sums. A batch that is committed between the two would be missing from both, so the read starts over when one was. For the moment between a commit and its confirmation a batch is in both, and an answer from that moment is too high by it.

A batch is written once. If the connection breaks during its commit, Lynx asks PostgreSQL what became of the transaction (`pg_xact_status`) before it does anything else.

A visit is looked up once in each MaxMind database. Reading the names out of a record costs several times as much as finding it, so the names of each record are kept after the first time; many networks share one record. GeoIP work never runs on a redirect core.

On SIGTERM or SIGINT the redirect server stops accepting, every core hands over what it counted, and everything is written before the process exits. A hard kill loses what is not yet in the database.

## Management API

The management port is an Axum application. It reads from the database through a pool of `DATABASE_MAX_CONNECTIONS` connections, and a read of one link refreshes that link in the Moka cache. None of it is on the redirect path.

A query waits for one round trip to the database. A pooled connection is tested first only if it was idle for a second or more, since only then can the database have gone away and come back unnoticed.

The dashboard's files are compressed when the image is built. A browser keeps those under `/assets/` for good, because their names contain a hash of their content, so opening the dashboard again transfers one small page and the data.

## Limits

- Each process keeps its own caches. A second process on the same database keeps serving a link after the first one changed it. The admin CLI is a separate process with the same limit.
- Idle connections are never timed out. Put the redirect port behind a proxy that times them out.
- A core does not take work from another core. Busy connections that share a core wait for each other while another core idles.
