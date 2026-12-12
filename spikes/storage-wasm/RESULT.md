# Storage spike

Use Diesel 2.4.1 with diesel_migrations 2.4.0. All five checks passed on Rust 1.97.0.

| Check | Result | Evidence |
| --- | --- | --- |
| P1 | PASS | Native Diesel ran the embedded migration, exact numeric round trip, JSON check, deferred foreign key, FTS5 search and clock check. |
| P2 | PASS | rusqlite 0.40.2 opened a database in the same binary. Both libraries share libsqlite3-sys 0.38.2. |
| P3 | PASS | The same Diesel checks passed in Chrome for Testing 159.0.8154.6. |
| P4 | PASS | rusqlite opened a database in the same WebAssembly binary. Both libraries share sqlite-wasm-rs 0.5.5. |
| P5 | PASS | The named database held 0 rows before the first insert and 1 before the next insert after a page reload. |

F1–F5 were not run because the primary stack passed.

## Reproduce

Run from this directory with Rust 1.97.0, the wasm32-unknown-unknown target and wasm-bindgen-test-runner 0.2.130. If multiple runners are installed, set the runner variable to the full path of version 0.2.130.

```sh
cargo test --test native
cargo tree -i libsqlite3-sys
cargo tree --target wasm32-unknown-unknown -i sqlite-wasm-rs
NO_HEADLESS=1 CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=wasm-bindgen-test-runner \
  cargo test --target wasm32-unknown-unknown --test web -- --nocapture
```

The native suite passed 2 of 2. The initial in-memory browser suite passed 2 of 2.

For the final browser suite, open the runner URL in a fresh browser context. Wait for all three tests to finish and reload the same tab once. Playwright 1.65.1 drove Chrome for Testing with `page.reload()` at the same origin. All 3 tests passed on each load. The in-memory control failed on reload with 0 rows when 1 was expected.

The page used `sqlite-wasm-vfs` 0.2.0 with IndexedDB (`relaxed-idb`) and no worker. SQLite opened `storage-spike.db` with `synchronous=OFF` as required by this backend. The test waited for the write queue before reloading. This demonstrates persistence across a normal reload. Crash durability remains untested.
