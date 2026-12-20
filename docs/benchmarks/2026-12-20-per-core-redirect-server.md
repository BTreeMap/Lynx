# Per-core redirect server

Machine: 2 vCPU x86_64 Linux sandbox, Rust 1.100.1, release profile, glibc, mimalloc v3.7.2. Load generator and server share the two cores. 200 links, 64 connections, 5 s per run, runs interleaved.

"Before" is the Axum and Hyper redirect router at commit 215cf37 with analytics off, its cheapest configuration. "After" is `src/redirect/` as introduced with this file.

## Server CPU per redirect

| Load | Before, analytics off | After, analytics on | After, analytics off |
|---|---|---|---|
| Keep-alive, 1 in flight | 12.5 to 13.2 µs | 5.3 to 5.5 µs | 5.0 to 5.1 µs |
| Pipelined, 16 in flight | 4.2 to 5.0 µs | 0.81 to 0.82 µs | 0.43 to 0.52 µs |

## Requests per second

| Load | Before, analytics off | After, analytics on | After, analytics off |
|---|---|---|---|
| Keep-alive, 1 in flight | 79k to 83k | 160k to 165k | 165k to 173k |
| Pipelined, 16 in flight | 23k | 929k to 932k | 1.07M to 1.17M |

The pipelined "before" figure is limited by a stall of about 40 ms per batch in the previous server, not by CPU.

## User-space cost (Divan, median)

| Case | Time |
|---|---|
| `count_click` | 1.4 ns |
| `write_response` | 7.6 ns |
| `find_hot_link` | 11.9 ns |
| `parse_lean_request` | 64.9 ns |
| `parse_proxied_request` | 193.5 ns |
| `whole_redirect_lean` | 92.9 ns |
| `whole_redirect_proxied` | 211.9 ns |

## Reading

One cached redirect costs 0.1 to 0.2 µs in user space. With one request per `read` and `write`, the remaining 5 µs is the kernel: two system calls and a wake-up per request. Parsing is now the largest user-space step, and it scales with the headers the client or CDN sends.

Resident memory with analytics on reached 98 to 389 MB in these runs, against 29 to 31 MB with it off. The aggregator keeps one event per redirect until its flush.
