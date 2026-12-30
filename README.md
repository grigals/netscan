> [!NOTE]
> **DEVELOPER NOTE**
>
> This is my attempt to re-write a modern vibe coded alternative to a network scanner tool I use for debugging a large network.
> First try in working with Rust as per latest trends.
>
> Feel free to submit ideas or a PR.




<div align="center">

<img src="app/assets/icon/colour/png/icon-128.png" width="96" height="96" alt="">

# NetScan

**Every device on your network, at a glance.**

A fast network device watcher for Windows: it lists every device on your local network,
shows how well each one is connected, and can tell you when one appears or drops off.

[![MIT licence](https://img.shields.io/badge/licence-MIT-5B8CFF)](LICENSE)
[![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%7C%2011-5B8CFF)](#install)
[![Rust 2024](https://img.shields.io/badge/Rust-2024-5B8CFF)](app/Cargo.toml)

</div>

![Searching the list, opening a device with its live ping, and the mini monitor](docs/demo.gif)

<details>
<summary>More pictures</summary>

![Device list](docs/list.png)

![Device window with live ping](docs/device.png)

![Mini monitor](docs/mini.png)

![Light and dark](docs/themes.png)

![Settings](docs/settings.png)

</details>

## What it does

- **Fast:** scans about 1,000 addresses in a few seconds
- **Every device:** IP and MAC address, name, maker, first and last seen, and your own note
- **Connection quality:** ping time, reliability and history over the last 20 scans; unstable devices turn amber
- **Live ping:** double-click a device for a graph with average, best, worst, jitter and lost answers
- **Trace route** (beta): every router on the way to a device or any address, with loss and
  times per router, refreshed each second like MTR
- **Open on a device:** its web page in your browser, or an SSH session in a terminal
- **Alerts:** sounds and tray messages, or your own commands (beta), when a device appears or leaves
- **Monitored devices:** star the devices you care about, and get alerts only for those
- **Icons:** NetScan guesses what each device is; if it guesses wrong, pick one of 36 icons in
  a window opened by clicking the icon there, or with `Change Icon` in the right-click menu. `Automatic` goes back to the guess.
- **Tags:** label devices with your own coloured tags, several per device, from the right-click
  menu; they show in the list and on the map
- **New devices** (beta): a filter for devices never seen before, and alerts only for those
- **Issues** (beta): a filter for two devices on one address, a router whose hardware
  address changed, one device on several addresses, and devices that changed address
- **Map Builder** (beta): draw your network as a tree of router, switches, access points and
  devices; VLANs, live ping on the cards, collapsible branches, focus on one switch, and undo
- **Activity log:** devices joining, leaving and moving, one text file a day, kept as long as you choose
- **Other networks:** can list further networks your router is on; scanning them is not there yet
- **Mini monitor**: a small window in a corner with the live ping of the devices you monitor
- **Wake-on-LAN:** right-click a device and choose Wake-on-LAN to send it a magic packet
- **Looks at home on Windows:** light and dark, your accent colour, and Acrylic or Mica glass (Windows 11 22H2 or newer)
- **Your columns:** drag a heading to move its column, right-click it to hide or show columns
- **Export:** text, CSV, tab-separated, HTML, XML or JSON
- **Internet speed** (beta): when you turn it on, tests download and upload speed, latency and
  jitter against Cloudflare every 30 minutes to once a day, and writes each result to the
  activity log; skipped on metered connections
- **Private:** nothing leaves your PC except the update check, which can be turned off, and
  the speed test, which is off until you turn it on. A speed test moves up to 48 MB to and
  from `speed.cloudflare.com`, which sees your IP address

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

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for how the code is laid out, the checks to run and
how a release is made, and [SECURITY.md](SECURITY.md) for reporting a security problem.

## Disclaimer

NetScan is provided as is, without warranty of any kind. Scan only networks you are allowed
to scan. NetScan is not affiliated with or endorsed by Microsoft or any maker whose name it
shows; maker names come from the public IEEE list.

## Licence

[MIT](LICENSE). Third-party licences are in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).
