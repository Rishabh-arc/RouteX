# RouteX Rust Migration Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Migrate the RouteX backend, networking engine, and Windows host from Go to Rust on branch `rust-migration`, while keeping the existing vanilla frontend and every current behavior.

**Architecture:** Add a Rust workspace under `rust/` next to the existing Go/Node code. The Go binaries stay buildable and become the behavior oracle until each Rust crate reaches parity. The workspace is split by responsibility: `routex-types` (JSON models), `routex-domain` (lines, apps, policy, usage — pure logic), `routex-control` (state machine, HTTP API), `routex-protocol` (engine IPC codec), `routex-engine` (flows, TCP/UDP forwarding, proxy, sniff, stack via `smoltcp`), `routex-platform` (Windows: Wintun, WFP, services, workers; Linux equivalents), `routex-lifecycle` (services, updates, lifecycle), `routex-desktop` (WebView2 host), and small binaries mirroring `cmd/`: `routex`, `routex-engine`, `routex-desktop`, `routexctl`. Migration is vertical and testable in phases; this plan details Phase 0 and Phase 1. Later phases have their own plan files and must keep the same constraints.

**Tech Stack:** Rust stable (pinned by `rust-toolchain.toml`), `tokio`, `serde`/`serde_json`, `axum` or `hyper`, `clap`, `tracing`, `windows` crate, `smoltcp`, `rust-embed` or `include_dir`, `tempfile`, `proptest`. Tests: `cargo test` plus JSON parity fixtures produced from the existing Go/Node oracles.

**Spec:** `docs/rust-migration/existing-implementation.md` (system inventory and behavior contract).

## Global Constraints

- All work stays on branch `rust-migration`. Never commit, push, merge, or rewrite `main`. Do not delete the branch.
- Do not modify files on `main`. `origin/main` must remain at `66eff71` until the user says otherwise.
- Keep `ui/` behavior, DOM ids/classes used by `ui/app.js`, the `routex-window`/`routex-theme` messages, and the CSP (`script-src 'self'`, `style-src 'self'`) intact.
- API paths, request fields, response shapes, error shape `{error, field?}`, and persistence JSON keys stay compatible with the existing Go/Node implementations and UI.
- No silent feature removal and no fake buttons. Every migrated route must perform the real backend action or return the same error as today.
- Windows 10/11 x64 and ARM64 are the primary target; Linux code must keep compiling and its tests passing on Linux CI.
- No unnecessary dependencies. Prefer the standard library and one well-known crate per job.
- No `dist/` or build cache commits. Version stays `1.3.0` until the cutover phase.
- Commit messages must end with:
  ```
  🤖 Generated with Freebuff
  Co-Authored-By: Freebuff <noreply@freebuff.com>
  ```
- Existing Go/Node tests stay green on `rust-migration` during migration.

## Review Focus

- Corrupt or truncated `settings.json` / `control-journal.json`: expect recovery from the protected backup and no data loss; task 6 pins this with a fixture test.
- Unknown or newer JSON keys written by an older/newer RouteX: expect them to survive a load/save round trip unchanged; task 3 and task 6 test this.
- Concurrent API writes (for example `lines/order` racing `routing` or `settings`): expect serialized updates and no lost or half-applied change; task 6 tests two concurrent requests against one core.
- Duplicate line IDs, unknown line IDs in pins/orders, missing required fields, and wrong types: expect HTTP 400 with `{error}` and `field`, and no partial state change; task 7 and task 8 test these.
- Windows paths with non-ASCII characters, long paths, and case-only differences: expect lossless storage and case-insensitive comparison like `apppath`; task 3 tests these with fixtures.
- Missing or blocked UI assets and requests without a valid token: expect 404/401 and no embedded file leakage; task 8 tests the CSP headers and token gate.

---

## Phase Map

