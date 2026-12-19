# NetPeak — Phase 1 audit and implementation strategy

Date: 2026-12-18
Source: `https://github.com/kekawia/net-switch` (cloned to `net-switch/`, commit `e757ccd`, tag `v1.2.0`)

## 1. Repository facts

| Item | Value |
| --- | --- |
| License | MIT, Copyright (c) 2026 kekawia |
| Latest release | v1.2.0 (2026-12-17), installed on this laptop |
| Language | Go 1.27.5 (vendored modules), UI is plain HTML/CSS/JS in `ui/` |
| Size | 1496 Go files (most are tests), ~9 MB in `internal/` |
| Maintainer | One maintainer (kekawia), 189 commits, 0 open issues |
| Legacy code | `server.mjs`, `lib/`, `helper/`, `tray.ps1` are Net Switch 0.3 (Node.js). Kept only as a test reference. 1.x does not use them. |
| Build | `scripts/build-windows-installer.ps1` downloads pinned Go 1.27.5, Wintun 0.14.1, WebView2 loader and Inno Setup 7.1.0 into `dist/cache`, checks SHA-256, builds 5 programs, makes an installer. |

## 2. Architecture of Net Switch 1.2.0

Five Go programs, two Windows services, one desktop process:

| Program | Role |
| --- | --- |
| `netswitch.exe` (`NetSwitch` service) | Control plane. Keeps settings, decides each app's line, watches line health, runs workers, serves the UI on `127.0.0.1:47821` with a per-session token, handles updates. Runs as LocalSystem with reduced privileges. |
| `netswitch-engine.exe` (`NetSwitchEngine` service) | Data plane. Owns the Wintun adapter, the gVisor network stack, the flow table, routes and WFP filters. Runs as LocalSystem. Stops itself if the control service is silent for 30 s. |
| `netswitch-worker.exe` | Short-lived helper started by the control service: reads adapters, speeds, Wi-Fi, connections, installed apps. |
| `netswitch-desktop.exe` | Tray icon and WebView2 window. Runs as the logged-in user, no admin rights. |
| `netswitchctl.exe` | Install, repair, uninstall, diagnostics report, update signing tools. Admin only when run by the user. |

### Data path (how per-app routing works)

1. Wintun creates a virtual adapter named `NetSwitch`. Windows routes the default traffic to it while routing is on.
2. The engine runs a gVisor TCP/IP stack (`third_party/gvisor`, patched) on that adapter.
3. For each new TCP connection or UDP flow, the engine finds the owning process:
   - TCP: `GetExtendedTcpTable` (owner PID, includes SYN_SENT).
   - UDP: `GetExtendedUdpTable` with module owner and socket creation time.
   - PID is mapped to the executable path and process start time.
4. `internal/engine/policy` compiles a routing snapshot (lines, app pins, places, blocked apps, limits, combine shares, IPv6 flag) and picks a line for the flow.
5. The engine opens a native Winsock socket bound to that line's interface and source address (`IP_UNICAST_IF` + bind). It never falls back to an unbound socket.
6. Traffic leaves directly through the chosen physical adapter. Nothing is relayed through a third-party server.
7. On stop or crash, a journal (`internal/journal`) restores routes, interface settings and WFP filters. Recovery runs before the Wintun DLL loads.

### What already works (verified in source and docs)

- **Per-app line choice** by executable path, stable across version folders (Discord, Steam, Store apps). Works before the app starts.
- **Places**: per-app rules by site name, IP, CIDR or port, sent to another line. Up to 50 per app, 200 total.
- **Block an app** from the internet (local network still reachable).
- **Per-app speed limits** (download/upload, min 10 KB/s).
- **Combine lines**: new connections of unpinned apps are spread across lines (Auto by free speed, or Manual shares). Per-flow only, not bonding. A single connection still uses one line.
- **Failover**: line is down when disconnected, no address or no default route for 2 checks, or 3 failed internet checks in a row. Back after 2 passes. Checks go to 1.1.1.1, 8.8.8.8, 9.9.9.9 every 15 s (5 s while in doubt). Apps move to the next working line; new connections return when the line recovers. Thresholds are constants in `internal/linehealth`.
- **Metered lines and data caps** (day/month).
- **Tray icon** with panel, line notifications, Start with Windows, dark/light/system theme.
- **Crash recovery, rollback, logging, problem report** with personal data redaction.
- **Signed updates** (ML-DSA-87 + ECDSA P-384).
- **VPN and proxy lines** (SOCKS5/HTTP) exist in the code.

### What is missing compared with your requirements

| Requirement | Status in 1.2.0 | Notes |
| --- | --- | --- |
| Gaming profiles (named, editable, auto-activate on game start/close) | Missing | Only per-app pins exist. A profile layer can sit in the control service and write the existing policy fields. No engine change needed. |
| Live diagnostics: average/max latency, jitter, packet loss, per-target monitoring | Missing | Only last check round-trip, line health and speeds exist. Needs a new measurement component. |
| DNS testing, DNS flush, DNS configuration | Missing | The engine sets DNS on its own TUN adapter only. No DNS test or flush tool. |
| Export/import configuration | Missing | Settings file exists (`%ProgramData%\Net Switch\settings.json`), no UI or API for export/import. |
| Configurable health thresholds and hysteresis | Missing | Constants in `internal/linehealth/health.go`. |
| Detect metric/routing conflicts, show actual route per app, show bypass | Partial | Line health reports "no default route". Per-app flow list exists. Bypass detection exists in the observer (`outside`). No conflict report or per-app actual-route view. |
| Per-app bandwidth limits | Present | Already in 1.2.0. |
| Start with Windows, tray, logs, notifications | Present | Already in 1.2.0. |

