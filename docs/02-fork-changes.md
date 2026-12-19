# NetPeak fork — changes so far

Fork: `netpeak/` (branch `netpeak`, upstream remote points to the local `net-switch/` clone).
The original `net-switch/` copy and the installed Net Switch 1.2.0 are not changed.

## What changed in the fork

### Separate identity (safe beside Net Switch)
| Item | Net Switch | NetPeak fork |
| --- | --- | --- |
| Control service | `NetSwitch` | `NetPeak` |
| Engine service | `NetSwitchEngine` | `NetPeakEngine` |
| Virtual adapter | `NetSwitch` | `NetPeak` |
| Engine pipe | `...\NetSwitch\engine` | `...\NetPeak\engine` |
| Control pipes | `...\NetSwitch\...` | `...\NetPeak\...` |
| Data folder | `%ProgramData%\Net Switch` | `%ProgramData%\NetPeak` |
| Ownership folder | `%ProgramData%\Net Switch Engine Ownership` | `%ProgramData%\NetPeak Engine Ownership` |
| Task folder | `\Net Switch` | `\NetPeak` |
| Single-instance key | `NetSwitch-Desktop-<SID>` | `NetPeak-Desktop-<SID>` |
| Tray/WebView data | `%LOCALAPPDATA%\Net Switch` | `%LOCALAPPDATA%\NetPeak` |
| Installer AppId / folder | Net Switch | NetPeak (new AppId, `Program Files\NetPeak`) |

Executable file names stay `netswitch*.exe` inside the separate folder, so no reference or
test needs renaming. Building with the pinned toolchain still works.

### Routing proof (`/api/verify`)
- The engine now reports, for every routed flow: line, local source address on the
  physical adapter, destination, and protocol (TCP/UDP).
- `GET /api/verify` groups flows by app and maps the source address to the Windows
  adapter that owns it. Each app shows: assigned line, matched connections,
  mismatched connections, and connections that bypass routing.
- This proves which interface a socket really uses. A dropdown choice alone is not proof.

### Restart routing (`POST /api/routing/restart`)
- New action that stops routing and starts it again with the current settings.
- The new UI calls it after a line or app-line change, and has a "Restart routing" button.

### New UI (`ui/`)
- Simple dark screen: status, Turn on/off, Restart routing, connection cards, app list
  with a Wi-Fi/Phone selector, and a Verify panel.
- Removed from the window: places, speed limits, app blocking, metered/caps,
  combine controls, VPN/proxy lines, updates, setup tweaks, theme switch.
  The backend still has them, but the window no longer shows them.
- Uses the same safe token handshake (`netswitch-session`, `netswitch-ready`,
  `netswitch-refresh-token`) and no credentials in URLs.

### Tests
- `internal/control` and `internal/lifecycle` pass.
- Old UI-specific tests in `internal/lifecycle/offline_test.go` were replaced with a
  contract test for the new UI (token handshake, verify and restart calls).
- Tray/flyout tests updated for the NetPeak name.

## Build
- Pinned Go 1.27.5, Wintun 0.14.1, WebView2 loader 1.0.4314.35, Inno Setup 7.1.0.
- Baseline (unmodified) staging build passed as 0.99.1.
- Fork staging build passed as 0.99.3.
- Installer: `netpeak/dist/NetPeak-Setup-0.99.3-x64.exe` (unsigned, like upstream).

## What is not done yet
- No install and no network change has been made. The installed Net Switch 1.2.0 and
  your routes are untouched.
- The installer has not been run or tested yet.
- The routing proof has not yet been checked with PUBG, Valorant, Discord or any
  real game traffic.
- A side-by-side test install needs administrator permission. It will briefly create
  the `NetPeak` adapter and services.
- Proving PUBG, Valorant and Discord with real traffic needs those apps running.

## How to test routing for real
1. Start routing in NetPeak with the side-by-side build.
2. Start the game or Discord. Look at the Verify panel:
   - the app's row shows source addresses such as `192.168.1.x` (Wi-Fi) or `10.x.x.x`
     (phone tethering);
   - each line shows `via Wi-Fi` or `via Ethernet 2` and "matches" or "wrong";
   - a bypass count means a connection did not go through NetPeak.
3. Cross-check in Windows:
   ```powershell
   Get-NetTCPConnection -OwningProcess (Get-Process PUBG | Select -Expand Id) |
     Select RemoteAddress,LocalAddress,State
   Get-NetUDPEndpoint -OwningProcess (Get-Process VALORANT-Win64-Shipping | Select -Expand Id) |
     Select LocalAddress,LocalPort
   Get-NetIPAddress -AddressFamily IPv4 | Select InterfaceAlias,IPAddress
   ```
   The local address must belong to the adapter of the chosen line.
4. Measure before and after: average ping, max ping, jitter, packet loss over several
   minutes. One ping test is not proof.