| Phase | Deliverable | Status |
|---|---|---|
| 0 | Rust workspace, pinned toolchain, parity fixture pipeline | Detailed below (Tasks 1–2) |
| 1 | Domain crates + settings store + Rust Control core/HTTP serving unchanged UI | Detailed below (Tasks 3–9) |
| 2 | Rust engine data path (flows, TCP/UDP, proxy, sniff, stack) with differential tests vs Go oracle | Separate plan `2026-12-23-routex-rust-engine.md` after Phase 1 |
| 3 | Windows/Linux platform integration (Wintun, WFP, ownership, worker IPC) | Separate plan |
| 4 | Lifecycle, services, updates, desktop/WebView2 host, tray, CLI | Separate plan |
| 5 | Cutover: installer, build scripts, CI, remove Go runtime from shipped build, release | Separate plan; only after explicit approval |

Each later plan repeats this header's constraints and must produce working, testable software by itself. Do not start Phase 2 before Phase 1 tests pass.

---

### Task 1: Rust workspace skeleton and pinned toolchain

**Files:**
- Create: `rust-toolchain.toml`
- Create: `rust/Cargo.toml`
- Create: `rust/crates/routex-types/Cargo.toml`, `rust/crates/routex-types/src/lib.rs`
- Create: `rust/crates/routex-control/Cargo.toml`, `rust/crates/routex-control/src/lib.rs`
- Create: `rust/.gitignore`
- Create: `scripts/rust-version.mjs`

**Interfaces:**
- Consumes: nothing.
- Produces: `cargo test --workspace` from `rust/` builds and runs; workspace member names `routex-types`, `routex-control` (plus later crates).

- [ ] **Step 1: Install the Rust toolchain**

Run:
```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain stable --profile minimal
source "$HOME/.cargo/env"
rustc --version && cargo --version
```
Expected: `rustc` and `cargo` report a stable version; record the exact version in `rust-toolchain.toml` as `channel = "<version>"`, edition `2024` in Cargo manifests.

- [ ] **Step 2: Create the workspace and first crates**

`rust/Cargo.toml` uses `[workspace] resolver = "2"`, members `crates/*`, and workspace package metadata (edition 2024, license MIT). `routex-types` and `routex-control` each export a placeholder `pub fn crate_ready() -> bool { true }`.

- [ ] **Step 3: Add a version check script and run the workspace tests**

Create `scripts/rust-version.mjs` that reads `rust-toolchain.toml` and exits non-zero if `channel` is empty or contains `nightly`. Run:
```bash
node scripts/rust-version.mjs
cd rust && cargo test --workspace
```
Expected: version script exits 0; all crates compile, 0 failed.

- [ ] **Step 4: Commit**

```bash
git add rust-toolchain.toml rust scripts/rust-version.mjs docs/rust-migration docs/superpowers/plans
git commit -m "add Rust workspace skeleton and migration inventory"
```

### Task 2: Parity fixture pipeline from the Go/Node oracles

**Files:**
- Create: `rust/fixtures/README.md`
- Create: `scripts/export-rust-fixtures.mjs` (orchestrates fixture generation)
- Create: `rust/crates/routex-types/tests/fixtures.rs`
- Fixtures generated: `rust/fixtures/lines/*.json`, `rust/fixtures/policy/*.json`, `rust/fixtures/usage/*.json`, `rust/fixtures/settings/*.json`

**Interfaces:**
- Consumes: existing Go behavior.
- Produces: JSON files with a shared envelope `{ "input": ..., "expected": ... }` per fixture; `fixtures.rs` helper `fn fixture(dir: &str, name: &str) -> serde_json::Value`.

- [ ] **Step 1: Define fixture envelopes**

Each fixture is one JSON file: `{"input": <request or state>, "expected": <Go output>}`. Add `rust/fixtures/README.md` with the source of each fixture and the Go commit (`66eff71`).

- [ ] **Step 2: Add a Go fixture generator program**

