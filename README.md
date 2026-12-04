# NetScan

A fast network device watcher for Windows, written in Rust. It lists every device on
your local network, shows how well each one is connected, and can tell you when one
appears or drops off.

![Searching the list, opening a device with its live ping, and the mini monitor](docs/demo.gif)

<details>
<summary>More pictures</summary>

![Device list](docs/list.png)

![Device window with live ping](docs/device.png)

![Mini monitor](docs/mini.png)

![Light and dark](docs/themes.png)

![Settings](docs/settings.png)

</details>

## Features

- **Fast:** scans about 1,000 addresses in a few seconds
- **Every device:** IP and MAC address, name, maker, first and last seen, and your own note
- **Connection quality:** ping time, reliability and history over the last 20 scans; unstable devices turn amber
- **Live ping:** double-click a device for a graph with average, best, worst, jitter and lost answers
- **Alerts** (beta): sounds, tray messages or your own commands when a device appears or leaves
- **Watch list** (beta): star the devices you care about, and get alerts only for those
- **New devices** (beta): a filter for devices never seen before, and alerts only for those
- **Mini monitor** (beta): a small window in a corner with the live ping of the devices you watch
- **Looks at home on Windows:** light and dark, your accent colour, and Acrylic or Mica glass (Windows 11 22H2 or newer)
- **Export:** text, CSV, tab-separated, HTML, XML or JSON
- **Updates** (beta): looks for new releases on GitHub and installs them when you say so
- **Private:** nothing leaves your PC except the update check, which can be turned off

## Install

Run `NetScan-Setup-x.y.z.exe` from the
[newest release](https://github.com/grigals/netscan/releases). It installs for the
current user and needs no administrator rights; remove it again in Windows' Settings > Apps.
The installer is not code-signed, so Windows SmartScreen may warn about it.

## Use

| Action | How |
| --- | --- |
| Scan / stop | `F5` / `F8` |
| Open a device | Double-click, or `Enter` |
| Watch a device | Click its star, or `Ctrl+T` |
| Side list: names or only icons | `Ctrl+B`, or its button |
| Mini monitor | `Ctrl+M`, or the tray menu |
| Copy IP or MAC address | Right-click the device |
| Copy whole rows | `Ctrl+C` |
| Search / clear | `Ctrl+F` / `Esc` |
| Compact list | `Ctrl+L` |
| Text size of the list | `Ctrl+Plus`, `Ctrl+Minus`, `Ctrl+0`, or `Ctrl` + wheel |
| Fit columns | `Ctrl+E` |
| Settings / find a setting | `F9` / `Ctrl+F` there |

A device turns red after four missed scans in a row. Connection history covers the
current session only.

To scan and save without a window, use `/stext`, `/scomma`, `/stab`, `/shtml`, `/sxml`
or `/sjson`:

```powershell
netscan.exe /scomma devices.csv
```

Settings and known devices are kept in `%APPDATA%\NetScan`. Changes saved to
`settings.json` there apply at once. If NetScan ever crashes, it writes a short report to
`crashes` in that folder; the newest ten are kept for at most 30 days and stay on your PC.

`netscan.exe --bench` measures the speed of this computer with 5,000 made-up devices, and
`--bench scan` with your network.

## Updates

NetScan looks for a new release once a day and only tells you. When you choose to
download it, the installer is checked against its published SHA-256 sum and runs when you
close NetScan. In Settings > Updates you can switch the check off, include test versions,
or use another GitHub address. A copy that was not installed opens the download page instead.

Releases after 0.3.0 carry build provenance:

```powershell
gh attestation verify NetScan-Setup-x.y.z.exe --repo grigals/netscan
```

## Build

Needs stable Rust and the Visual Studio C++ build tools
([without them](scripts/README.md)).

```powershell
cd app
cargo build --release
cargo test
```

`--no-default-features` leaves the updater and the installer out.

| Path | Content |
| --- | --- |
| `app/src/net.rs` | Adapters, ping and ARP, device names, makers |
| `app/src/engine.rs` | Scan loop |
| `app/src/ui.rs`, `app/src/ui/` | Main window, settings, device window, mini monitor |
| `app/src/store.rs` | Settings and known devices |
| `app/src/export.rs` | Reports |
| `app/src/update.rs` | Self-update |
| `app/src/install.rs` | Installing and removing |
| `app/src/win.rs` | Tray, sounds, Windows calls |
| `scripts/` | Maker list, licence notices, README pictures |

## Release

1. Raise `version` in `app/Cargo.toml`, build once so `Cargo.lock` follows, and commit.
2. After a dependency change, run `python scripts/make_notices.py THIRD-PARTY-NOTICES.txt`.
3. Push a tag that matches the version:

   ```powershell
   git tag v0.2.0
   git push origin v0.2.0
   ```

[The workflow](.github/workflows/release.yml) runs the same checks and build as CI, then publishes that exe as
the installer with its checksum and provenance, as a pre-release. The installer is the program itself
under another name. Self-update takes the newest release that is not a pre-release, unless test
versions are included. It uses no credentials, so the repository must be
public (`REPO` in `app/src/update.rs`). Once it is tested, offer it to
everyone with `gh release edit v0.2.0 --prerelease=false --latest`.

## Licence

[MIT](LICENSE). Third-party licences are in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).
