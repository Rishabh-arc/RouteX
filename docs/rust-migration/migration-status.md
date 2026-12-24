# RouteX Rust migration status

## Branch

- Branch: `rust-migration`
- Base: `origin/main` at `66eff71` (unchanged)
- Latest Phase 1 feature commit: `487a7a9` (`add Rust engine protocol client and wire remote engine into control`)
- Phase 1 gate commit: adds the formatting/clippy fixes and this status document.

## Phase 1 implemented

Rust workspace under `rust/`, pinned to `1.100.1`:

- `routex-types`: JSON line, share, pin, place, and app-path models with Go parity fixtures.
- `routex-domain`: policy compilation, line decisions, usage history, limits, and places.
- `routex-store`: durable `settings.json` store with protected backup recovery, unknown-key preservation, and concurrency tests.
- `routex-protocol`: newline-framed engine protocol codec and RPC client, with 43 frames recorded from Go under `rust/fixtures/protocol/`.
- `routex-control`: control state machine and HTTP API, session-token gate, Origin check, CSP and `nosniff` headers, embedded unchanged UI, `RemoteEngine` behind the `Engine` trait, and the `routexd` dev binary.

The dev binary uses an in-process `DevEngine`. The real engine path uses `RemoteEngine` over the private engine protocol.

## Stubbed or not started

- `/api/installed-apps` returns an empty list. `/api/verify` returns an empty check list.
- The `routexd` dev binary uses `DevEngine`, not a live engine.
- The live Go engine vertical slice was not run. The engine needs administrator rights, Wintun, and the private IPC service. Protocol tests and a fake protocol server cover this path instead.
- Engine data path (flows, TCP/UDP forwarding, proxy, sniff, stack) and gVisor parity are not started.
- Windows platform integration (Wintun, WFP, ownership, workers) is not started. Linux/platform parity is not started.
- Lifecycle, Windows services, updates, desktop/WebView2 host, tray, and CLI are not started.

## How to run `routexd`

From the repository root:

```bash
cd rust
cargo run -p routex-control --bin routexd -- --port 47822 --dev-no-auth
```

Open the URL printed by the binary. `--dev-no-auth` is open auth for development only. It is rejected when `--service` is passed or `ROUTEX_SERVICE=1`.

Optional flags: `--settings <path>` selects the settings file. The default is a temp directory file.

## Phase 1 gate results

Run from the repository root with the pinned toolchain:

- `cargo fmt --check`: pass
- `cargo clippy --workspace --all-targets -- -D warnings`: pass
- `cargo test --workspace`: pass, 78 tests passed, 0 failed
- `node --test test/*.test.mjs`: 304 tests, 293 passed, 4 failed

The 4 Node failures are the same failures on `origin/main` (`66eff71`):
`server matches the frozen pre-refactor Node oracle`,
`recorded controller traces replay in the same input and completion order`,
`Windows engine configs, rules and update assets match the pre-seam outputs`,
and `rule files retain their exact pre-seam bytes, including capped lines and empty sets`.
`origin/main` has 293 Node tests with those same 4 failures. The extra 11 passing Node tests on this branch come from UI commits made before Task 1.

## Branch notes

This branch has 5 earlier UI/icon commits before Task 1 (`5be6ba8` through `a8588f9`). They change `ui/`, `test/ui-redesign.test.mjs`, `assets/routex.ico`, and Windows icon code. Tasks 1–8 and this gate change only `rust/`, `docs/`, `scripts/`, and `rust-toolchain.toml`.