Create `rust/tools/gofixtures/main.go` in the main Go module. It imports `internal/lines`, `internal/apps`, `internal/engine/policy` (via thin exported wrappers if the package needs them; wrappers stay in `rust/tools/gofixtures/`), `internal/usage`, and `internal/settings`, runs the named cases, and writes the fixture files. The script `scripts/export-rust-fixtures.mjs` runs `go run ./rust/tools/gofixtures` with the pinned Go binary (`dist/cache/go-1.27.5/go/bin/go.exe` or `go` from PATH) and checks the files exist.

- [ ] **Step 3: Seed fixtures from real behavior**

At minimum: 3 line-normalization cases (empty, legacy keys, malformed entries), 3 policy compile cases (single line, two lines auto shares, app pins + places + blocked + limits), 3 usage/history cases (fractional day, retention boundary, auto weights with two lines), 3 settings cases (valid file, unknown key, truncated file with backup). Each case must be produced by running existing Go code, not hand-written.

- [ ] **Step 4: Add the Rust fixture loader test**

`routex_types::fixture` module reads a fixture file and parses both fields. Test enumerates every file in `rust/fixtures/` and asserts valid JSON with both keys.

Run:
```bash
node scripts/export-rust-fixtures.mjs
cd rust && cargo test -p routex-types --test fixtures
```
Expected: fixtures regenerated, test passes.

- [ ] **Step 5: Commit**

```bash
git add rust/fixtures rust/tools scripts/export-rust-fixtures.mjs rust/crates/routex-types
git commit -m "add Go-oracle parity fixtures for Rust domain tests"
```

### Task 3: Core types, line normalization, and app pins

**Files:**
- Create: `rust/crates/routex-types/src/lib.rs`
- Create: `rust/crates/routex-types/src/lines.rs`
- Create: `rust/crates/routex-types/src/apps.rs`
- Create: `rust/crates/routex-types/src/shares.rs`
- Create: `rust/crates/routex-types/src/apppath.rs`
- Test: `rust/crates/routex-types/tests/lines_parity.rs`, `tests/apppath.rs`

**Interfaces:**
- Consumes: task 2 fixture helper.
- Produces:
  - `pub struct Line { pub id: String, pub alias: String, pub label: String, pub weight: f64, pub metered: bool, pub strict: bool, pub cap: Option<f64>, pub vpn: bool, pub proxy: Option<Proxy>, pub addresses: Vec<String>, pub extra: serde_json::Map<String, Value> }`
  - `pub fn normalize_lines(value: Option<&Value>) -> Vec<Line>`
  - `pub fn migrate_settings(values: &mut Map<String, Value>, new_id: impl FnMut() -> String) -> Option<Migration>`
  - `pub struct Pin { pub path: String, pub line_id: String }`, `pub fn normalize_pins(value: Option<&Value>, line_ids: &HashSet<String>) -> Vec<Pin>`
  - `pub fn shares_from_weights(lines: &[Line], weights: &Map<String, Value>) -> Vec<Share>`
  - `pub fn same_app_path(a: &str, b: &str) -> bool` (case-insensitive on Windows, separator-normalized like `internal/apppath`)

- [ ] **Step 1: Write failing parity tests**

For every `rust/fixtures/lines/*.json`, normalize `input` and assert equality with `expected`. Add cases for non-ASCII path, long path (>260 chars), and case-only difference to `tests/apppath.rs` with explicit expected values copied from existing `internal/apppath` tests.

- [ ] **Step 2: Run to confirm failure**

Run: `cd rust && cargo test -p routex-types --test lines_parity --test apppath`
Expected: compile failure or assertion failure because functions are missing.

- [ ] **Step 3: Implement types and functions**

Use `serde_json::Value` maps with `#[serde(flatten)] extra` so unknown keys survive. Read `internal/lines/lines.go`, `internal/lines/shares_json.go`, `internal/apps/apps.go`, `internal/apps/pins.go`, `internal/apppath` to match semantics exactly (defaults, clamping, alias generation, legacy keys `lines.LegacyKeys`).

- [ ] **Step 4: Run tests**

