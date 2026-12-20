# RouteX

RouteX is a Windows connection manager that gives you control over how your applications use the internet. Choose which connection each app uses, combine multiple connections to share traffic, and keep your connection stable with automatic failover.

## Features

- **Per-app line selection.** Send each app through a specific connection, such as Ethernet, Wi-Fi, a USB adapter, or a USB-tethered phone. Pinned apps use only the connection you choose for all of their traffic.
- **Combine connections.** Share new connections across multiple lines. Auto mode follows each line's measured speed and prefers the lower-latency line while idle, then spreads load when a line is busy.
- **Automatic failover.** If a line drops or stops reaching the internet, its apps move to the next healthy line in your configured order.
- **Clear routing proof.** The built-in Test panel shows the local address and adapter behind open connections, so you can confirm where traffic is going.
- **Line health monitoring.** Live latency, state, and speed are shown for each connection.
- **Safe defaults.** RouteX does not change Windows network settings on its own and does not send telemetry.

## Requirements

- Windows 10 or Windows 11 (x64 or ARM64)
- Microsoft Edge WebView2 for the desktop window (included with Windows 11 and most Windows 10 systems)
- Administrator permission once, to install the RouteX services and virtual network adapter

## Install and run

Download the latest installer from [GitHub Releases](https://github.com/Rishabh-arc/RouteX/releases) and run `RouteX-Setup-<version>-x64.exe` (or the ARM64 installer on Windows 11 ARM64). To build the installer from source, see below.

After installation:

1. Open **RouteX** from the Start menu.
2. Add your other connections with **Add a line**.
3. Turn routing on.
4. Choose a line for each app in the app list, or use **Combine** to share traffic across lines.

Closing the window keeps routing active in the system tray. Use **Quit** from the tray menu to stop routing and exit.

## Build from source

Requirements: Git, PowerShell 7 (`pwsh`), and Node.js 22 or newer.

```powershell
pwsh -NoProfile -File scripts/build-windows-installer.ps1 -Arch x64 -Version 1.0.0 -AllowLocalCompilerInstall
```

The build downloads the pinned Go toolchain, Wintun driver, WebView2 loader, and Inno Setup compiler, verifies their hashes, and writes the installer to `dist\RouteX-Setup-1.0.0-x64.exe`.

For development tests:

```powershell
$go = "dist\cache\go-1.27.5\go\bin\go.exe"
& $go test ./internal/engine/policy ./internal/engine/flows ./internal/control
```

## How it works

RouteX uses a custom routing engine written in Go with the [gVisor](https://gvisor.dev) network stack and the [Wintun](https://www.wintun.net) virtual network adapter. A Windows service keeps rules and settings up to date, while the desktop window communicates with it over a local authenticated connection on `127.0.0.1`. Traffic goes directly through your own connections; RouteX does not relay traffic through a remote server.

See [SECURITY.md](SECURITY.md) for details about services, permissions, and network requests.

## Privacy

RouteX has no telemetry and does not collect personal data. Line health checks connect to public DNS or web endpoints only to test whether a connection is working.

## License

RouteX is released under the [MIT License](LICENSE). Third-party components and licenses are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
