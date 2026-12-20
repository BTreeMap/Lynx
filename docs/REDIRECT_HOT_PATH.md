# Redirect hot path

The redirect port answers one question: where does this code go? This file is the model of how `src/redirect/` answers it and how to measure a change.

## Design

The redirect server is shared-nothing. One task on the main runtime accepts connections and deals them round-robin to core threads, one per available CPU. A connection lives on its core until it closes. Each core runs a single-threaded Tokio runtime and owns:

- its connections, each with one read buffer and one write buffer that last as long as the connection;
- a hot table (`hot.rs`): 65,536 direct-mapped slots holding the links this core has served;
- the click counts and analytics events made on it since the last flush.

A redirect for a link the core holds:

1. `read` returns one or more requests.
2. `httparse` parses a request in place. `http.rs` checks the method and framing headers, strips the query and percent-decodes the code, borrowing unless the code had an escape.
3. The core loads the cache epoch, hashes the code and compares one slot.
4. The response is appended to the write buffer from fixed byte strings, the cached `Date` and the stored `Location` bytes.
5. The slot's click count is incremented. With analytics on, one event is pushed to the core's list.
6. After the last complete request in the read buffer, one `write` sends every response.

Per request this path takes no lock, writes no shared memory, allocates nothing, spawns no task and awaits nothing. Its only shared read is the cache epoch. The clock is read once per `read`, and the `Date` header is reformatted when the second changes.

Every `ACTOR_FLUSH_INTERVAL_MS` a core hands its click counts to the click actor (`CachedStorage::buffer_click_owned`) and its events to the analytics aggregator. Shutdown stops the accept task, lets every core hand over, joins the threads, then flushes the click actor and the aggregator.

## Misses and invalidation

A code the core does not hold is looked up through `CachedStorage::get_redirect` on the main runtime, which owns the database pool. That is the shared Moka cache with the database behind it. An active or deactivated link is then stored in the hot table. Unknown codes are not stored, so a scan of random codes cannot evict hot links; Moka caches the negative answer.

Two codes that hash to one slot take turns. The displaced link's pending clicks are handed over before the slot is reused.

`CachedStorage` keeps a cache epoch and bumps it after every invalidation. A hot slot records the epoch read before its link was fetched, and counts only while that epoch is current. Any link change therefore empties every core's table at the cost of one miss per link per core. Invalidate the shared cache first, then bump: a lookup that sees the new epoch must already see the new link.

## What the server accepts

`GET` and `HEAD`, HTTP/1.0 and 1.1, keep-alive and pipelining. The request head is at most 16 KiB and 64 headers; larger gets 431. Other methods get 405. A request with a body (`Transfer-Encoding`, or `Content-Length` other than 0), an absolute-form target, a code that is not UTF-8, or bytes that are not HTTP get 400. Every refusal that could leave the connection out of step closes it. HTTP/2 is not spoken; a reverse proxy must use HTTP/1.x to this port.

## Measuring

Measure what the server spends, not what a client sees. Three numbers, in this order:

1. User-space cost per redirect. `cargo bench --bench redirect_hot_path` times parsing, the table lookup, the response write and the whole sequence. This is what code in `src/redirect/` can change.
2. Server CPU per redirect under load: `utime + stime` from `/proc/<pid>/stat` before and after a run, divided by requests served. This adds the kernel's share, which dominates when each request is its own `read` and `write`.
3. Requests per second, last, because it depends on the load generator and the machine.

Rules:

- Compare two builds on one machine, runs interleaved (A, B, A, B), at least three each. Shared runners differ by up to 2x between runs of one build.
- The load generator must be cheaper than the server, or it is the thing being measured. A generic HTTP client is not.
- Run keep-alive with one request in flight, and pipelined with 16. The first shows the kernel floor, the second the server's own cost.
- Run with `ANALYTICS_ENABLED=true` and without.
- A claim that a change is faster needs the bench case and the interleaved runs. Add a dated file under `docs/benchmarks/`.

## Limits

- Idle connections are never timed out. Put the port behind a proxy that does.
- A core does not steal work. Connections that are busy at once on one core wait for each other while another core idles.
- The dashboard's click count trails a redirect by up to two flush intervals: core to actor, actor to its read view.
- With analytics on, each redirect keeps one event in memory until the analytics flush. Memory grows with redirects per flush interval.
