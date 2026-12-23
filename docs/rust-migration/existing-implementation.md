# RouteX Existing Implementation Inventory

Date: 2026-12-23
Branch: `rust-migration`
Base: `main` at `66eff71`

This document records the current implementation before the Rust migration. It is the reference ("spec") for the migration plan in `docs/superpowers/plans/2026-12-23-routex-rust-migration.md`.

## 1. Size and Languages

| Area | Location | Size |
|---|---|---|
| Go application code (no vendor/third_party) | `cmd/`, `internal/`, `helper/`, `tests/` | 1,501 `.go` files, about 95,700 lines, 482 test files in `internal/` and 85 in `tests/` |
| gVisor fork (patched TCP/IP stack) | `third_party/gvisor/` | 362 files, 7 patch files in `third_party/*.patch` |
| Go dependencies | `vendor/` | vendored modules listed in `go.mod` |
| Frontend (vanilla, CSP-safe) | `ui/index.html`, `ui/styles.css`, `ui/app.js`, `ui/favicon.svg` | 4,607 lines |
| Legacy Node service (behavior oracle) | `server.mjs`, `lib/*.mjs` | about 5,370 lines in `lib/` |
| Node tests and build/CI scripts | `test/`, `scripts/*.mjs`, `.github/ci/` | 161 `.mjs` files |
| Windows tray helper (C#) | `lib/tray.cs`, `lib/tray-main.cs` | 2 files |
| Linux BPF helper (C) | `internal/engine/linux/ownerbpf/` | C and headers |
| PowerShell build scripts | `scripts/*.ps1`, `launch.ps1`, `tray.ps1` | 29 files |
| Packaging | `packaging/RouteX.iss`, `packaging/linux/`, `packaging/versions.json` | Inno Setup, Linux packages |

Toolchain: Go 1.27.5 (pinned, downloaded by build script), Node.js >= 22, PowerShell 7, Inno Setup 7. Rust is not installed on the current machine yet.

## 2. Binaries (cmd/)

| Binary | Path | Role |
|---|---|---|
| `routex` | `cmd/routex/` | Control service host. Modes: `service` (Windows service / lifecycle), `worker` (platform worker). Also launcher product entry. |
| `routex-engine` | `cmd/routex-engine/` | Networking engine. Modes: `service`, `native-child`, `worker`, `version`, `run`, `cleanup`, `interfaces`, `firewall-state`, Wintun `RegistrarMode`, `heap-capture`. |
| `routex-desktop` | `cmd/routex-desktop/` | Desktop app and tray host (WebView2 host in `internal/desktop/host/`). Flags: `--background`, `--resume`, `--autostart`, `--version`. |
| `routexctl` | `cmd/routexctl/` | CLI for services, enrollment, recovery, signed updates (`lifecycle.Ctl`). |
| `routex-cleanup` | `cmd/routex-cleanup/` | Cleanup path. |
| `routex-worker` | `cmd/routex-worker/` | Windows platform worker. |
| `helper` | `helper/` | Platform helper module (network, meters, probes, WLAN, outside checks). |

## 3. Internal Packages (key responsibilities)

- `internal/engine`: data plane wiring. `Engine.Start/Apply/Stop`, TUN pumps, gVisor stack link (`engine/stack`), TCP forwarder (`engine/tcp`), UDP NAT (`engine/udp`), policy (`engine/policy`), flows table and accounting (`engine/flows`), proxy dialer (`engine/proxy`), TLS/QUIC sniffing (`engine/sniff`), probes (`engine/probe`), per-app limits (`engine/limit`), packet build (`engine/packet`), test proxy (`engine/testproxy`), Windows/Linux platform implementations (`engine/windows`, `engine/linux`), private engine protocol server (`engine/protocol`), supervisor transport (`engine/supervisor`), host integration (`engine/host`).
- `internal/engine/flows`: flow table, line selection, auto-balance, app limits, refusals, totals/retention, stats.
- `internal/engine/policy`: compile revisions, places, selectors.
- `internal/control`: Control state machine (`Core`), settings/journal persistence, line health/probe scheduling, app tracking, routing lifecycle, history/usage, places, limits, reconnect, update actions, HTTP API (`http.go`), local IPC session, revision handling.
- `internal/lifecycle`: Windows service and engine process lifecycle, engine IPC client (`Remote`), enrollment/tokens, desktop host lifecycle, native child, update apply/recovery, `Ctl` commands, store/migration.
- `internal/service`: service manager wrapper, events, trust, watchdog, power events, outcomes.
- `internal/localipc`: authenticated local endpoints for desktop/status channels.
- `internal/desktop`: desktop model, WebView2/UI host (`desktop/host`, `desktop/winui`), flyout, tray settings, notifier, single instance.
- `internal/platform`: Win32 wrappers (`windows`, `winapi`, `winchild`, `worker`) and Linux equivalents (`linux`, `outside`).
- `internal/wintun`: Wintun adapter, registrar, boundary/provenance capture, integrity checks.
- `internal/winhandle`, `internal/winlock`, `internal/wintrust`, `internal/winclock`, `internal/windowsundo`, `internal/winres`: Windows process, locking, signing, time, undo, resource helpers.
- `internal/lines`, `internal/apps`, `internal/settings`, `internal/apppath`, `internal/usage`, `internal/linehealth`, `internal/linecheck`, `internal/diagnostics`, `internal/updates`, `internal/sharedfile`, `internal/journal`, `internal/jsvalue`, `internal/faultpoint`, `internal/crashnet`, `internal/replayledger`, `internal/appinfo`, `internal/buildinfo`.

## 4. HTTP API (Control service, `internal/control/http.go`)

- Listens on `127.0.0.1` (preferred port 47821, else ephemeral) and serves the embedded UI: `/`, `/app.js`, `/styles.css`, `/favicon.svg` with CSP (`script-src 'self'`, `style-src 'self'`).
- Auth: pairing token (`/api/pair`, `/pair`, `/pair.js`, `/pair.css`), per-request token and peer checks.
- GET: `/api/ping`, `/api/state`, `/api/verify`, `/api/installed-apps`, `/api/history`, `/api/icon`, `/api/appinfo` (used by UI data).
- POST: `/api/routing`, `/api/routing/restart`, `/api/app-line`, `/api/app-places`, `/api/app-limit`, `/api/lines/add`, `/api/lines/remove`, `/api/lines/update`, `/api/lines/order`, `/api/reconnect`, `/api/update/check`, `/api/update/dismiss`, `/api/update/apply`, `/api/update/status-dismiss`, `/api/combine`, `/api/settings`, `/api/setup/cable-default`, `/api/setup/keep-both`, `/api/setup/undo`, `/api/quit`.
- Errors: 400 with `{error, field?}` for client errors, 500 with generic message.
- The legacy Node server (`lib/server-factory.mjs`) implements the same routes for the old UI and acts as a behavior oracle.
- UI uses only these routes plus `routex-window`/`routex-theme` WebView messages.

## 5. Engine Protocol (private IPC, `internal/engine/protocol`)

- Methods: `attach`, `start`, `apply`, `stop`, `closeFlows`, `ackTotals`, `setProxyCredentials`, `testProxy`, `testFault`, `renew`, `version`, `status`, `flows`, `totals`, `stats`, `predict`.
- Transport: private local channel/pipe with framing and credentials; supervisor transport in `internal/engine/supervisor`.
- Control engine boundary: `internal/control/engine` (`Policy`, `Revision`, `Snapshot`, engine interface over IPC).

## 6. Persistent State Files (under ProgramData/RouteX and user data dir)

`settings.json`, `control-journal.json`, `windows-undo.json`, `usage.json`, `usage-history.json`, `owner.json`, `proxy-secrets.json`, `engine-config.json`, `engine-journal.json`, `engine-state.json`, `outcome.json`, `lifecycle.json`, `migration-journal.json`, `migration-health.json`, `update-journal.json`, `service-config.json`, plus test-only files. Settings store supports backup/recovery (`internal/settings`).

## 7. Build and Test

- UI/API demos: `npm start` (Node server), `npm test` (`node --test test/*.test.mjs`).
- Go tests: `go test ./internal/... ./cmd/... ./tests/...` (Windows and Linux matrix in `.github/workflows/ci.yml`); engine packages use `-race`, timing and memory tests.
- Installer: `pwsh -NoProfile -File scripts/build-windows-installer.ps1 -Arch x64 -Version <ver> -AllowLocalCompilerInstall`, which downloads a pinned Go toolchain, Wintun, WebView2 loader, and Inno Setup, and writes `dist/RouteX-Setup-<ver>-<arch>.exe`.
- CI node gates: `node --test .github/ci/*.test.mjs`.
- Releases: unsigned manual installers published by API; signed auto-update needs `ROUTEX_RELEASE_SIGNING_KEY` (not configured).

## 8. Behaviour That Must Survive the Migration

1. Desktop UI layout, six tabs, themes, titlebar messaging, and CSP rules.
2. Routing lifecycle: start/apply/stop, revision journal, crash/backoff rules (five failures in ten minutes, adapter-loss free restarts), restart routing, quit.
3. Line management: add/probe/remove/update/order, Make main, combine modes (auto/manual) and shares, candidates, virtual/VPN lines, IPv6 selection.
4. Per-app behavior: pin to line, block/unblock, per-app limits (down/up), places (fallback lines), reconnect, app search/filters, Add app dialog.
5. Health and traffic: latency/ping probes, line state, 31-day traffic history, live rates.
6. Windows setup actions (cable default, keep both, undo) and diagnostics (verify, adapters, events, KV).
7. Settings: theme, autostart, minimize-to-tray, updates check/apply/dismiss, probe targets, quit.
8. Update flow, signed update verification, version metadata rules (`package.json`, `CHANGELOG.md`), installer layout.

## 9. Migration Risks and Constraints

- gVisor fork is Go-only and has 7 project patches (close, provenance, RTO recovery, SACK cache, retry limit, TLP recovery, window bound). Rust has no drop-in equivalent. Plan uses a Rust TCP/IP stack plus differential tests against recorded Go engine behavior; this is the largest risk.
- Windows kernel-adjacent surfaces (Wintun, WFP firewall, process ownership, service control, job objects, token integrity) need the `windows` crate and careful parity testing; most tests are Windows-only.
- Existing replay/golden suites encode exact JSON shapes and ordering. Rust types must serialize in the same shape (unknown fields preserved where the current code preserves them).
- Linux support (eBPF owner attribution, netlink, systemd units) is secondary to Windows but present in tests.
- Local machine has no Rust toolchain; plan installs one via rustup.
