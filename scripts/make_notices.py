"""Writes THIRD-PARTY-LICENSES.txt: the licences of everything the Windows build contains.
usage: python scripts/make_notices.py THIRD-PARTY-LICENSES.txt"""
import json, pathlib, re, subprocess, sys

ROOT = pathlib.Path(__file__).resolve().parents[1]
TARGET = "x86_64-pc-windows-msvc"


def cargo(*args):
    return subprocess.run(["cargo", *args], cwd=ROOT / "app", check=True, capture_output=True, text=True, encoding="utf-8").stdout


used = set()
for line in cargo("tree", "--locked", "-e", "normal", "--target", TARGET, "--prefix", "none", "-f", "{p}").splitlines():
    m = re.match(r"(\S+) v(\S+)", line)
    if m:
        used.add(m.groups())
meta = json.loads(cargo("metadata", "--locked", "--format-version", "1"))
packages = sorted((p for p in meta["packages"] if p["source"] and (p["name"], p["version"]) in used), key=lambda p: p["name"])

WANTED = re.compile(r"^(licen[sc]e|copying|unlicense|copyright|notice|ofl|ufl)", re.I)
texts, missing = {}, []
for p in packages:
    root = pathlib.Path(p["manifest_path"]).parent
    found = [f for f in sorted(root.rglob("*")) if f.is_file() and WANTED.match(f.name) and f.suffix.lower() in ("", ".txt", ".md", ".apache", ".mit")]
    for f in found:
        texts.setdefault(f.read_text("utf-8", "replace").replace("\r\n", "\n").strip(), []).append(f"{p['name']} {p['version']}")
    if not found:
        missing.append(p)

MIT = ROOT.joinpath("LICENSE").read_text("utf-8").split("\n\n", 2)[2].strip()
out = [
    "NetScan contains the software listed here, under the licences below.",
    "It also contains parts of the Rust standard library (MIT OR Apache-2.0, The Rust Project Developers)",
    "and maker names from the public IEEE registry.",
    "",
]
out += [f"{p['name']} {p['version']} - {p['license']} - {p['repository'] or ''}" for p in packages]
if missing:
    out += ["", "=" * 78, "Published without a licence file; these authors offer them under the licence named above.", ""]
    out += [f"{p['name']} {p['version']}: {p['license']}. Copyright (c) {', '.join(re.sub(r' *<[^>]*>', '', a) for a in p['authors']) or p['name'] + ' contributors'}" for p in missing]
    out += ["", "Text of the MIT licence:", "", MIT]
for text, names in texts.items():
    out += ["", "=" * 78, ", ".join(sorted(set(names))), "", text]
pathlib.Path(sys.argv[1]).write_text("\n".join(out) + "\n", "utf-8", newline="\n")
print(len(packages), "packages,", len(texts), "texts; without a file:", ", ".join(f"{p['name']} ({p['license']})" for p in missing))