## 3. This laptop's current state (read-only check)

- OS: Windows 11 Home Single Language, build 10.0.26300.
- Net Switch 1.2.0 is **already installed** at `C:\Program Files\Net Switch\app-1.2.0`.
- Services `NetSwitch` and `NetSwitchEngine` are **Running**.
- Adapter `NetSwitch` (NetSwitch Tunnel) is **Up** — routing is probably on. Do not stop or restart it without asking.
- Adapters:
  - `Wi-Fi` — Realtek RTL8852BE, Up, 130 Mbps, ifIndex 14, default route via 192.168.1.254, interface metric 50. DNS: 208.67.222.220, 208.67.220.222, 192.168.1.254.
  - `Ethernet 2` — Remote NDIS (phone USB tethering), Up, ifIndex 6, default route via 10.254.255.123, interface metric 75. DNS: 8.8.8.8, 8.8.4.4.
  - `Ethernet` — Realtek PCIe GbE, Disconnected.
- Current shell is **not** administrator. Installing or changing services needs elevation.
- Toolchain: `pwsh` 7.7.1 and Node 24.22.3 are present. Go is not installed globally; the build script downloads the pinned Go into `net-switch/dist/cache`.

## 4. Risks and limits

1. **Engine complexity.** The engine has strict lifecycle, journal and WFP rules. Changing it risks breaking routing. Keep it untouched unless a feature truly needs it.
2. **Admin operations.** Installing a test build replaces the installed copy and restarts services. This can interrupt the internet for a moment. Ask before doing it.
3. **No bonding.** Two lines cannot make one connection faster. Combining spreads connections. Do not promise lower ping from combining.
4. **Wi-Fi driver and router.** Do not change driver, channel, router settings, TCP settings or DNS automatically. Any change needs a reason, a measurement and a way to undo.
5. **Single maintainer project.** Young code. Test on this laptop in small steps and keep the 1.2.0 installer for rollback.
6. **Unsigned installer.** SmartScreen warns. The installed 1.2.0 is already accepted on this PC.

## 5. Safe implementation strategy

### Working copy
- `net-switch/` is a separate clone. The original repo is untouched.
- Keep the MIT license and copyright notices. Add a `CHANGELOG.md` entry for each change.
- Keep the original 1.2.0 installer as a rollback file before installing any test build.

### Phase 2 — design decisions
- **Profiles** live in the control service as a new settings key (`profiles`) and a new API (`/api/profiles`). A profile stores: app pins, combine on/off and mode, blocked apps, limits, and optional auto-activate rules (executable names). Activation writes the same policy fields the UI already writes. No engine change.
- **Auto-activation** uses the existing app/process list from the control service (no new kernel component). When a game process starts, apply its profile; when it exits, restore the previous profile. Use a debounce so a short restart does not flip routes.
- **Diagnostics** run in a new control-side monitor (or worker) that measures per-line and per-target latency, jitter and loss with small ICMP/UDP probes bound to each line. It keeps a rolling window and exposes it in `/api/state` or a new `/api/diagnostics`. It does not change routes.
- **DNS tools** are explicit user actions only: test configured resolvers (timed queries, count failures), flush the resolver cache (`ipconfig /flushdns` equivalent via API), and show current per-adapter DNS. No automatic DNS change.
- **Export/import** reads and writes a versioned JSON file of settings (no secrets). Import validates and backs up first.
- **Health thresholds** become settings with the current constants as defaults. `linehealth` already takes inputs; pass the configured values.
- **Conflict and bypass view** reads existing adapter/route data and the existing outside-routing check; show it in the UI. No route changes.

### Phase 3 — prototype
1. Build unmodified 1.2.0 with the pinned toolchain as version `0.99.1` (no install yet). Confirm the build works on this PC.
2. Run the Go unit tests for the packages we will touch.
3. With your approval, install the test build and confirm routing still works on Wi-Fi and phone tethering.

### Phase 4 — features, in order
1. Profiles + auto-activation (highest value, no engine change).
2. Diagnostics dashboard (latency, jitter, loss, per-target).
3. DNS tools and flush.
4. Export/import, configurable health thresholds.
5. Conflict and bypass view.

### Phase 5 — testing
- Unit tests with the pinned Go for each changed package.
- Manual checks on this laptop: Wi-Fi only, tethering only, both up, unplug/replug, game start/stop, app routing, restart, forced kill.
- Measure before and after with the same tool: average, max, jitter, loss over several minutes. One ping test is not proof.

### Phase 6 — delivery
- x64 installer or portable build, source, build steps, config backup, troubleshooting, known limits.

## 6. Open decisions for you

1. May I install a test build over Net Switch 1.2.0 later (needs admin, briefly interrupts routing)? Until then I will only build and run unit tests.
2. Should NetPeak replace Net Switch (same services, same settings) or install side by side under a new name? Replacing is simpler and keeps the proven engine; side by side needs new service names and a second Wintun adapter.
