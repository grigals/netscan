"""Builds NetScan, clears out old build files, and starts it: the quick way to try a change.
usage: python scripts/try.py [--release] [--days N] [--no-run] [-- app arguments]

Cargo never deletes anything in app/target, so every dependency update or compiler change
leaves a full set of old files behind and the folder only grows. After each build this
keeps every file the build just used, and deletes the other hashed files (old versions,
old compiler sessions) once they are more than --days old, so recent test and clippy
builds survive too."""
import argparse, json, pathlib, re, shutil, subprocess, sys, time

ROOT = pathlib.Path(__file__).resolve().parents[1]
HASHED = re.compile(r"-([0-9a-f]{16})(?![0-9a-z])")


def build(release):
    """Builds and returns the program's path and the hashes of every unit the build used."""
    cmd = ["cargo", "build", "--locked", "--message-format=json-render-diagnostics"] + (["--release"] if release else [])
    out = subprocess.run(cmd, cwd=ROOT / "app", stdout=subprocess.PIPE, text=True, encoding="utf-8")
    if out.returncode:
        sys.exit(out.returncode)
    used, exe = set(), None
    for line in out.stdout.splitlines():
        msg = json.loads(line)
        paths = msg.get("filenames", []) + [msg.get("out_dir") or "", msg.get("executable") or ""]
        for p in paths:
            used.update(HASHED.findall(pathlib.Path(p).as_posix()))
        if msg.get("executable") and msg.get("target", {}).get("name") == "netscan":
            exe = msg["executable"]
    return exe, used


def size(folder):
    return sum(f.stat().st_size for f in folder.rglob("*") if f.is_file())


def tidy(profile, used, days):
    """Deletes old hashed files and folders of this profile that the last build did not use."""
    cutoff = time.time() - days * 86400
    before = size(profile)
    for sub in ("deps", "build", ".fingerprint", "incremental"):
        for item in (profile / sub).glob("*") if (profile / sub).is_dir() else []:
            if item.stat().st_mtime > cutoff:
                continue
            # Compiler sessions have no cargo hash; rustc keeps one per folder, so only age counts.
            m = HASHED.search(item.name)
            if sub != "incremental" and (not m or m.group(1) in used):
                continue
            shutil.rmtree(item, ignore_errors=True) if item.is_dir() else item.unlink(missing_ok=True)
    freed = (before - size(profile)) / 2**20
    print(f"Cleared {freed:.0f} MB of old build files; {profile.name} is now {size(profile) / 2**30:.1f} GB", file=sys.stderr)


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--release", action="store_true", help="the optimised, stripped build (slower to build)")
    ap.add_argument("--days", type=float, default=3, help="keep unused build files this many days (default 3)")
    ap.add_argument("--no-run", action="store_true", help="only build and tidy")
    ap.add_argument("args", nargs="*", help="passed on to NetScan")
    a = ap.parse_args()
    exe, used = build(a.release)
    tidy(pathlib.Path(exe).parent, used, a.days)
    if not a.no_run:
        subprocess.run([exe, *a.args])


if __name__ == "__main__":
    main()