Run: `cd rust && cargo test -p routex-types`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add rust/crates/routex-types
git commit -m "port line, share, pin and app-path models to Rust"
```

### Task 4: Policy compile and usage/history domain

**Files:**
- Create: `rust/crates/routex-domain/Cargo.toml`, `src/lib.rs`, `src/policy.rs`, `src/usage.rs`, `src/limits.rs`, `src/places.rs`
- Test: `tests/policy_parity.rs`, `tests/usage_parity.rs`

**Interfaces:**
- Consumes: `routex-types`, fixtures.
- Produces:
  - `pub struct Policy { lines, app_lines, places, blocked_apps, limits, combine, auto_balance, shares, blocked, lanes, ipv6 }` serializing with identical JSON keys to `internal/control/engine.Policy` (`lines`, `appLines`, `places` omitted when empty, `blockedApps` omitted when empty, `limits` omitted when empty, `combine`, `autoBalance` omitted when false, `shares`, `blocked`, `lanes`, `ipv6`).
  - `pub fn compile(revision: &Revision) -> Result<Compiled, DomainError>`
  - `pub fn auto_weights(lines: &[Line]) -> BTreeMap<String, f64>` and history retention functions matching `internal/usage`.

- [ ] **Step 1: Write failing parity tests** using `rust/fixtures/policy/*.json` and `rust/fixtures/usage/*.json`; assert compiled output AND error messages/fields for invalid revisions.
- [ ] **Step 2: Run to confirm failure**: `cd rust && cargo test -p routex-domain` fails.
- [ ] **Step 3: Implement** by porting `internal/engine/policy`, `internal/engine/flows` selection rules used by compilation, `internal/usage` (auto weights, history calendar/retention), and `internal/control` limit/places validation. Use `BTreeMap` where Go maps are marshaled deterministically or where fixture order requires it.
- [ ] **Step 4: Run tests**: `cd rust && cargo test -p routex-domain` PASS.
- [ ] **Step 5: Commit**: `git add rust/crates/routex-domain && git commit -m "port policy compilation and usage history to Rust"`

### Task 5: Settings and journal store with backup recovery

**Files:**
- Create: `rust/crates/routex-store/Cargo.toml`, `src/lib.rs`, `src/atomic.rs`, `src/backup.rs`
- Test: `tests/settings_parity.rs`

**Interfaces:**
- Consumes: fixtures `settings/*.json`.
- Produces: `pub struct Store` with `open(path, options) -> Result<Loaded, StoreError>`, `values() -> &Map<String, Value>`, `update(changes: &Map<String, Value>) -> Result<Map<String, Value>, StoreError>`, `raw_values()`, and delete sentinel `Settings::Delete` (serialized as `{"$delete": true}` internally, never written). Behavior mirrors `internal/settings`: atomic replace, synced parent directory, backup on load failure, `Recovery { used_backup, reason }`.

- [ ] **Step 1: Write failing tests** for valid load, unknown-key preservation, truncated file falls back to backup (recovery flags set), failed write leaves the old file intact, and unrelated concurrent readers see old or new complete content.
- [ ] **Step 2: Run to confirm failure**: `cd rust && cargo test -p routex-store` fails.
- [ ] **Step 3: Implement** using `tempfile` in the same directory, `File::sync_all`, then `rename`; on Windows use `ReplaceFileW` or remove+rename fallback carefully. Match `internal/settings/settings.go` backup naming.
- [ ] **Step 4: Run tests**: `cd rust && cargo test -p routex-store` PASS.
- [ ] **Step 5: Commit**: `git add rust/crates/routex-store && git commit -m "port durable settings store with backup recovery to Rust"`

### Task 6: Control core state machine (engine boundary mocked)

**Files:**
- Create: `rust/crates/routex-control/src/core.rs`, `src/actions.rs`, `src/state.rs`, `src/error.rs`, `src/health.rs`, `src/history.rs`
- Test: `rust/crates/routex-control/tests/actions.rs`, `tests/concurrency.rs`

**Interfaces:**
- Consumes: `routex-types`, `routex-domain`, `routex-store`.
- Produces:
  - `pub trait Engine: Send + Sync` with `snapshot()`, `attach()`, `start(revision)`, `apply(revision)`, `stop()`, `fail(msg)`, `restart()` and the snapshot/policy fields used by `/api/state`.
  - `pub struct Core`; `pub fn new(options: Options) -> Result<Core, ControlError>`; `pub async fn action(&self, method: &str, path: &str, body: Map<String, Value>) -> Result<Value, ClientError>`.
  - `ClientError { message: String, field: Option<String> }` maps to 400; any other error maps to 500 generic.
  - Supported actions in Phase 1: `GET /api/ping`, `GET /api/state`, `GET /api/history`, `POST /api/routing`, `POST /api/routing/restart`, `POST /api/app-line`, `POST /api/app-places`, `POST /api/app-limit`, `POST /api/lines/add|remove|update|order`, `POST /api/combine`, `POST /api/settings`, `POST /api/reconnect`, `POST /api/setup/*`, `POST /api/update/check|dismiss`, `POST /api/update/apply`, `POST /api/update/status-dismiss`, `POST /api/quit`. Unsupported platform-only actions return the same "not available" error as Go when their platform dependency is absent.
  - A `FakeEngine` test double records calls (`start`, `apply`, `stop`) so tests assert real engine calls, not just JSON replies.

- [ ] **Step 1: Write failing action tests**

Table-driven tests: for each request, set up settings state, call `action`, assert reply JSON equals expected shape and FakeEngine recorded the exact call. Include: toggling routing starts engine once; line add then remove persists and updates policy; app-line with unknown line ID returns `ClientError` with `field: "line"` and leaves state unchanged; combine manual weights must sum to 100 (or current validation); app limit zero/off semantics; concurrent `lines/order` and `settings` calls both survive.

- [ ] **Step 2: Run to confirm failure**: `cd rust && cargo test -p routex-control` fails.
- [ ] **Step 3: Implement** by porting `internal/control/core.go` + `actions.go` slices for these actions, keeping locking around every mutation (`tokio::sync::Mutex` or `std::sync::Mutex` held without await; use a single mutation mutex like Go's `saveMu`/`applyMu` ordering). Keep `state` output keys identical by comparing against a recorded `/api/state` JSON from the Go service or Node server fixture.
- [ ] **Step 4: Run tests**: `cd rust && cargo test -p routex-control` PASS.
- [ ] **Step 5: Commit**: `git add rust/crates/routex-control && git commit -m "port control core actions and state machine to Rust"`

### Task 7: HTTP server with embedded UI and CSP

**Files:**
- Create: `rust/crates/routex-control/src/http.rs`, `src/auth.rs`
- Create: `rust/crates/routex-control/src/bin/routexd.rs` (dev binary)
- Test: `rust/crates/routex-control/tests/http.rs`

**Interfaces:**
- Consumes: `Core::action`.
- Produces: `pub fn router(core: Arc<Core>, assets: Assets, auth: Auth) -> axum::Router`; static asset map for `/`, `/app.js`, `/styles.css`, `/favicon.svg`; CSP header `default-src 'self'; img-src 'self' data:; style-src 'self'; script-src 'self'; connect-src 'self'; frame-ancestors 'none'`; `Cache-Control: no-cache`; `X-Content-Type-Options: nosniff`; token gate matching `internal/control/http.go` (401/403 for missing/invalid token on `/api/*` except `/api/ping` and `/api/pair`; same pairing flow later in lifecycle task).

- [ ] **Step 1: Write failing HTTP tests** using `tower::ServiceExt::oneshot` or a bound ephemeral port: GET `/` returns embedded HTML with CSP; GET `/api/state` requires token; valid token returns JSON; unknown `/api/nope` returns 404; POST `/api/lines/add` with error returns 400 `{error, field}`; path traversal `/../Cargo.toml` returns 404; response for `/api/icon` behaves as Go (placeholder until icon work).
- [ ] **Step 2: Run to confirm failure**: `cd rust && cargo test -p routex-control --test http` fails.
- [ ] **Step 3: Implement** HTTP layer, embed `../../ui/*` read-only via `include_str!`/`include_bytes!` relative path (do not copy UI). Match Go's `Cache-Control` and content types.
- [ ] **Step 4: Run tests and start the dev binary**

Run:
```bash
cd rust && cargo test -p routex-control --test http
cargo run -p routex-control --bin routexd -- --port 47822 --dev-no-auth
```
The `--dev-no-auth` flag must be rejected when the binary runs as an installed service. Open `http://127.0.0.1:47822/` in a browser or check with `curl -i`; expected: UI loads and uses `/api/state` from Rust. Stop the server after the check.

- [ ] **Step 5: Commit**: `git add rust/crates/routex-control && git commit -m "serve existing RouteX UI from Rust control HTTP server"`

### Task 8: Engine protocol client and vertical slice against the existing Go engine

**Files:**
- Create: `rust/crates/routex-protocol/Cargo.toml`, `src/lib.rs`, `src/codec.rs`, `src/client.rs`
- Modify: `rust/crates/routex-control/src/core.rs` (wire `RemoteEngine` behind `Engine` trait)
- Test: `rust/crates/routex-protocol/tests/codec.rs`, `rust/crates/routex-control/tests/engine_remote.rs`

**Interfaces:**
- Consumes: `internal/engine/protocol` methods and framing, `internal/lifecycle` `Remote`; existing Go `routex-engine` binary.
- Produces: `pub struct RemoteEngine` implementing `Engine` over the private IPC transport; `pub fn decode_request(bytes: &[u8]) -> Result<Request>`; `pub fn encode_reply(...)`. Methods: `attach`, `start`, `apply`, `stop`, `closeFlows`, `ackTotals`, `setProxyCredentials`, `testProxy`, `testFault`, `renew`, `version`, `status`, `flows`, `totals`, `stats`, `predict`.

- [ ] **Step 1: Record protocol fixtures** from Go tests: request/response byte frames for each method, including chunked/large replies and error replies. Save under `rust/fixtures/protocol/`.
- [ ] **Step 2: Write failing codec tests** that decode every fixture, assert method+params, encode replies and compare bytes for canonical frames (allow whitespace-insensitive JSON where Go uses `encoding/json` map order differences).
- [ ] **Step 3: Implement codec and remote client** using the same framing and credential handshake as `internal/engine/protocol/transport.go` and `server.go`. Do not invent a new protocol in this phase.
- [ ] **Step 4: Run a manual vertical slice** on Windows with the existing Go engine in a test state dir if available; if the engine needs admin/Wintun, cover it with the protocol tests and the `FakeEngine` path, and record the limitation in the plan status. Run `cd rust && cargo test -p routex-protocol -p routex-control` PASS.
- [ ] **Step 5: Commit**: `git add rust/crates/routex-protocol rust/crates/routex-control && git commit -m "add Rust engine protocol client and wire remote engine into control"`

### Task 9: Phase 1 gate, docs, and branch verification

**Files:**
- Modify: `docs/rust-migration/migration-status.md` (create)
- Test: full workspace + existing gates.

- [ ] **Step 1: Run all Phase 1 checks**

```bash
cd rust && cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
cd .. && node --test test/*.test.mjs
```
Expected: Rust tests pass; existing Node tests pass with the same known baseline as `main` (record any pre-existing failures with their names).

- [ ] **Step 2: Update status doc** with: branch name, latest commit, what is implemented, what is stubbed, how to run `routexd` dev binary, test counts and known gaps (gVisor parity not started, Windows platform not started).

- [ ] **Step 3: Verify branch safety**

```bash
git branch --show-current          # must print rust-migration
git log --oneline origin/main -1   # must still be 66eff71
git diff --stat origin/main..HEAD  # only rust/, docs/, scripts/ changes
git push -u origin rust-migration  # new branch only; never main
```

- [ ] **Step 4: Commit** status doc and push `rust-migration`; never push to `main`.
