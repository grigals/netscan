<div align="center">

<img src="app/assets/icon/colour/png/icon-128.png" width="96" height="96" alt="">

# NetScan

### Debug and untangle your LAN.

A fast network scanner and watcher for Windows: see every device on your local network,
how well each one is connected, and how it all fits together.

[![MIT licence](https://img.shields.io/badge/licence-MIT-5B8CFF)](LICENSE)
[![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%7C%2011-5B8CFF)](#install)
[![Rust 2024](https://img.shields.io/badge/Rust-2024-5B8CFF)](app/Cargo.toml)

</div>

![Searching the list, opening a device with its live ping, the map and the mini monitor](docs/demo.gif)

![Device list](docs/list.png)

### Map Builder (beta)

Draw how your network fits together: router, switches, access points and the devices on each.

![Map Builder with the network as a tree](docs/map.png)

### Issues (beta)

Two devices on one address, a changed address and more, explained on the device.

![A device with an address conflict](docs/issues.png)

### New devices and notifications

A filter for devices never seen before, and a Windows message when one appears.

![The New filter and the message for a new device](docs/new-device.png)

<details>
<summary>More pictures</summary>

![Device window with live ping](docs/device.png)

![Mini monitor](docs/mini.png)

![Light and dark](docs/themes.png)

![Settings](docs/settings.png)

</details>

## What it does

### Find

- **Fast:** scans about 1,000 addresses in a few seconds
- **Every device:** IP and MAC address, name, maker, first and last seen, and your own note
- **Sort it out:** pick from 37 icons when the guess is wrong, and label devices with your own
  coloured tags
- **Known networks:** each network's devices are kept apart, and you can name or forget a network
- **Export:** text, CSV, tab-separated, HTML, XML or JSON

### Map

- **Map Builder** (beta): draw your network as a tree of router, switches, access points and
  devices, with Wi-Fi links, VLANs, live ping on the cards, collapsible branches, focus on one
  switch, and undo

### Watch

- **Connection quality:** ping time, reliability and history over the last 20 scans; unstable devices turn amber
- **Alerts:** sounds and tray messages, or your own commands (beta), when a device appears or leaves
- **Monitored devices:** star the devices you care about, and get alerts only for those
- **New devices** (beta): a filter for devices never seen before, and alerts only for those
- **Activity log:** devices joining, leaving and moving, one text file a day, kept as long as you choose
- **Mini monitor:** a small window in a corner with the live ping of the devices you monitor
- **Stays out of the way:** can close to the tray and start with Windows

### Troubleshoot

- **Issues** (beta): a filter for two devices on one address, a router whose hardware
  address changed, one device on several addresses, and devices that changed address
- **Live ping:** double-click a device for a graph with average, best, worst, jitter and lost answers
- **Trace route** (beta): every router on the way to a device or any address, with loss and
  times per router, refreshed each second like MTR
- **Reach a device:** open its web page, start an SSH session, or send Wake-on-LAN
- **Internet speed** (beta): off until you turn it on; tests download, upload, latency and jitter
  against Cloudflare every 30 minutes to once a day, logs each result and skips metered
  connections
- **Other networks:** lists further networks your router is on; scanning them is not there yet

### Fits in

- **Looks at home on Windows:** light and dark, your accent colour, and Acrylic or Mica glass (Windows 11 22H2 or newer)
- **Your columns:** drag a heading to move its column, right-click it to hide or show columns
- **Private:** nothing leaves your PC except the update check, which can be turned off, and
  the speed test. A speed test moves up to 48 MB to and from `speed.cloudflare.com`, which
  sees your IP address

A device turns red after four missed scans in a row. Connection history covers the
current session only.

## Keys

| Keys | Action |
| --- | --- |
| `F5` / `F8` | Scan / stop |
| `Enter`, or double-click | Open a device |
| `Ctrl+T`, or click its star | Monitor a device |
| `Ctrl+G` | Tag the selected devices |
| `Ctrl+B` | Side list: names or only icons |
| `Ctrl+M` | Mini monitor (also in the tray menu) |
| Right-click the device | Copy IP or MAC address |
| `Ctrl+C` | Copy whole rows |
| `Ctrl+F` / `Esc` | Search / clear |
| `-word` in the search | Hide devices that contain the word, e.g. `-uniview` |
| `Ctrl+L` | Compact list |
| `Ctrl+Plus`, `Ctrl+Minus`, `Ctrl+0`, or `Ctrl` + wheel | Text size of the list |
| `Ctrl+E` | Fit columns |
| `Ctrl+Shift+M` | Map Builder |
| `Ctrl+,` or `F9` / `Ctrl+F` there | Settings / find a setting |

Settings > Shortcuts lists them all.

## Install

Run `NetScan-Setup-x.y.z.exe` from the
[newest release](https://github.com/grigals/netscan/releases). It installs for the
current user and needs no administrator rights; remove it again in Windows' Settings > Apps.
The installer is not code-signed, so Windows SmartScreen may warn about it.

Settings and known devices are kept in `%APPDATA%\NetScan`, and maps in its `maps` folder. Changes saved to
`settings.json` there apply at once. If NetScan ever crashes, it writes a short report to
`crashes` in that folder; the newest ten are kept for at most 30 days and stay on your PC.

## Command line

To scan and save without a window, use `/stext`, `/scomma`, `/stab`, `/shtml`, `/sxml`
or `/sjson`:

```powershell
netscan.exe /scomma devices.csv
```

`netscan.exe --bench` measures the speed of this computer with 5,000 made-up devices, and
`--bench scan` with your network.

## Updates

NetScan looks for a new release once a day and only tells you. When you choose to
update, the installer is downloaded, checked against its published SHA-256 sum and run, and
NetScan starts again. In Settings > Updates you can switch the check off, include test versions
or go back to an earlier version.
Updates come only from this repository's releases. A copy that was
not installed opens the download page instead.

Releases after 0.3.0 carry build provenance:

```powershell
gh attestation verify NetScan-Setup-x.y.z.exe --repo grigals/netscan
```

## Build

Needs stable Rust and the Visual Studio C++ build tools
([without them](scripts/README.md)).

```powershell
cd app
cargo build --release --locked
```

`--no-default-features` leaves the updater, the installer and the speed test out.

> [!NOTE]
> **DEVELOPER NOTE**
>
> This is my attempt to re-write a modern vibe coded alternative to a network scanner tool I use for debugging a large network.
> First try in working with Rust as per latest trends.
>
> Feel free to submit ideas or a PR.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for how the code is laid out, the checks to run and
how a release is made, and [SECURITY.md](SECURITY.md) for reporting a security problem.

## Disclaimer

NetScan is provided as is, without warranty of any kind. Scan only networks you are allowed
to scan. NetScan is not affiliated with or endorsed by Microsoft or any maker whose name it
shows; maker names come from the public IEEE list.

## Licence

[MIT](LICENSE). Third-party licences are in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).
