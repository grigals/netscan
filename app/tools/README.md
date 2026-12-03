# Building on a computer without Visual C++

`.cargo/config.toml` points cargo at the official Rust compiler kept in
`.toolchain` (x86_64-pc-windows-gnu, installed with rustup into this folder
only, plus its llvm-tools component). Three of its own files are copied to the
names its GNU driver looks for:

- `bin/dlltool.exe` is `llvm-ar.exe` (it acts as llvm-dlltool under that name)
- `lib/rustlib/x86_64-pc-windows-gnu/bin/self-contained/ld.exe` is `rust-lld.exe`
  (GNU ld writes broken import tables from these libraries; the original is
  kept as `ld.bfd.exe`)

With Visual Studio's C++ tools installed, delete `.cargo` and `.toolchain`.

`rawdata/oui.csv` is the public IEEE maker list; `make_oui.py` packs it.
