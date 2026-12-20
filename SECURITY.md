# Security

RouteX changes how your PC routes traffic and runs part of itself as a
system service, so security reports are taken seriously.

## Reporting a problem

Please don't open a public issue for a security problem. Use GitHub's private
reporting instead: the **Security** tab of this repository, then
**Report a vulnerability**. The maintainers will reply as soon as possible.

Only the latest release gets security fixes.

## What runs with which rights (Windows)

- **The RouteX service** (`RouteX`, `routex.exe`) keeps your
  settings, decides which line each app uses, watches your lines, makes the two
  Windows changes described below, and checks for and installs updates. It runs
  as LocalSystem with only the privileges it needs: change notify, impersonate,
  assign primary token, increase quota, and act as part of the operating system
  (to see which user is signed in).
- **The routing engine service** (`RouteXEngine`, `routex-engine.exe`)
  runs the virtual network adapter (the signed Wintun driver) and carries the
  routed connections. It runs as LocalSystem with the same privileges, plus
  loading drivers instead of acting as part of the operating system. Only the
  RouteX service starts it. If that service stops answering for 30
  seconds, the engine stops on its own and removes its adapter, so your
  normal internet comes back.
- **Workers** are short-lived programs the service starts for one job each,
  in a job object that ends them with the service.
  - Those that only read (adapters, connections, Wi-Fi, installed apps) run
    with a restricted token at medium integrity and can't open internet
    connections. The exception is the worker that checks your lines.
  - Those that make the Windows changes below, or turn on Windows' byte counts
    for connections that go around routing, keep administrator rights with
    their privileges removed.
- **The window and the tray icon** (`routex-desktop.exe`) run as you, not
  as administrator.
- **`routexctl`** runs as administrator only when the installer, an update
  or you run it.

Both services start on demand. Opening RouteX starts the RouteX
service; nothing else in your account can stop or reconfigure it.

## Who can control it

The person who installed RouteX is its owner.

- **Your Windows account.** The RouteX service lets SYSTEM and
  administrators do anything. The owner may check and start it, but not stop
  or change it. Other users can only see that it is running. Only SYSTEM may
  start or stop the engine service.
- **Pipes.** The window talks to the service over local pipes under
  `\\.\pipe\ProtectedPrefix\Administrators\RouteX\`. They refuse remote
  clients, and only SYSTEM can create one. The service checks which account is
  connecting, and only the owner can change routing. Other accounts get
  read-only status. The engine's pipe is SYSTEM only.
- **The window.** The window is a local page served by the service on
  `127.0.0.1` (port 47821, or another free one). It works only with a key the
  service hands to the owner's window over the pipe, and that key is replaced
  before it expires.

RouteX is meant for a single-user PC. A program running as the owner can
control RouteX, the same way it could click the window.

## Linux

The same two services are systemd units, `routex.service` and
`routex-engine.service`. They run as root with `NoNewPrivileges`,
`ProtectSystem=strict`, a read-only home, a narrowed set of capabilities, and
write access only to their data folder (`/var/lib/routex`) and
`/run/routex`. The window reaches the service through
`/run/routex/desktop.sock`. Anyone may connect to it, but the service checks
the caller's user ID: only the enrolled owner (set with
`sudo routexctl enroll`) can control routing, and everyone else gets
read-only status.
Updates come from your package manager.

## What it changes on your PC

- **Two services**, `RouteX` and `RouteXEngine`, from install to
  uninstall.
- **A virtual network adapter**, `RouteX`, while routing is on.
- **Start with Windows**, when you turn it on: an entry in your own
  `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run`. It starts
  the window in the tray when you sign in, and that turns routing on. Turning
  it off, or uninstalling, removes it.
- **Only when you press the buttons that offer them:**
  - the priority (interface metric) of your other lines, so Windows keeps
    using the main line when RouteX is off;
  - the `fMinimizeConnections` policy, so Windows keeps Wi-Fi connected while
    a cable is plugged in.

  Before changing either one, RouteX saves how it was in
  `%ProgramData%\RouteX\windows-undo.json`. **Undo** in the window puts it
  back, and so does uninstalling, which asks first.

`%ProgramData%\RouteX` holds your routing settings, usage, the undo
record, the services' logs and update records. Only administrators and SYSTEM
can open it.

## Updates

RouteX does not check for or install updates automatically. To upgrade,
download the latest release for your architecture and run the installer over
your existing copy. Your settings are kept.

## What it sends over the network

No telemetry. RouteX makes one kind of request on its own: **line checks**,
while routing is on with two lines or more.

About every 15 seconds, each line connects to a test address, and every 5
seconds while a line is in doubt. While your apps wait on a line that doesn't
answer, up to three full checks run on it, two seconds apart. The addresses
take turns:

- `1.1.1.1` (Cloudflare);
- `8.8.8.8` (Google);
- `9.9.9.9` (Quad9, which is sent a DNS question for `example.com`).

A quick check only opens a connection. A full check, which brings a line back
after a problem, makes an HTTPS request. A line that has just carried your own
traffic isn't checked, and neither is a line that has reached its data cap.
The checks carry nothing about you, though like any request they show those
companies your public addresses. You can change the addresses in the window's
settings.

Those services' own policies:
[Cloudflare](https://developers.cloudflare.com/1.1.1.1/privacy/public-dns-resolver/),
[Google](https://developers.google.com/speed/public-dns/privacy),
[Quad9](https://quad9.net/privacy/policy/) and
[GitHub](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement).

## Bug reports and logs

A [problem report](docs/user-guide.md#problem-reports) holds the newest lines
of the two services' logs. Your user and computer names, email addresses,
public IP addresses, hardware addresses and IDs are replaced with labels, but
it can still contain program paths and network names, so read it before
attaching it to an issue. Proxy and VPN passwords aren't in the logs or the
report. They're kept in `%ProgramData%\RouteX\proxy-secrets.json`,
encrypted with Windows' DPAPI for the service account.
