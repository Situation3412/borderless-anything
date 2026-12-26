"""Collect the licenses of every crate built into borderless.exe.
Usage: python3 scripts/third_party_notices.py THIRD-PARTY-NOTICES.txt"""
import json, pathlib, subprocess, sys

TARGET = "x86_64-pc-windows-msvc"
meta = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", TARGET]))
packages = {p["id"]: p for p in meta["packages"]}
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}

# Follow normal dependencies only: build and test tools aren't shipped.
todo = [i for i, p in packages.items() if p["name"] == "borderless"]
seen = set()
while todo:
    i = todo.pop()
    if i in seen:
        continue
    seen.add(i)
    todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]

out, missing, printed = ["Borderless includes the open-source software below.\n"], [], {}
for p in sorted((packages[i] for i in seen), key=lambda p: p["name"]):
    if p["source"] is None:
        continue
    root = pathlib.Path(p["manifest_path"]).parent
    files = sorted(f for f in root.iterdir() if f.is_file()
                   and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE")))
    if p["name"].startswith(("slint", "i-slint")):
        files = []
        for f in root.glob("LICENSES/*Royalty-free*"):
            files = [f.resolve()]
    out.append("=" * 78 + f"\n{p['name']} {p['version']}\nLicense: {p['license'] or 'see below'}\n{p['repository'] or ''}\n")
    if p["name"].startswith(("slint", "i-slint")):
        out.append("Used under the Slint Royalty-free Desktop, Mobile, and Web Applications License 2.0.\n")
    for f in files:
        text = f.read_text(encoding="utf-8", errors="replace").strip()
        if text in printed:  # most crates share the same Apache-2.0 text
            out.append(f"--- {f.name}: same text as under {printed[text]}\n")
        else:
            printed[text] = f"{p['name']} {p['version']}, {f.name}"
            out.append(f"--- {f.name}\n{text}\n")
    if not files:
        out.append(f"Copyright: {', '.join(p['authors']) or 'the ' + p['name'] + ' contributors'}\n"
                   "License texts: https://spdx.org/licenses/\n")
        missing.append(f"{p['name']} ({p['license']})")
pathlib.Path(sys.argv[1]).write_text("\n".join(out), encoding="utf-8")
print(f"{len(seen)} packages; no license file shipped by: {', '.join(missing) or 'none'}")
