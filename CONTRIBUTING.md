# Contributing to NetScan

Issues and pull requests are welcome. For anything larger than a small fix, open an issue
first so we can agree on the approach.

## Trying a change

```powershell
python scripts/try.py
```

Builds NetScan, starts it, and deletes build files in `app/target` that no build has used
for 3 days, so the folder stops growing. `--release` tries the optimised build, `--no-run`
only builds and tidies, and anything after `--` goes to NetScan (`python scripts/try.py -- --demo`).

## Checks

Every pull request must pass the same checks as CI:

```powershell
cd app
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --no-default-features -- -D warnings
cargo test --locked
```

Fix warnings rather than silencing them. Each bug fix gets a regression test where one is
possible. Tests that need the internet are marked `#[ignore]`. Screenshots use only the
made-up devices of `--demo`.

## Code map

| Path | Content |
| --- | --- |
| `app/src/net.rs` | Adapters, ping and ARP, device names, makers |
| `app/src/engine.rs` | Scan loop |
| `app/src/ui.rs`, `app/src/ui/` | Main window, settings, device window, mini monitor |
| `app/src/store.rs` | Settings and known devices |
| `app/src/export.rs` | Reports |
| `app/src/update.rs` | Self-update |
| `app/src/install.rs` | Installing and removing |
| `app/src/win.rs` | Tray, sounds, start with Windows, Windows calls |
| `scripts/` | Maker list, third-party licences, README pictures |

## Release

1. Raise `version` in `app/Cargo.toml`, build once so `Cargo.lock` follows, and commit.
2. After a dependency change, run `python scripts/make_notices.py THIRD-PARTY-LICENSES.txt`.
3. Push a tag that matches the version:

   ```powershell
   git tag v0.2.0
   git push origin v0.2.0
   ```

[The workflow](.github/workflows/release.yml) runs the same checks and build as CI, then
publishes that exe as the installer with its checksum and provenance, as a pre-release. The
installer is the program itself under another name. Self-update takes the newest release
that is not a pre-release, unless test versions are included. It uses no credentials, so the
repository must be public (`REPO` in `app/src/update.rs`). Once it is tested, offer it to
everyone with `gh release edit v0.2.0 --prerelease=false --latest`.
