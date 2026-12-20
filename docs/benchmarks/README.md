# Benchmark evidence

The cases are in [`benches/redirect_hot_path.rs`](../../benches/redirect_hot_path.rs). The method is in [`REDIRECT_HOT_PATH.md`](../REDIRECT_HOT_PATH.md). Dated files here record what was observed when a change was made.

```text
cargo bench --bench redirect_hot_path
```

| Case | Question |
|---|---|
| `parse_lean_request`, `parse_proxied_request` | What does reading a request cost, bare and with the headers a CDN adds? |
| `find_hot_link` | What does the per-core table lookup cost? |
| `count_click` | What does counting a click cost? |
| `write_response` | What does building the response cost? |
| `whole_redirect_lean`, `whole_redirect_proxied` | What does one cached redirect cost in user space? |

## Rules

- A snapshot records the commit, toolchain, machine and full result table. Results from different machines do not compare.
- Divan times user-space work on one thread. It says nothing about the kernel, the database or contention.
- Snapshots are append-only while the code they measured exists. Delete a snapshot with the code it measured.
