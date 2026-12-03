"""Packs the public IEEE MA-L registry (oui.csv) into assets/oui.bin.
usage: python -I make_oui.py <oui.csv> <oui.bin>
layout (little endian): u32 n, u32 m, n*3 prefix, n*u16 name index, (m+1)*u32 offsets, names"""
import csv, struct, sys
rows = {}
with open(sys.argv[1], encoding="utf-8", newline="") as f:
    r = csv.reader(f); next(r)
    for row in r:
        if len(row) < 3 or len(row[1]) != 6: continue
        rows[bytes.fromhex(row[1])] = " ".join(row[2].split())[:80]
names, idx = [], {}
for v in rows.values():
    if v not in idx: idx[v] = len(names); names.append(v)
assert len(names) < 65536
keys = sorted(rows)
out = bytearray(struct.pack("<II", len(keys), len(names)))
out += b"".join(keys)
for k in keys: out += struct.pack("<H", idx[rows[k]])
blob = bytearray(); offs = [0]
for n in names:
    blob += n.encode(); offs.append(len(blob))
for o in offs: out += struct.pack("<I", o)
out += blob
open(sys.argv[2], "wb").write(out)
print(len(keys), len(names), len(out))
