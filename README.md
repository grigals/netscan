# NetScan

A fast network device watcher for Windows, written in Rust. It lists every device on
your local network, shows how well each one is connected, and can tell you when one
appears or drops off.

![Device list](docs/list.png)

<details>
<summary>More pictures</summary>

![Device window with live ping](docs/device.png)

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
- **Glass window** (beta): the blurred desktop shows through, on Windows 11 22H2 or newer
- **Export:** text, CSV, tab-separated, HTML, XML or JSON
- **Self-updating** (beta): installs new releases from GitHub

## Install

Run `NetScan-Setup-x.y.z.exe` from the
[newest release](https://github.com/grigals/netscan/releases). It installs for the
current user and needs no administrator rights. The installer is not code-signed, so
Windows SmartScreen may warn about it.

## Use

| Action | How |
| --- | --- |
| Scan / stop | `F5` / `F8` |
| Open a device | Double-click, or `Enter` |
| Watch a device | Click its star |
| Copy IP or MAC address | Right-click the device |
| Copy whole rows | `Ctrl+C` |
| Search / clear | `Ctrl+F` / `Esc` |
| Settings | `F9` |

A device turns red after four missed scans in a row. Connection history covers the
current session only.

To scan and save without a window, use `/stext`, `/scomma`, `/stab`, `/shtml`, `/sxml`
or `/sjson`:

```powershell
netscan.exe /scomma devices.csv
```

Settings and known devices are kept in `%APPDATA%\NetScan`.

## Updates

The installed program looks for a new release when it starts and every 6 hours, and
installs it when you close NetScan. Switch this off in Settings > General. A copy that
was not installed only shows a link.

## Build

Needs stable Rust and the Visual Studio C++ build tools
([without them](app/tools/README.md)).

```powershell
cd app
cargo build --release
cargo test
```

| Path | Content |
| --- | --- |
| `app/src/net.rs` | Adapters, ping and ARP, device names, makers |
| `app/src/engine.rs` | Scan loop |
| `app/src/ui.rs`, `app/src/ui/` | Main window, settings, device window |
| `app/src/store.rs` | Settings and known devices |
| `app/src/export.rs` | Reports |
| `app/src/update.rs` | Self-update |
| `app/src/win.rs` | Tray, sounds, Windows calls |
| `app/tools/` | Scripts for the maker list and the licence notices |

## Release

1. Raise `version` in `app/Cargo.toml`, build once so `Cargo.lock` follows, and commit.
2. After a dependency change, run `python tools/make_notices.py ../THIRD-PARTY-NOTICES.txt` in `app`.
3. Push a tag that matches the version:

   ```powershell
   git tag v0.2.0
   git push origin v0.2.0
   ```

[The workflow](.github/workflows/release.yml) tests, builds and publishes
[the installer](installer/netscan.iss) with its checksum. Self-update takes the newest
release that is not a pre-release. It uses no credentials, so the repository must be
public (`REPO` in `app/src/update.rs`).

## Licence

[MIT](LICENSE). Third-party licences are in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).
