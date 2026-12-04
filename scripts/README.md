# Building on a computer without Visual C++

`app/.cargo/config.toml` points cargo at the official Rust compiler kept in
`app/.toolchain` (x86_64-pc-windows-gnu, installed with rustup into this folder
only, plus its llvm-tools component). Three of its own files are copied to the
names its GNU driver looks for:

- `bin/dlltool.exe` is `llvm-ar.exe` (it acts as llvm-dlltool under that name)
- `lib/rustlib/x86_64-pc-windows-gnu/bin/self-contained/ld.exe` is `rust-lld.exe`
  (GNU ld writes broken import tables from these libraries; the original is
  kept as `ld.bfd.exe`)

With Visual Studio's C++ tools installed, delete `app/.cargo` and `app/.toolchain`.

# The scripts

- `make_oui.py` packs the public IEEE maker list (`app/rawdata/oui.csv`)
- Third-party licences: `python ../app-standards/scripts/appkit.py notices`
- `pictures.py` draws the README pictures and the GIF
- `try.py` builds and starts NetScan, then deletes old build files from `app/target`
